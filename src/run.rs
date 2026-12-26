//! A push or a pull as plain lines, top to bottom: what a pipe, a script and
//! an unattended run receive, and what `--apply` always runs as. The order
//! and the words of every section are a contract scripts compare, so a new
//! fact gets a new section or a new verb, never a change to a line here.
//! `--json` gets the same run as one document, which logs nothing.

use std::io::{BufRead, Write};

use serde_json::{Value, json};

use crate::config::{Config, Direction, Role, self_references};
use crate::engine::Kind;
use crate::error::Result;
use crate::hook;
use crate::mapping::Mapping;
use crate::paths;
use crate::plan::{self, Filter, Plan, Report, Row};
use crate::render::{Colors, Icons, Logger};
use crate::state::SyncState;
use crate::textdiff;

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub apply: bool,
    pub yes: bool,
    pub quiet: bool,
    pub verbose: bool,
    pub force_hooks: bool,
    pub diff_content: bool,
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
    /// Prints the run, and applies it when asked. Answers with what was asked
    /// and did not happen, `None` when everything did.
    pub fn execute(&mut self) -> Result<Option<String>> {
        let mappings = self.config.mappings();
        let Options { verbose, quiet, .. } = self.options;

        if verbose {
            self.show_options();
            self.show_env_vars(&mappings);
            show_mappings_legend(&mut self.log, &self.icons);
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
        if plan.has_differences() && verbose {
            self.show_differences_legend();
        }
        if !quiet {
            self.show_differences(&plan);
            if self.options.diff_content {
                self.show_diff_content(&plan);
            }
            self.show_hooks_preview(&plan);
        }
        if !self.options.apply {
            return Ok(None);
        }

        self.show_caveats();
        if plan.has_differences()
            && !self.options.yes
            && !self.options.quiet
            && !self.confirm(&plan)
        {
            return Ok(None);
        }
        let report = apply(self.config, &self.options, &self.filter, &plan);
        self.show_applied(&plan, &report);
        self.log.action(match self.direction {
            Direction::Pull => "Mappings pulled",
            Direction::Push => "Mappings pushed",
        });
        Ok(report.shortfall())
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
                reference.mapping.original_src(),
                reference.mapping.original_dest()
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

    fn show_applied(&mut self, plan: &Plan, report: &Report) {
        if let Some(backup) = &report.backup {
            self.log.action("Backup created:");
            self.log.plain(&format!("  {backup}"));
        }
        if !report.purged.is_empty() {
            self.log.action("Oldest backup deleted:");
            for backup in &report.purged {
                self.log.plain(&format!("  {backup}"));
            }
        }
        for (_, error) in &report.failures {
            let (headline, advice) = error.report();
            self.log.error(&headline);
            if let Some(advice) = advice {
                self.log.info(advice, "");
            }
        }
        for orphan in &plan.orphans {
            if report.removed.contains(&orphan.path) {
                self.log.log(
                    &format!("{}{}", self.icons.removed, orphan.path),
                    self.colors.removals.or(Some(88)),
                    false,
                    "",
                );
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

/// Orphans alone are not a difference, and wait for a run that has one.
fn rows_to_apply(plan: &Plan) -> Vec<Row> {
    if plan.has_differences() {
        plan.rows()
    } else {
        Vec::new()
    }
}

fn apply(config: &Config, options: &Options, filter: &Filter, plan: &Plan) -> Report {
    let mut state = SyncState::load(&config.state_path());
    let mut report = plan::apply_rows(
        config,
        plan.direction,
        &plan.mappings,
        &rows_to_apply(plan),
        &mut state,
    );
    if filter.is_empty() {
        report
            .hooks
            .extend(finish_whole(config, options.force_hooks, plan, &mut state));
    }
    report
}

/// What a run of every file does past its rows: records the files the two
/// sides already agreed on, and the files each `only` mapping now holds,
/// and under `--force-hooks` runs the hooks of the mappings with nothing to write.
fn finish_whole(
    config: &Config,
    force_hooks: bool,
    plan: &Plan,
    state: &mut SyncState,
) -> Vec<hook::Outcome> {
    let valid = || {
        plan.mappings
            .iter()
            .zip(&plan.diffs)
            .filter_map(|(mapping, diff)| diff.as_ref().map(|diff| (mapping, diff)))
    };
    for (mapping, _) in valid().filter(|(_, diff)| diff.any()) {
        plan::observe_synced(state, plan.direction, mapping);
    }
    let _ = state.save();
    if plan.direction == Direction::Pull && plan.has_differences() {
        let pulled: Vec<&Mapping> = valid().map(|(mapping, _)| mapping).collect();
        plan::record_manifests(&pulled, &config.manifests_root());
    }
    if !force_hooks {
        return Vec::new();
    }
    // The rows ran the hooks of each mapping they wrote to.
    valid()
        .filter(|(_, diff)| diff.count(Kind::Added) + diff.count(Kind::Modified) == 0)
        .filter_map(|(mapping, diff)| {
            let files = plan::changed_for_hooks(mapping, diff, true)?;
            Some(hook::execute(mapping, &files))
        })
        .flatten()
        .collect()
}

/// How every document names a pair of paths: by the side each is on, never by
/// the direction of a run, both expanded, and `null` for a side that has none.
pub fn sided(direction: Direction, src: &str, dest: &str, mut rest: Value) -> Value {
    let (machine, mirror) = plan::sides(direction, src, dest);
    let side = |path: &str| (!path.is_empty()).then(|| path.to_string());
    rest["machine"] = json!(side(machine));
    rest["mirror"] = json!(side(mirror));
    rest
}

/// A mapping's two sides, for a document. A side that names an unset variable
/// stays as it is written: expanded, it would name a path nobody meant.
pub fn mapping_sided(direction: Direction, mapping: &Mapping, rest: Value) -> Value {
    let shown = |real: &str, written: &str| {
        let unset = |name: &String| mapping.env().get(name).is_none();
        if paths::extract_env_vars(written).iter().any(unset) {
            written.to_string()
        } else {
            real.to_string()
        }
    };
    sided(
        direction,
        &shown(mapping.src(), mapping.original_src()),
        &shown(mapping.dest(), mapping.original_dest()),
        rest,
    )
}

/// A push or a pull as one JSON document, and what was asked and did not
/// happen: the rows it would change, or under `--apply` what it wrote,
/// removed and failed to, and either way the mappings it left out as
/// invalid. It asks nothing and prints nothing.
pub fn document(
    config: &Config,
    direction: Direction,
    options: &Options,
    filter: &Filter,
) -> Result<(Value, Option<String>)> {
    let plan = Plan::compute(
        config.mappings(),
        direction,
        &config.manifests_root(),
        filter,
    )?;
    let rows = rows_to_apply(&plan);
    let of = |row: &Row, rest: Value| sided(direction, &row.change.src, &row.change.dest, rest);
    let skipped: Vec<Value> = plan
        .mappings
        .iter()
        .filter_map(|mapping| {
            let (reason, fix) = mapping.invalidity()?.words();
            let rest = json!({ "reason": reason, "fix": fix });
            Some(mapping_sided(direction, mapping, rest))
        })
        .collect();
    if !options.apply {
        let rows: Vec<Value> = rows
            .iter()
            .map(|row| {
                of(
                    row,
                    json!({ "kind": row.change.kind.word(), "orphan": row.orphan }),
                )
            })
            .collect();
        let hooks: Vec<Value> = plan
            .hook_preview(options.force_hooks)
            .into_iter()
            .map(|command| json!({ "command": command }))
            .collect();
        let document = json!({
            "direction": direction.word(),
            "rows": rows,
            "skipped": skipped,
            "hooks": hooks,
        });
        return Ok((document, None));
    }
    let report = apply(config, options, filter, &plan);
    let named = |display: &String, rest: Value| {
        rows.iter()
            .find(|row| &row.change.display == display)
            .map(|row| of(row, rest))
    };
    let paths = |displays: &[String]| -> Vec<Value> {
        displays
            .iter()
            .filter_map(|display| named(display, json!({})))
            .collect()
    };
    let failed: Vec<Value> = report
        .failures
        .iter()
        .filter_map(|(display, error)| named(display, json!({ "error": error.message() })))
        .collect();
    let hooks: Vec<Value> = report
        .hooks
        .iter()
        .map(|hook| {
            json!({
                "command": hook.command,
                "succeeded": hook.succeeded,
                "stderr": hook.stderr,
            })
        })
        .collect();
    let document = json!({
        "direction": direction.word(),
        "written": paths(&report.written),
        "removed": paths(&report.removed),
        "failed": failed,
        "skipped": skipped,
        "hooks": hooks,
        "backup": report.backup,
    });
    Ok((document, report.shortfall()))
}

/// Each configuration file a run would move, with what that means, as one
/// line a person or a program reads before trusting the read.
pub fn self_reference_caveats(config: &Config, mappings: &[Mapping]) -> Vec<String> {
    self_references(mappings, config.provenance())
        .iter()
        .map(|reference| {
            format!(
                "{} is {}",
                paths::tilde(&reference.config_file, config.env()),
                self_reference_words(reference.role).join(" ")
            )
        })
        .collect()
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
            mapping.original_src(),
            mapping.original_dest()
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
            mapping.original_src(),
            mapping.original_dest()
        ));
        if let Some(invalidity) = mapping.invalidity() {
            let (reason, fix) = invalidity.words();
            log.gray(&format!("    {reason} · fix: {fix}"));
        }
    }
    log.plain("");
}
