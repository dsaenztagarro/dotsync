//! The command line: which verbs exist, what each flag means, which renderer
//! a run gets, and the exit code it answers with.
//!
//! A preview a person is watching opens the cockpit; anything piped, quiet,
//! unattended or applied runs as plain lines, unchanged. `status` is the one
//! read, and it, `push` and `pull` each answer as one JSON document under
//! `--json` (ADR 0017).

use std::io::{self, IsTerminal, Write};

use clap::{Args, Parser, Subcommand};
use serde_json::json;

use crate::cockpit::{self, Session};
use crate::config::{self, Config, Direction};
use crate::drift::{self, Drift, Lean, Presence};
use crate::error::{ConfigError, ConfigErrorKind, Error, Result};
use crate::outcome::Outcome;
use crate::paths::{self, Env};
use crate::plan::Filter;
use crate::render::{Colors, Logger};
use crate::run::{self, Options, Run};
use crate::state::SyncState;
use crate::ui::{self, Depth, GlyphSet, Palette, tokens};
use crate::watch;

/// The run did what was asked.
pub const EXIT_OK: i32 = 0;
/// The run could not start or finish.
pub const EXIT_FAILED: i32 = 1;
/// `status --exit-code`: the two sides differ, and every difference leans one way.
pub const EXIT_DRIFT: i32 = 3;
/// `status --exit-code`: at least one difference needs a person to pick a direction.
pub const EXIT_UNDECIDED: i32 = 4;

const EXIT_CODES: &str = "Exit codes:
  0  the command did what was asked; `status` could read both sides
  1  it could not start or finish; `status` could not compare the two sides
  2  the command line is not one dotsync accepts
  3  `status --exit-code`: the sides differ, and every file leans one way
  4  `status --exit-code`: at least one file needs a direction picked";

#[derive(Parser)]
#[command(
    name = "dotsync",
    version,
    about = "Manage and synchronize your dotfiles across machines",
    long_about = "Manage and synchronize your dotfiles across machines.\n\nWith no command, dotsync runs `status`.",
    after_help = EXIT_CODES,
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// What a run with no command takes: it is `status`.
    #[command(flatten)]
    status: StatusArgs,
}

#[derive(Subcommand)]
enum Command {
    /// Show where machine and mirror disagree, the mappings and the config (the default)
    Status(StatusArgs),
    /// Sync mirror -> machine (preview by default)
    Pull(SyncArgs),
    /// Sync machine -> mirror (preview by default)
    Push(SyncArgs),
    /// Watch sources and sync changes live (Ctrl+C to exit)
    Watch(WatchArgs),
    /// Write a starter configuration file
    Setup(SetupArgs),
    /// Print the colours this terminal is drawn with
    Palette(PaletteArgs),
}

/// What `push` and `pull` take.
#[derive(Args)]
struct SyncArgs {
    /// Narrow the run to these files or folders
    paths: Vec<String>,
    #[command(flatten)]
    show: ShowArgs,
    /// Apply changes (default is a preview)
    #[arg(short, long)]
    apply: bool,
    /// Skip the confirmation prompt
    #[arg(short, long, required_if_eq_all([("json", "true"), ("apply", "true")]))]
    yes: bool,
    /// Suppress the differences section
    #[arg(short, long)]
    quiet: bool,
    /// Show all output sections
    #[arg(short, long)]
    verbose: bool,
    /// Run hooks even when nothing changed
    #[arg(long)]
    force_hooks: bool,
    /// Show unified content diffs for modified files
    #[arg(long)]
    diff_content: bool,
    /// Ask the mirror's git remote what it has before reading
    #[arg(long)]
    fetch: bool,
    /// Print one JSON document instead of lines: the rows, or with --apply what was done
    #[arg(long, conflicts_with_all = ["quiet", "verbose", "diff_content"])]
    json: bool,
}

/// What `status`, and a run with no command, takes.
#[derive(Args)]
struct StatusArgs {
    #[command(flatten)]
    show: ShowArgs,
    /// Ask the mirror's git remote what it has before reading
    #[arg(long)]
    fetch: bool,
    /// Print one JSON document instead of lines
    #[arg(long)]
    json: bool,
    /// Answer in the exit code: 0 the sides agree, 3 every file leans one way, 4 one needs a direction
    #[arg(long)]
    exit_code: bool,
}

/// What `watch` takes.
#[derive(Args)]
struct WatchArgs {
    #[command(flatten)]
    show: ShowArgs,
    /// Suppress the line that says it is listening
    #[arg(short, long)]
    quiet: bool,
    /// Show all output sections
    #[arg(short, long)]
    verbose: bool,
}

/// What every verb with a cockpit takes.
#[derive(Args)]
struct ShowArgs {
    /// Path to the config file
    #[arg(short, long)]
    config: Option<String>,
    /// Print plain line output instead of the interactive screen
    #[arg(long)]
    no_tui: bool,
}

#[derive(Args)]
struct SetupArgs {
    /// Path to the config file
    #[arg(short, long)]
    config: Option<String>,
    /// Write a pointer at this configuration in your dotfiles repo
    #[arg(long)]
    source: Option<String>,
}

#[derive(Args)]
struct PaletteArgs {
    /// Print a JSON array instead of lines
    #[arg(long)]
    json: bool,
}

/// Whether the cockpit replaces the plain lines: only for a person at an
/// interactive terminal who has not opted out.
pub fn tui_enabled(env: &Env, stdin_tty: bool, stdout_tty: bool, opted_out: bool) -> bool {
    let set = |name: &str| env.get(name).is_some();
    let term = env.get("TERM").unwrap_or_default();
    !opted_out
        && !set("DOTSYNC_NO_TUI")
        && !set("CI")
        && !term.is_empty()
        && term != "dumb"
        && stdin_tty
        && stdout_tty
}

fn colour_on(env: &Env, terminal: bool) -> bool {
    terminal && env.get("NO_COLOR").is_none()
}

/// The face a run answers with, picked once, in `main`. It alone opens the
/// cockpit, puts one document and nothing else on stdout, and shapes what a
/// failure leaves on stderr (ADR 0017).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Face {
    Cockpit,
    Lines,
    Json,
}

impl Command {
    fn face(&self, env: &Env) -> Face {
        let (json, headless) = match self {
            Command::Status(args) => (args.json, args.exit_code || args.show.no_tui),
            Command::Pull(args) | Command::Push(args) => (
                args.json,
                args.apply || args.yes || args.quiet || args.show.no_tui,
            ),
            Command::Watch(args) => (false, args.quiet || args.show.no_tui),
            Command::Setup(_) => (false, true),
            Command::Palette(args) => (args.json, true),
        };
        if json {
            Face::Json
        } else if tui_enabled(
            env,
            io::stdin().is_terminal(),
            io::stdout().is_terminal(),
            headless,
        ) {
            Face::Cockpit
        } else {
            Face::Lines
        }
    }
}

/// Parses the arguments and runs the verb, returning the exit code. No verb
/// is `status` (ADR 0016).
pub fn main() -> i32 {
    let cli = Cli::parse();
    let env = Env::process();
    let command = cli.command.unwrap_or(Command::Status(cli.status));
    let face = command.face(&env);
    let answered = match &command {
        Command::Pull(args) => sync(Direction::Pull, "pull", args, face, &env),
        Command::Push(args) => sync(Direction::Push, "push", args, face, &env),
        Command::Status(args) => status(args, face, &env),
        Command::Watch(args) => watch_verb(args, face, &env),
        Command::Setup(args) => setup(args, &env),
        Command::Palette(_) => Ok(palette_verb(face, &env)),
    };
    answered.unwrap_or_else(|error| failed(&error, face, &env))
}

/// What stopped a verb, as its face reads it: one JSON object on stderr, the
/// labelled block at a terminal for a configuration, the plain line elsewhere.
fn failed(error: &Error, face: Face, env: &Env) -> i32 {
    match error {
        _ if face == Face::Json => eprintln!("{}", failure(error)),
        Error::Config(error) if read_by_a_person(env, io::stderr().is_terminal()) => {
            say(&Outcome::config_error(error, env), env)
        }
        _ => eprintln!("{error}"),
    }
    EXIT_FAILED
}

/// The reason, and the command that gets past it when there is one.
fn failure(error: &Error) -> serde_json::Value {
    match error {
        Error::Config(config) if config.kind == ConfigErrorKind::Missing => {
            let reason = config.message.lines().next().unwrap_or_default();
            let looked = reason.split_once(": ").map_or("", |(_, path)| path);
            json!({ "error": reason, "next": format!("dotsync setup -c {looked}") })
        }
        _ => json!({ "error": error.to_string(), "next": null }),
    }
}

fn config_path(given: &Option<String>, env: &Env) -> String {
    given.clone().unwrap_or_else(|| config::default_path(env))
}

fn palette_for(config: Option<&Config>, env: &Env, terminal: bool) -> Palette {
    let raw = config
        .map(|config| config.raw().clone())
        .unwrap_or_default();
    Palette::new(Depth::of(terminal, env), GlyphSet::load(&raw), &raw)
}

/// The configuration a `status`, a `push` or a `pull` runs on. One that
/// cannot be read fills the screen first where the cockpit would have opened.
fn load(given: &Option<String>, direction: Direction, face: Face, env: &Env) -> Result<Config> {
    Config::load(&config_path(given, env), direction, env).map_err(|error| {
        if face == Face::Cockpit {
            let _ = cockpit::term::run_blocking(&error, &palette_for(None, env, true));
        }
        error.into()
    })
}

/// Whether a stream is a terminal a person reads, which gets the labelled
/// block; anything else gets the plain lines.
fn read_by_a_person(env: &Env, terminal: bool) -> bool {
    let term = env.get("TERM").unwrap_or_default();
    terminal && env.get("CI").is_none() && !term.is_empty() && term != "dumb"
}

fn say(outcome: &Outcome, env: &Env) {
    for line in outcome.lines(&palette_for(None, env, true)) {
        if outcome.ok {
            println!("{line}");
        } else {
            eprintln!("{line}");
        }
    }
}

fn open_cockpit(session: Session, fetch: bool) -> Result<i32> {
    println!("{}", cockpit::term::run(session, fetch)?);
    Ok(EXIT_OK)
}

fn sync(
    direction: Direction,
    command: &'static str,
    args: &SyncArgs,
    face: Face,
    env: &Env,
) -> Result<i32> {
    let options = Options {
        apply: args.apply,
        yes: args.yes,
        quiet: args.quiet,
        verbose: args.verbose,
        force_hooks: args.force_hooks,
        diff_content: args.diff_content,
    };
    let config = load(&args.show.config, direction, face, env)?;
    let filter = Filter::new(&args.paths, config.env());

    if face == Face::Cockpit {
        let session = Session {
            palette: palette_for(Some(&config), env, true),
            config,
            command: command.to_string(),
            direction,
            options,
            filter,
        };
        return open_cockpit(session, args.fetch);
    }

    let stdout = io::stdout();
    let mut out = stdout.lock();
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut stderr = io::stderr();
    let caveats: Option<&mut dyn Write> = if io::stderr().is_terminal() {
        Some(&mut stderr)
    } else {
        None
    };
    let mut run = Run {
        config: &config,
        direction,
        log: Logger::new(&mut out, colour_on(env, io::stdout().is_terminal())),
        colors: Colors::load(config.raw()),
        icons: ui::icons(GlyphSet::load(config.raw()), config.raw()),
        options,
        stdin: &mut input,
        filter,
        caveats,
    };
    if face == Face::Json {
        println!("{}", run.document()?);
    } else {
        run.execute()?;
    }
    Ok(EXIT_OK)
}

/// `dotsync status`: the cockpit on the drift at a terminal. Anywhere else,
/// one line a file, `<lean> <held-by> <machine> <mirror> <reason>`, the reason
/// last since it holds spaces, then one line a mirror repository, `repo <root>
/// <branch> <upstream> <ahead> <behind> <dirty>`, with `-` for an absent
/// field; or all the cockpit's three views hold as one JSON document.
fn status(args: &StatusArgs, face: Face, env: &Env) -> Result<i32> {
    let config = load(&args.show.config, Direction::Push, face, env)?;
    if face == Face::Cockpit {
        let session = Session {
            palette: palette_for(Some(&config), env, true),
            config,
            command: "status".to_string(),
            direction: Direction::Push,
            options: Options::default(),
            filter: Filter::default(),
        };
        return open_cockpit(session, args.fetch);
    }

    let state = SyncState::load(&config.state_path());
    let found = drift::drift(&config, &state, args.fetch)?;
    if face == Face::Json {
        println!("{}", status_document(&config, &found));
    } else {
        print_drift(
            &found,
            &palette_for(Some(&config), env, io::stdout().is_terminal()),
        );
    }

    if let Some(reason) = found.unread() {
        Err(Error::Message(reason))
    } else if !args.exit_code || found.aligned() {
        Ok(EXIT_OK)
    } else if found.count(Lean::Conflict) + found.count(Lean::Unknown) > 0 {
        Ok(EXIT_UNDECIDED)
    } else {
        Ok(EXIT_DRIFT)
    }
}

fn presence_word(presence: Presence) -> &'static str {
    match presence {
        Presence::Both => "both",
        Presence::LocalOnly => "machine",
        Presence::RemoteOnly => "mirror",
    }
}

fn print_drift(found: &Drift, palette: &Palette) {
    for row in &found.rows {
        let token = match row.lean {
            Lean::Push => tokens::LEAN_PUSH,
            Lean::Pull => tokens::LEAN_PULL,
            Lean::Conflict => tokens::LEAN_CONFLICT,
            Lean::Unknown => tokens::TEXT_SECONDARY,
        };
        println!(
            "{} {} {} {} {}",
            palette.paint(token, row.lean.word()),
            presence_word(row.presence),
            row.local,
            row.remote,
            row.reason
        );
    }
    for repo in &found.repos {
        println!(
            "repo {} {} {} {} {} {}",
            repo.root,
            repo.branch,
            repo.upstream.as_deref().unwrap_or("-"),
            repo.ahead,
            repo.behind,
            repo.dirty
        );
    }
    if io::stderr().is_terminal() {
        for caveat in drift::repo_caveats(&found.repos) {
            eprintln!("warning: {caveat}");
        }
    }
}

/// What the cockpit's Drift, Mappings and Config views hold. A mapping's
/// flags are one character each (`!` force, `>` only, `x` ignore, `@` hooks,
/// `?` invalid), `-` for none.
fn status_document(config: &Config, found: &Drift) -> serde_json::Value {
    let mappings = config.mappings();
    let drift: Vec<_> = found
        .rows
        .iter()
        .map(|row| {
            json!({
                "lean": row.lean.word(),
                "held_by": presence_word(row.presence),
                "machine": row.local,
                "mirror": row.remote,
                "reason": row.reason,
            })
        })
        .collect();
    let repositories: Vec<_> = found
        .repos
        .iter()
        .map(|repo| {
            json!({
                "root": repo.root,
                "branch": repo.branch,
                "upstream": repo.upstream,
                "ahead": repo.ahead,
                "behind": repo.behind,
                "dirty": repo.dirty,
            })
        })
        .collect();
    let mut caveats = found.caveats();
    caveats.extend(run::self_reference_caveats(config, &mappings));
    let rows: Vec<_> = mappings
        .iter()
        .map(cockpit::MappingView::of)
        .map(|view| {
            let flags: String = [
                (view.flags.force, '!'),
                (view.flags.only, '>'),
                (view.flags.ignore, 'x'),
                (view.flags.hooks, '@'),
                (view.flags.invalid, '?'),
            ]
            .into_iter()
            .filter_map(|(on, mark)| on.then_some(mark))
            .collect();
            json!({
                "flags": if flags.is_empty() { "-" } else { &flags },
                "scope": view.scope.label,
                "path": view.scope.path,
                "destination": view.scope.dest,
                "src": view.real_src,
                "dest": view.real_dest,
                "only": view.only,
                "ignore": view.ignore,
                "hooks": view.hooks,
                "invalid": view.invalid.as_ref().map(|(reason, _)| reason),
            })
        })
        .collect();
    let provenance = config.provenance();
    let variables: Vec<_> = run::env_var_names(&mappings)
        .into_iter()
        .map(|name| json!({ "value": config.env().get(&name), "name": name }))
        .collect();
    json!({
        "drift": drift,
        "repositories": repositories,
        "caveats": caveats,
        "mappings": rows,
        "configuration": {
            "file": provenance.effective_path(),
            "pointer": provenance.source.as_ref().map(|_| &provenance.host),
            "includes": provenance.includes,
            "backups": config.backups_root(),
            "variables": variables,
        },
    })
}

fn watch_verb(args: &WatchArgs, face: Face, env: &Env) -> Result<i32> {
    let config = Config::load_watch(&config_path(&args.show.config, env), env)?;
    if face == Face::Cockpit {
        let palette = palette_for(Some(&config), env, true);
        for line in cockpit::watch::run(&config, &palette)? {
            println!("{line}");
        }
        return Ok(EXIT_OK);
    }
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let mut log = Logger::new(&mut out, colour_on(env, io::stdout().is_terminal()));
    let icons = ui::icons(GlyphSet::load(config.raw()), config.raw());
    let options = Options {
        quiet: args.quiet,
        verbose: args.verbose,
        ..Options::default()
    };
    watch::watch(&config, &mut log, &icons, &options)?;
    Ok(EXIT_OK)
}

fn setup(args: &SetupArgs, env: &Env) -> Result<i32> {
    let path = config_path(&args.config, env);
    let written = match &args.source {
        Some(source) => config::write_source_pointer(&path, source, env),
        None => config::write_default(&path, env),
    };
    let terminal = match &written {
        Ok(_) => std::io::stdout().is_terminal(),
        Err(_) => std::io::stderr().is_terminal(),
    };
    if read_by_a_person(env, terminal) {
        let outcome = setup_outcome(&written, &path, args.source.as_deref(), env);
        say(&outcome, env);
        return Ok(if outcome.ok { EXIT_OK } else { EXIT_FAILED });
    }
    let path = written?;
    if args.source.is_some() {
        println!("Wrote dotsync config pointer to {path}");
    } else {
        println!("Wrote starter dotsync config to {path}");
    }
    Ok(EXIT_OK)
}

/// What `setup` did or refused to do, as the block a terminal gets.
fn setup_outcome(
    written: &std::result::Result<String, ConfigError>,
    path: &str,
    source: Option<&str>,
    env: &Env,
) -> Outcome {
    let tilde = |path: &str| paths::tilde(&paths::expand_path(path, env), env);
    let refused = |headline: &str, facts: Vec<(&'static str, String)>, closing: &str| Outcome {
        ok: false,
        headline: headline.to_string(),
        facts,
        closing: Some(closing.to_string()),
    };
    let cause = |message: &str| {
        message
            .rsplit_once(": ")
            .map(|(_, cause)| cause.to_string())
            .unwrap_or_default()
    };
    match (written, source) {
        (Ok(file), Some(source)) => {
            let absolute = paths::expand_path(&paths::expand_env_vars(source, env), env);
            Outcome {
                ok: true,
                headline: "wrote a pointer to your configuration".to_string(),
                facts: vec![
                    ("file", paths::tilde(file, env)),
                    (
                        "points at",
                        format!("{absolute}  written absolute, so a scheduled run finds it"),
                    ),
                    (
                        "next",
                        format!(
                            "edit {} — it governs the next run",
                            paths::tilde(&absolute, env)
                        ),
                    ),
                ],
                closing: None,
            }
        }
        (Ok(file), None) => Outcome {
            ok: true,
            headline: "wrote a starter configuration".to_string(),
            facts: vec![
                ("file", paths::tilde(file, env)),
                (
                    "holds",
                    "one two-way mapping for nvim, and commented examples of the shorthands and overrides"
                        .to_string(),
                ),
                ("next", "edit it, then run `dotsync`".to_string()),
            ],
            closing: None,
        },
        (Err(error), _) if error.message.contains("already exists") => refused(
            "a configuration already exists",
            vec![
                ("file", tilde(path)),
                (
                    "next",
                    "remove it first, or pass `-c` to write elsewhere".to_string(),
                ),
            ],
            "it was left as it was — nothing was changed",
        ),
        (Err(error), Some(source)) if error.message.contains("Source file not found") => {
            refused(
                "source file not found",
                vec![
                    ("source", tilde(&paths::expand_env_vars(source, env))),
                    (
                        "next",
                        "check the path, then run `dotsync setup --source` again".to_string(),
                    ),
                ],
                "no pointer was written — nothing was changed",
            )
        }
        (Err(error), _) => {
            let directory = error.message.contains("config directory");
            let expanded = paths::expand_path(path, env);
            refused(
                if directory {
                    "couldn't create the config directory"
                } else {
                    "couldn't write the config file"
                },
                vec![
                    if directory {
                        ("directory", paths::tilde(&paths::dir_name(&expanded), env))
                    } else {
                        ("file", paths::tilde(&expanded, env))
                    },
                    ("cause", cause(&error.message)),
                    ("next", "pass `-c` a path you can write".to_string()),
                ],
                "nothing was changed",
            )
        }
    }
}

/// `dotsync palette`: every colour decision at the depth this terminal gets,
/// `<name> <depth> <value>` a line, only the value painted, in itself.
fn palette_verb(face: Face, env: &Env) -> i32 {
    let palette = palette_for(None, env, io::stdout().is_terminal());
    let depth = palette.depth().word();
    if face == Face::Json {
        let rows: Vec<_> = tokens::DECISIONS
            .iter()
            .map(|token| json!({ "name": token.name, "depth": depth, "value": palette.value(*token) }))
            .collect();
        println!("{}", serde_json::Value::Array(rows));
    } else {
        for token in tokens::DECISIONS {
            let value = palette.value(*token).unwrap_or_else(|| "-".to_string());
            println!("{} {depth} {}", token.name, palette.paint(*token, &value));
        }
    }
    EXIT_OK
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn the_command_line_is_well_formed() {
        Cli::command().debug_assert();
    }

    #[test]
    fn the_cockpit_opens_only_for_a_person_at_a_usable_terminal() {
        let env = |pairs: &[(&str, &str)]| Env::fixed(pairs.iter().map(|(k, v)| (*k, *v)));
        let usable = env(&[("TERM", "xterm-256color")]);
        assert!(tui_enabled(&usable, true, true, false));
        assert!(!tui_enabled(&usable, true, false, false), "piped output");
        assert!(!tui_enabled(&usable, false, true, false), "piped input");
        assert!(!tui_enabled(&usable, true, true, true), "--no-tui");
        assert!(!tui_enabled(&env(&[("TERM", "dumb")]), true, true, false));
        assert!(!tui_enabled(&env(&[]), true, true, false), "no TERM");
        assert!(!tui_enabled(
            &env(&[("TERM", "xterm"), ("CI", "true")]),
            true,
            true,
            false
        ));
        assert!(!tui_enabled(
            &env(&[("TERM", "xterm"), ("DOTSYNC_NO_TUI", "1")]),
            true,
            true,
            false
        ));
    }

    #[test]
    fn no_command_is_status_and_takes_its_flags() {
        let bare = Cli::parse_from(["dotsync"]);
        assert!(bare.command.is_none());
        let cli = Cli::parse_from([
            "dotsync",
            "--fetch",
            "-c",
            "/x",
            "--no-tui",
            "--json",
            "--exit-code",
        ]);
        assert!(cli.command.is_none());
        assert!(cli.status.fetch && cli.status.show.no_tui);
        assert!(cli.status.json && cli.status.exit_code);
        assert_eq!(cli.status.show.config.as_deref(), Some("/x"));
    }

    #[test]
    fn only_the_function_every_failure_goes_through_puts_an_error_on_stderr() {
        let verbs = include_str!("cli.rs").split("#[cfg(test)]").next().unwrap();
        for report in [
            "eprintln!(\"{error}\")",
            "eprintln!(\"{}\", failure(error))",
            "Outcome::config_error(",
        ] {
            assert_eq!(verbs.matches(report).count(), 1, "{report}");
        }
        let reported = verbs.split("fn failed(").nth(1).unwrap();
        let reported = reported.split("\n}\n").next().unwrap();
        assert_eq!(reported.matches("eprintln!").count(), 2, "{reported}");
        assert_eq!(reported.matches("Outcome::config_error(").count(), 1);
    }
}
