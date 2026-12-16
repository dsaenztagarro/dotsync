//! The full-screen cockpit: what `status`, `diff`, `push` and `pull` open for
//! a person at a terminal. It reads a [`Snapshot`] the session computed, and
//! everything it writes goes back through the session as an effect, so the
//! screen's state is pure and the plain line output stays the other face of
//! the same data.

pub mod app;
pub mod reader;
pub mod term;
pub mod view;
pub mod watch;

use crate::config::{Config, Direction, self_references};
use crate::drift::{self, Drift, DriftRow};
use crate::engine::{Change, Kind};
use crate::error::Result;
use crate::history::History;
use crate::mapping::Mapping;
use crate::paths::{self, VarOrigin};
use crate::plan::{self, Filter, Plan, Report, Row};
use crate::repo::RepoStatus;
use crate::run::{self, Options};
use crate::state::SyncState;
use crate::ui::Palette;
use crate::ui::components::{Flags, Scope, scope_label};

/// One configured mapping, flattened for display.
#[derive(Debug, Clone)]
pub struct MappingView {
    pub src: String,
    pub dest: String,
    pub real_src: String,
    pub real_dest: String,
    pub flags: Flags,
    /// The reason it is skipped and the fix, when it is invalid.
    pub invalid: Option<(String, &'static str)>,
    pub only: Vec<String>,
    pub ignore: Vec<String>,
    pub hooks: Vec<String>,
    pub added: usize,
    pub modified: usize,
    pub removed: usize,
    pub scope: Scope,
}

impl MappingView {
    pub fn of(mapping: &Mapping) -> MappingView {
        MappingView {
            src: mapping.original_src().to_string(),
            dest: mapping.original_dest().to_string(),
            real_src: mapping.src().to_string(),
            real_dest: mapping.dest().to_string(),
            flags: Flags {
                force: mapping.force(),
                only: mapping.has_inclusions(),
                ignore: mapping.has_ignores(),
                hooks: mapping.has_hooks(),
                invalid: !mapping.valid(),
            },
            invalid: mapping.invalidity().map(|invalidity| invalidity.words()),
            only: mapping.original_only().to_vec(),
            ignore: mapping.original_ignores().to_vec(),
            hooks: mapping.hooks().to_vec(),
            added: 0,
            modified: 0,
            removed: 0,
            scope: scope_label(mapping.original_src(), mapping.original_dest()),
        }
    }

    pub fn label(&self) -> String {
        format!("{} → {}", self.src, self.dest)
    }
}

/// A labelled section of the Config view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub heading: &'static str,
    pub rows: Vec<(String, String)>,
}

/// Everything the cockpit draws, computed before it is shown and again after
/// each thing it applies.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub command: String,
    pub direction: Direction,
    /// The file a person edits, the home directory written `~`.
    pub config_path: String,
    pub mappings: Vec<MappingView>,
    /// The run's pending changes; `None` for `status`, which compares both
    /// ways instead.
    pub changes: Option<Vec<Row>>,
    /// Where machine and mirror disagree; `Some` for `status`.
    pub drift: Option<Drift>,
    /// Lasting conditions about what the views show.
    pub caveats: Vec<String>,
    pub sections: Vec<Section>,
    /// The home directory, which a shown path writes as `~`.
    pub home: Option<String>,
    plan: Plan,
}

impl Snapshot {
    /// `path` as a person reads it, the home directory written `~`.
    pub fn short(&self, path: &str) -> String {
        match &self.home {
            Some(home) if path == home => "~".to_string(),
            Some(home) if path.starts_with(&format!("{home}/")) => {
                format!("~{}", &path[home.len()..])
            }
            _ => path.to_string(),
        }
    }

    pub fn valid_count(&self) -> usize {
        self.mappings.iter().filter(|m| !m.flags.invalid).count()
    }

    pub fn invalid_count(&self) -> usize {
        self.mappings.len() - self.valid_count()
    }

    pub fn count(&self, kind: Kind) -> usize {
        self.changes
            .iter()
            .flatten()
            .filter(|row| row.change.kind == kind)
            .count()
    }

    /// The label of the mapping that owns a change of this run.
    pub fn owner(&self, row: &Row) -> Option<&MappingView> {
        self.mappings.get(row.mapping)
    }

    /// The one line left in the scrollback when the cockpit closes.
    pub fn summary(&self) -> String {
        let mappings = self.mappings.len();
        let mut line = format!(
            "{}: {mappings} mapping{}, {} valid",
            self.command,
            plan::plural(mappings),
            self.valid_count()
        );
        if self.invalid_count() > 0 {
            line.push_str(&format!(", {} invalid", self.invalid_count()));
        }
        if let Some(changes) = &self.changes {
            if changes.is_empty() {
                line.push_str(" · no differences");
            } else {
                line.push_str(&format!(
                    " · {} change{}: {} added, {} modified, {} removed",
                    changes.len(),
                    plan::plural(changes.len()),
                    self.count(Kind::Added),
                    self.count(Kind::Modified),
                    self.count(Kind::Removed)
                ));
            }
        }
        if let Some(drift) = &self.drift {
            line.push_str(&format!(" · {}", drift.summary()));
        }
        line
    }
}

/// What the cockpit asks the session to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub direction: Direction,
    pub rows: Vec<Row>,
    /// Whether the rows index the two-way mappings, as drift rows do, or the
    /// run's own plan.
    pub two_way: bool,
}

/// One invocation: the configuration, what was asked, and how to compute and
/// apply it.
pub struct Session {
    pub config: Config,
    pub command: String,
    pub direction: Direction,
    pub options: Options,
    pub filter: Filter,
    pub palette: Palette,
    /// Destinations `--create-dest` created before the first snapshot.
    pub created: Vec<String>,
}

impl Session {
    /// `status` compares both ways and plans no run.
    pub fn compares_both_ways(&self) -> bool {
        self.command == "status"
    }

    /// What the cockpit holds before its first read lands: the configuration
    /// as written, no rows, and nothing read from either side.
    pub fn pending(&self) -> Snapshot {
        let config = &self.config;
        let mappings = config.mappings();
        let plan = Plan::undiffed(mappings.clone(), self.direction);
        Snapshot {
            command: self.command.clone(),
            direction: self.direction,
            config_path: paths::tilde(config.effective_path(), config.env()),
            sections: self.sections(&mappings, &plan, &[]),
            mappings: mappings.iter().map(MappingView::of).collect(),
            changes: (!self.compares_both_ways()).then(Vec::new),
            drift: self.compares_both_ways().then(Drift::default),
            caveats: Vec::new(),
            home: config.env().home(),
            plan,
        }
    }

    /// Classifies the rows of a snapshot's drift that waited on the mirror's
    /// history.
    pub fn settle(&self, drift: &mut Drift) {
        drift::settle(drift, &mut History::of(&self.config));
    }

    pub fn snapshot(&self, fetch: bool) -> Result<Snapshot> {
        let config = &self.config;
        let mappings = config.mappings();
        let mut views: Vec<MappingView> = mappings.iter().map(MappingView::of).collect();
        let mut caveats = Vec::new();

        let (plan, changes, found, repos) = if self.compares_both_ways() {
            let state = SyncState::load(&config.state_path());
            let found = drift::read(config, &state, fetch)?;
            caveats.extend(found.repo_caveats());
            let repos = found.repos.clone();
            (
                Plan::undiffed(mappings.clone(), self.direction),
                None,
                Some(found),
                repos,
            )
        } else {
            let plan = Plan::compute(
                mappings.clone(),
                self.direction,
                &config.manifests_root(),
                &self.filter,
            )?;
            for (view, diff) in views.iter_mut().zip(&plan.diffs) {
                if let Some(diff) = diff {
                    view.added = diff.count(Kind::Added);
                    view.modified = diff.count(Kind::Modified);
                    view.removed = diff.count(Kind::Removed);
                }
            }
            let repos = drift::mirror_repos(config, fetch);
            for caveat in drift::repo_caveats(&repos) {
                if self.direction == Direction::Pull || !caveat.contains("behind") {
                    caveats.push(caveat);
                }
            }
            let rows = plan.rows();
            (plan, Some(rows), None, repos)
        };

        for reference in self_references(&mappings, config.provenance()) {
            let words = run::self_reference_words(reference.role).join(" ");
            caveats.push(format!(
                "{} is {words}",
                paths::tilde(&reference.config_file, config.env())
            ));
        }

        Ok(Snapshot {
            command: self.command.clone(),
            direction: self.direction,
            config_path: paths::tilde(config.effective_path(), config.env()),
            sections: self.sections(&mappings, &plan, &repos),
            mappings: views,
            changes,
            drift: found,
            caveats,
            home: config.env().home(),
            plan,
        })
    }

    fn sections(&self, mappings: &[Mapping], plan: &Plan, repos: &[RepoStatus]) -> Vec<Section> {
        let config = &self.config;
        let env = config.env();
        let word = |on: bool| if on { "yes" } else { "no" }.to_string();
        let pair = |key: &str, value: String| (key.to_string(), value);

        let mut options = vec![
            pair("command", self.command.clone()),
            pair("direction", self.direction.word().to_string()),
            pair("config", paths::tilde(config.effective_path(), env)),
        ];
        let provenance = config.provenance();
        if provenance.source.is_some() {
            options.push(pair("pointer", paths::tilde(&provenance.host, env)));
        }
        for include in &provenance.includes {
            options.push(pair("includes", paths::tilde(include, env)));
        }
        options.push(pair("force hooks", word(self.options.force_hooks)));
        options.push(pair("create dest", word(self.options.create_dest)));
        options.push(pair("glyphs", self.palette.glyph_set().word().to_string()));
        options.push(pair("colour", self.palette.depth().word().to_string()));
        options.push(pair("backups", paths::tilde(&config.backups_root(), env)));

        let environment = run::env_var_names(mappings)
            .into_iter()
            .map(|name| {
                let value = match (env.get(&name), env.origin(&name)) {
                    (Some(value), VarOrigin::Config) => format!("{value}  · from [vars]"),
                    (Some(value), VarOrigin::Default) => format!("{value}  · default"),
                    (Some(value), _) => value,
                    (None, _) => "not set".to_string(),
                };
                (format!("${name}"), value)
            })
            .collect();

        let mut sections = vec![
            Section {
                heading: "OPTIONS",
                rows: options,
            },
            Section {
                heading: "ENVIRONMENT",
                rows: environment,
            },
        ];
        if !repos.is_empty() {
            sections.push(Section {
                heading: "MIRROR",
                rows: repos
                    .iter()
                    .map(|repo| {
                        let mut facts = vec![repo.branch.clone()];
                        match &repo.upstream {
                            Some(upstream) if repo.ahead + repo.behind > 0 => facts.push(format!(
                                "{} ahead, {} behind {upstream}",
                                repo.ahead, repo.behind
                            )),
                            Some(upstream) => facts.push(format!("level with {upstream}")),
                            None => facts.push("no upstream".to_string()),
                        }
                        if repo.dirty > 0 {
                            facts.push(format!("{} uncommitted", repo.dirty));
                        }
                        (paths::tilde(&repo.root, env), facts.join(" · "))
                    })
                    .collect(),
            });
        }
        let hooks = plan.hook_preview(self.options.force_hooks);
        if !hooks.is_empty() {
            sections.push(Section {
                heading: "HOOKS TO RUN",
                rows: hooks
                    .into_iter()
                    .map(|hook| (String::new(), hook))
                    .collect(),
            });
        }
        if !self.created.is_empty() {
            sections.push(Section {
                heading: "NOTICES",
                rows: self
                    .created
                    .iter()
                    .map(|dest| ("created".to_string(), dest.clone()))
                    .collect(),
            });
        }
        sections
    }

    /// Applies what the cockpit asked for, and returns what happened.
    pub fn apply(&self, snapshot: &Snapshot, request: &Request) -> Report {
        let config = &self.config;
        let mappings: Vec<Mapping> = if request.two_way {
            config.sync_mappings(request.direction)
        } else if request.direction == snapshot.direction {
            snapshot.plan.mappings.clone()
        } else {
            let own = config.section_len();
            let two_way = config.sync_mappings(request.direction);
            snapshot
                .plan
                .mappings
                .iter()
                .enumerate()
                .map(|(at, mapping)| match at.checked_sub(own) {
                    Some(sync) if sync < two_way.len() => two_way[sync].clone(),
                    _ => mapping.reversed().without_hooks(),
                })
                .collect()
        };
        let mut state = SyncState::load(&config.state_path());
        plan::apply_rows(
            config,
            request.direction,
            &mappings,
            &request.rows,
            &mut state,
        )
    }
}

/// A change of the run turned around: the destination's version sent back to
/// the source. A file only the source has cannot be turned around.
pub fn reversed(row: &Row, owner: &MappingView) -> Option<Row> {
    if row.orphan || row.change.directory || row.change.kind == Kind::Added {
        return None;
    }
    Some(Row {
        change: Change {
            kind: match row.change.kind {
                Kind::Removed => Kind::Added,
                kind => kind,
            },
            rel: row.change.rel.clone(),
            display: paths::join(&owner.src, &row.change.rel),
            src: row.change.dest.clone(),
            dest: row.change.src.clone(),
            directory: false,
        },
        mapping: row.mapping,
        orphan: false,
    })
}

/// The drift row as a change sent in `direction`, when it can travel that way.
pub fn directed(row: &DriftRow, direction: Direction) -> Option<Row> {
    row.can(direction).then(|| row.as_change(direction))
}
