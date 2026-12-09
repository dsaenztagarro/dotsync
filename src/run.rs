//! A push or a pull as plain lines, top to bottom: what a pipe, a script and
//! an unattended run receive, and what `--apply` always runs as. The order
//! and the words of every section are a contract scripts compare, so a new
//! fact gets a new section or a new verb, never a change to a line here.

use std::io::{BufRead, Write};

use crate::config::{Config, Direction, Role, self_references};
use crate::engine::Kind;
use crate::error::Result;
use crate::hook;
use crate::mapping::Mapping;
use crate::paths;
use crate::plan::{self, Filter, Plan};
use crate::render::{Colors, Icons, Logger};
use crate::state::SyncState;
use crate::textdiff;
use crate::transfer;

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub command: String,
    pub apply: bool,
    pub yes: bool,
    pub quiet: bool,
    pub verbose: bool,
    pub create_dest: bool,
    pub force_hooks: bool,
    pub legend: bool,
    pub show_mappings: bool,
    pub show_env: bool,
    pub show_options: bool,
    pub only_config: bool,
    pub only_mappings: bool,
    pub diff_content: bool,
    /// Watch honours `--create-dest` and never asks.
    pub non_interactive: bool,
}

/// Which sections a run prints.
pub struct Sections {
    pub options: bool,
    pub env_vars: bool,
    pub legend: bool,
    pub mappings: bool,
    pub differences: bool,
}

impl Sections {
    pub fn of(options: &Options) -> Sections {
        let all = options.verbose;
        Sections {
            options: all || options.show_options || options.only_config,
            env_vars: all || options.show_env,
            legend: all || options.legend,
            mappings: all || options.show_mappings || options.only_mappings || options.only_config,
            differences: !(options.quiet || options.only_mappings || options.only_config),
        }
    }
}

pub struct Run<'a> {
    pub config: &'a Config,
    pub direction: Direction,
    pub log: Logger<'a>,
    pub colors: Colors,
    pub icons: Icons,
    pub options: Options,
    pub stdin: &'a mut dyn BufRead,
    pub filter: Filter,
    /// Where a caveat about the mirror's repository goes; `None` keeps it
    /// unsaid, which is what a pipe gets.
    pub caveats: Option<&'a mut dyn Write>,
}

impl Run<'_> {
    pub fn execute(&mut self) -> Result<()> {
        let mappings = self.config.mappings();
        let sections = Sections::of(&self.options);

        if sections.options {
            self.show_options();
        }
        if sections.env_vars {
            self.show_env_vars(&mappings);
        }
        let created = ensure_destinations(&mappings, &self.options, &mut self.log, self.stdin);
        show_created(&mut self.log, &created);
        if sections.legend {
            show_mappings_legend(&mut self.log, &self.icons);
        }
        if sections.mappings {
            show_mappings(&mut self.log, &self.icons, &mappings);
        }
        show_invalid_paths(&mut self.log, &mappings);
        self.show_self_references(&mappings);

        let plan = Plan::compute(
            mappings,
            self.direction,
            &self.config.manifests_root(),
            &self.filter,
        )?;
        if plan.has_differences() && sections.legend {
            self.show_differences_legend();
        }
        if sections.differences {
            self.show_differences(&plan);
            if self.options.diff_content {
                self.show_diff_content(&plan);
            }
            self.show_hooks_preview(&plan);
        }
        if !self.options.apply {
            return Ok(());
        }

        self.show_caveats();
        if plan.has_differences()
            && !self.options.yes
            && !self.options.quiet
            && !self.confirm(&plan)
        {
            return Ok(());
        }
        if self.filter.is_empty() {
            self.apply_whole(&plan);
        } else {
            self.apply_selected(&plan);
        }
        self.log.action(match self.direction {
            Direction::Pull => "Mappings pulled",
            Direction::Push => "Mappings pushed",
        });
        Ok(())
    }

    fn show_options(&mut self) {
        self.log.info("Options:", "");
        let apply = if self.options.apply { "TRUE" } else { "FALSE" };
        self.log.plain(&format!("  Apply: {apply}"));
        if self.options.force_hooks {
            self.log.plain("  Force hooks: TRUE");
        }
        self.log.plain("");
    }

    fn show_env_vars(&mut self, mappings: &[Mapping]) {
        let names = env_var_names(mappings);
        if names.is_empty() {
            return;
        }
        self.log.info("Environment variables:", "");
        for name in names {
            let value = self.config.env().get(&name).unwrap_or_default();
            self.log.plain(&format!("  {name} = {value}"));
        }
        self.log.plain("");
    }

    fn show_differences_legend(&mut self) {
        self.log.info("Differences Legend:", "");
        self.log
            .plain(&format!("  {}Created/added file", self.icons.created));
        self.log
            .plain(&format!("  {}Updated/modified file", self.icons.updated));
        self.log
            .plain(&format!("  {}Removed/deleted file", self.icons.removed));
        self.log.plain("");
    }

    fn show_self_references(&mut self, mappings: &[Mapping]) {
        let found = self_references(mappings, self.config.provenance());
        if found.is_empty() {
            return;
        }
        self.log
            .error(&format!("Config synced by this run ({}):", found.len()));
        for reference in &found {
            self.log.plain(&format!("  {}", reference.config_file));
            self.log.gray(&format!(
                "    via {} → {}",
                paths::colorize_env_vars(reference.mapping.original_src()),
                paths::colorize_env_vars(reference.mapping.original_dest())
            ));
            for line in self_reference_words(reference.role) {
                self.log.gray(&format!("    {line}"));
            }
        }
        self.log
            .gray(&format!("    · fix: {}", self_reference_fix(self.config)));
        self.log.plain("");
    }

    fn show_differences(&mut self, plan: &Plan) {
        self.log.info("Differences:", "");
        for row in plan.rows().iter().filter(|row| !row.orphan) {
            let (icon, color) = match row.change.kind {
                Kind::Added => (&self.icons.created, self.colors.additions.or(Some(34))),
                Kind::Modified => (&self.icons.updated, self.colors.modifications.or(Some(36))),
                Kind::Removed => (&self.icons.removed, self.colors.removals.or(Some(88))),
            };
            self.log
                .log(&format!("{icon}{}", row.change.display), color, false, "");
        }
        if !plan.has_differences() {
            self.log.plain("  No differences");
        }
        self.log.plain("");

        if plan.has_differences() && !plan.orphans.is_empty() {
            self.log.info("Orphans to remove:", "");
            for orphan in &plan.orphans {
                self.log.log(
                    &format!("{}{}", self.icons.removed, orphan.path),
                    self.colors.removals.or(Some(88)),
                    false,
                    "",
                );
            }
            self.log.plain("");
        }
    }

    fn show_diff_content(&mut self, plan: &Plan) {
        for row in plan.rows() {
            if row.change.kind != Kind::Modified {
                continue;
            }
            let diff = textdiff::file_diff(Some(&row.change.dest), Some(&row.change.src), 3);
            let name = &row.change.display;
            for line in diff
                .unified(&format!("a/{name}"), &format!("b/{name}"))
                .lines()
            {
                let color = match line.as_bytes().first() {
                    _ if line.starts_with("+++") || line.starts_with("---") => None,
                    Some(b'+') => self.colors.additions.or(Some(34)),
                    Some(b'-') => self.colors.removals.or(Some(88)),
                    Some(b'@') => self.colors.modifications.or(Some(36)),
                    _ => None,
                };
                self.log.log(line, color, false, "");
            }
            self.log.plain("");
        }
    }

    fn show_hooks_preview(&mut self, plan: &Plan) {
        let commands = plan.hook_preview(self.options.force_hooks);
        if commands.is_empty() {
            return;
        }
        self.log.info("Hooks to run:", "");
        for command in commands {
            self.log.plain(&format!("  {command}"));
        }
        self.log.plain("");
    }

    fn show_caveats(&mut self) {
        let Some(out) = self.caveats.as_mut() else {
            return;
        };
        let repos = crate::drift::mirror_repos(self.config, false);
        for caveat in crate::drift::repo_caveats(&repos) {
            if self.direction == Direction::Pull || !caveat.contains("behind") {
                let _ = writeln!(out, "warning: {caveat}");
            }
        }
    }

    fn confirm(&mut self, plan: &Plan) -> bool {
        self.log.plain("");
        self.log
            .info(&format!("About to modify {} file(s).", plan.total()), "");
        self.log.print("Continue? [y/N] ");
        let mut answer = String::new();
        let _ = self.stdin.read_line(&mut answer);
        answer.trim().eq_ignore_ascii_case("y")
    }

    fn apply_whole(&mut self, plan: &Plan) {
        let valid: Vec<&Mapping> = plan
            .mappings
            .iter()
            .zip(&plan.diffs)
            .filter_map(|(mapping, diff)| diff.as_ref().map(|_| mapping))
            .collect();
        let mut state = SyncState::load(&self.config.state_path());

        if self.direction == Direction::Pull && plan.has_differences() {
            let root = plan::new_backup_root(self.config);
            if plan::backup_mappings(&valid, &root) {
                self.log.action("Backup created:");
                self.log.plain(&format!("  {root}"));
                let purged = plan::purge_old_backups(self.config);
                if !purged.is_empty() {
                    self.log.action("Oldest backup deleted:");
                    for backup in purged {
                        self.log.plain(&format!("  {backup}"));
                    }
                }
            }
        }

        if plan.has_differences() {
            for (mapping, diff) in plan.mappings.iter().zip(&plan.diffs) {
                let Some(diff) = diff.as_ref().filter(|diff| diff.any()) else {
                    continue;
                };
                let removals: Vec<String> =
                    diff.of(Kind::Removed).map(|c| c.dest.clone()).collect();
                match transfer::run(mapping, Some(&removals)) {
                    Ok(()) => {
                        for change in diff.of(Kind::Removed) {
                            plan::record_synced(&mut state, self.direction, change);
                        }
                        plan::observe_synced(&mut state, self.direction, mapping);
                    }
                    Err(error) => {
                        let (headline, advice) = error.report();
                        self.log.error(&headline);
                        if let Some(advice) = advice {
                            self.log.info(advice, "");
                        }
                    }
                }
            }
            if self.direction == Direction::Pull {
                for orphan in plan::cleanup_orphans(&valid, &self.config.manifests_root()) {
                    self.log.log(
                        &format!("{}{orphan}", self.icons.removed),
                        self.colors.removals.or(Some(88)),
                        false,
                        "",
                    );
                }
            }
        }
        if plan.has_differences() || self.options.force_hooks {
            for (mapping, diff) in plan.mappings.iter().zip(&plan.diffs) {
                let Some(diff) = diff else { continue };
                if let Some(changed) =
                    plan::changed_for_hooks(mapping, diff, self.options.force_hooks)
                {
                    let outcomes = hook::execute(mapping, &changed);
                    self.show_hook_outcomes(&outcomes);
                }
            }
        }
        let _ = state.save();
    }

    fn apply_selected(&mut self, plan: &Plan) {
        let mut state = SyncState::load(&self.config.state_path());
        let report = plan::apply_rows(
            self.config,
            self.direction,
            &plan.mappings,
            &plan.rows(),
            &mut state,
        );
        if let Some(backup) = &report.backup {
            self.log.action("Backup created:");
            self.log.plain(&format!("  {backup}"));
        }
        for (_, error) in &report.failures {
            let (headline, advice) = error.report();
            self.log.error(&headline);
            if let Some(advice) = advice {
                self.log.info(advice, "");
            }
        }
        self.show_hook_outcomes(&report.hooks);
    }

    fn show_hook_outcomes(&mut self, outcomes: &[hook::Outcome]) {
        for outcome in outcomes {
            if outcome.succeeded {
                self.log.info(
                    &format!("Hook succeeded: {}", outcome.command),
                    &self.icons.hook,
                );
            } else {
                self.log.error(&format!("Hook failed: {}", outcome.command));
                if !outcome.stderr.is_empty() {
                    self.log.error(&format!("  {}", outcome.stderr));
                }
            }
        }
    }
}

/// The two lines saying what a run moving its own configuration means.
pub fn self_reference_words(role: Role) -> [&'static str; 2] {
    match role {
        Role::Overwritten => [
            "overwritten by this run, which was planned from it — an incoming rule",
            "change takes effect on the next run and cannot appear in this preview",
        ],
        Role::CopiedOut => [
            "copied out by this run, replacing the copy at the far end — an edit",
            "made there is reverted without appearing as a difference",
        ],
    }
}

/// `source` is the way out only for a configuration not already using it.
pub fn self_reference_fix(config: &Config) -> String {
    match config.provenance().source {
        None => format!(
            "point {} at the repo copy with `source`",
            config.provenance().host
        ),
        Some(_) => "exclude it from the mapping, or keep it outside the synced tree".to_string(),
    }
}

/// The variables the mappings name, each once, sorted.
pub fn env_var_names(mappings: &[Mapping]) -> Vec<String> {
    let mut names: Vec<String> = mappings
        .iter()
        .flat_map(|mapping| {
            let mut names = paths::extract_env_vars(mapping.original_src());
            names.extend(paths::extract_env_vars(mapping.original_dest()));
            names
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

pub fn mapping_flags(icons: &Icons, mapping: &Mapping) -> String {
    let mut flags = String::new();
    for (set, icon) in [
        (mapping.force(), &icons.force),
        (mapping.has_inclusions(), &icons.only),
        (mapping.has_ignores(), &icons.ignore),
        (mapping.has_hooks(), &icons.hook),
        (!mapping.valid(), &icons.invalid),
    ] {
        if set {
            flags.push_str(icon);
        }
    }
    flags
}

pub fn show_mappings_legend(log: &mut Logger, icons: &Icons) {
    log.info("Mappings Legend:", "");
    log.plain(&format!(
        "  {}The source will overwrite the destination",
        icons.force
    ));
    log.plain(&format!("  {}Filtered by 'only' whitelist", icons.only));
    log.plain(&format!("  {}Filtered by 'ignore' blacklist", icons.ignore));
    log.plain(&format!("  {}Post-sync hooks configured", icons.hook));
    log.plain(&format!(
        "  {}Invalid paths detected in the source or destination",
        icons.invalid
    ));
    log.plain("");
}

pub fn show_mappings(log: &mut Logger, icons: &Icons, mappings: &[Mapping]) {
    log.info("Mappings:", "");
    for mapping in mappings {
        log.plain(&format!(
            "  {}{} → {}",
            mapping_flags(icons, mapping),
            paths::colorize_env_vars(mapping.original_src()),
            paths::colorize_env_vars(mapping.original_dest())
        ));
    }
    log.plain("");
}

pub fn show_invalid_paths(log: &mut Logger, mappings: &[Mapping]) {
    let invalid: Vec<&Mapping> = mappings.iter().filter(|m| !m.valid()).collect();
    if invalid.is_empty() {
        return;
    }
    log.error(&format!("Invalid Paths ({}):", invalid.len()));
    for mapping in invalid {
        log.plain(&format!(
            "  {} → {}",
            paths::colorize_env_vars(mapping.original_src()),
            paths::colorize_env_vars(mapping.original_dest())
        ));
        if let Some(invalidity) = mapping.invalidity() {
            let (reason, fix) = invalidity.words();
            log.gray(&format!("    {reason} · fix: {fix}"));
        }
    }
    log.plain("");
}

fn plural_directory(n: usize) -> &'static str {
    if n == 1 { "directory" } else { "directories" }
}

/// Creates the missing destinations this run may create: every one under
/// `--create-dest`, or the ones the person picks when an apply asks.
pub fn ensure_destinations(
    mappings: &[Mapping],
    options: &Options,
    log: &mut Logger,
    stdin: &mut dyn BufRead,
) -> Vec<String> {
    let fixable: Vec<&Mapping> = mappings.iter().filter(|m| m.dest_creatable()).collect();
    if fixable.is_empty() {
        return Vec::new();
    }
    let chosen: Vec<&Mapping> = if options.create_dest {
        fixable
    } else if options.apply && !options.yes && !options.non_interactive {
        log.info(
            &format!("Missing destination {}:", plural_directory(fixable.len())),
            "",
        );
        let mut chosen = Vec::new();
        let mut all = false;
        for mapping in fixable {
            if all {
                chosen.push(mapping);
                continue;
            }
            log.print(&format!("  Create {}? [y/N/a/q] ", mapping.original_dest()));
            let mut answer = String::new();
            let _ = stdin.read_line(&mut answer);
            match answer.trim().to_lowercase().as_str() {
                "y" => chosen.push(mapping),
                "a" => {
                    all = true;
                    chosen.push(mapping);
                }
                "q" => break,
                _ => {}
            }
        }
        log.plain("");
        chosen
    } else {
        Vec::new()
    };
    chosen
        .into_iter()
        .filter(|mapping| mapping.create_dest().is_ok())
        .map(|mapping| mapping.original_dest().to_string())
        .collect()
}

pub fn show_created(log: &mut Logger, created: &[String]) {
    if created.is_empty() {
        return;
    }
    log.info(
        &format!(
            "Created {} destination {}:",
            created.len(),
            plural_directory(created.len())
        ),
        "",
    );
    for dest in created {
        log.plain(&format!("  {}", paths::colorize_env_vars(dest)));
    }
    log.plain("");
}
