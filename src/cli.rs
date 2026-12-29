//! The command line: which verbs exist, what each flag means, which renderer
//! a run gets, and the exit code it answers with.
//!
//! A preview a person is watching opens the cockpit; anything piped, quiet,
//! unattended or applied runs as plain lines, unchanged. Every read the
//! cockpit shows is also a verb with a stable plain line and `--json`.

use std::io::{self, IsTerminal, Write};

use clap::{Args, Parser, Subcommand};
use serde_json::json;

use crate::cockpit::{self, Session};
use crate::config::{self, Config, Direction};
use crate::drift::{self, Lean, Presence};
use crate::error::ConfigError;
use crate::outcome::Outcome;
use crate::paths::{self, Env};
use crate::plan::Filter;
use crate::render::{Colors, Logger};
use crate::run::{Options, Run};
use crate::state::SyncState;
use crate::ui::{self, Depth, Palette, tokens};
use crate::watch;

/// The run did what was asked.
pub const EXIT_OK: i32 = 0;
/// The run could not start or finish.
pub const EXIT_FAILED: i32 = 1;
/// `drift`: the two sides differ, and every difference leans one way.
pub const EXIT_DRIFT: i32 = 3;
/// `drift`: at least one difference needs a person to pick a direction.
pub const EXIT_UNDECIDED: i32 = 4;

#[derive(Parser)]
#[command(
    name = "dotsync",
    version,
    about = "Manage and synchronize your dotfiles across machines",
    long_about = "Manage and synchronize your dotfiles across machines.\n\nWith no command, dotsync runs `status`.",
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
    /// Print each file machine and mirror disagree on, and which way it leans
    Drift(DriftArgs),
    /// Print each mapping: its flags, its scope, its path and where it goes
    Mappings(MappingsArgs),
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
    #[arg(short, long)]
    yes: bool,
    /// Suppress the differences section
    #[arg(short, long)]
    quiet: bool,
    /// Run hooks even when nothing changed
    #[arg(long)]
    force_hooks: bool,
    /// Show unified content diffs for modified files
    #[arg(long)]
    diff_content: bool,
    /// Ask the mirror's git remote what it has before reading
    #[arg(long)]
    fetch: bool,
}

/// What `status`, and a run with no command, takes.
#[derive(Args)]
struct StatusArgs {
    #[command(flatten)]
    show: ShowArgs,
    /// Ask the mirror's git remote what it has before reading
    #[arg(long)]
    fetch: bool,
}

/// What `watch` takes.
#[derive(Args)]
struct WatchArgs {
    #[command(flatten)]
    show: ShowArgs,
    /// Suppress the line that says it is listening
    #[arg(short, long)]
    quiet: bool,
}

/// What every verb with a cockpit and plain sections takes.
#[derive(Args)]
struct ShowArgs {
    /// Path to the config file
    #[arg(short, long)]
    config: Option<String>,
    /// Show all output sections
    #[arg(short, long)]
    verbose: bool,
    /// Print plain line output instead of the interactive screen
    #[arg(long)]
    no_tui: bool,
}

#[derive(Args)]
struct DriftArgs {
    /// Path to the config file
    #[arg(short, long)]
    config: Option<String>,
    /// Print one JSON object instead of lines
    #[arg(long)]
    json: bool,
    /// Ask the mirror's git remote what it has before reading
    #[arg(long)]
    fetch: bool,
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

fn fail(error: impl std::fmt::Display) -> i32 {
    eprintln!("{error}");
    EXIT_FAILED
}

/// Parses the arguments and runs the verb, returning the exit code. No verb
/// is `status` (ADR 0016).
pub fn main() -> i32 {
    let cli = Cli::parse();
    let env = Env::process();
    match cli.command.unwrap_or(Command::Status(cli.status)) {
        Command::Pull(args) => sync(Direction::Pull, Asked::run("pull", &args), &env),
        Command::Push(args) => sync(Direction::Push, Asked::run("push", &args), &env),
        Command::Status(args) => sync(Direction::Push, Asked::status(&args), &env),
        Command::Drift(args) => drift_verb(&args, &env),
        Command::Mappings(args) => mappings_verb(&args, &env),
        Command::Watch(args) => watch_verb(&args, &env),
        Command::Setup(args) => setup(&args, &env),
        Command::Palette(args) => palette_verb(&args, &env),
    }
}

/// What a `push`, a `pull` or a `status` asked for, in one shape.
struct Asked<'a> {
    command: &'static str,
    options: Options,
    show: &'a ShowArgs,
    paths: &'a [String],
    fetch: bool,
}

impl<'a> Asked<'a> {
    fn run(command: &'static str, args: &'a SyncArgs) -> Asked<'a> {
        Asked {
            command,
            options: Options {
                apply: args.apply,
                yes: args.yes,
                quiet: args.quiet,
                verbose: args.show.verbose,
                force_hooks: args.force_hooks,
                diff_content: args.diff_content,
                config_only: false,
            },
            show: &args.show,
            paths: &args.paths,
            fetch: args.fetch,
        }
    }

    fn status(args: &'a StatusArgs) -> Asked<'a> {
        Asked {
            command: "status",
            options: Options {
                verbose: args.show.verbose,
                config_only: true,
                ..Options::default()
            },
            show: &args.show,
            paths: &[],
            fetch: args.fetch,
        }
    }
}

fn config_path(given: &Option<String>, env: &Env) -> String {
    given.clone().unwrap_or_else(|| config::default_path(env))
}

fn palette_for(config: Option<&Config>, env: &Env, terminal: bool) -> Palette {
    let raw = config
        .map(|config| config.raw().clone())
        .unwrap_or_default();
    let form = ui::glyph_form(terminal, config.and_then(Config::glyphs), env);
    Palette::new(Depth::of(terminal, env), form, &raw)
}

fn load_failed(error: &ConfigError, cockpit: bool, env: &Env) -> i32 {
    if cockpit {
        let _ = cockpit::term::run_blocking(error, &palette_for(None, env, true));
    }
    config_failed(error, env)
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

fn config_failed(error: &ConfigError, env: &Env) -> i32 {
    if !read_by_a_person(env, std::io::stderr().is_terminal()) {
        return fail(error);
    }
    say(&Outcome::config_error(error, env), env);
    EXIT_FAILED
}

fn sync(direction: Direction, asked: Asked, env: &Env) -> i32 {
    let Asked {
        command,
        options,
        show,
        paths,
        fetch,
    } = asked;
    let preview = !options.apply && !options.quiet && !options.yes;
    let stdout_tty = io::stdout().is_terminal();
    let cockpit = preview && tui_enabled(env, io::stdin().is_terminal(), stdout_tty, show.no_tui);
    let path = config_path(&show.config, env);

    let config = match Config::load(&path, direction, env) {
        Ok(config) => config,
        Err(error) => return load_failed(&error, cockpit, env),
    };
    let filter = Filter::new(paths, config.env());
    let glyphs = ui::glyph_form(read_by_a_person(env, stdout_tty), config.glyphs(), env);

    if cockpit {
        let session = Session {
            palette: palette_for(Some(&config), env, true),
            config,
            command: command.to_string(),
            direction,
            options,
            filter,
        };
        return match cockpit::term::run(session, fetch) {
            Ok(line) => {
                println!("{line}");
                EXIT_OK
            }
            Err(error) => fail(error),
        };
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
        log: Logger::new(&mut out, colour_on(env, stdout_tty)),
        colors: Colors::load(config.raw()),
        icons: ui::icons(glyphs, config.raw()),
        options,
        stdin: &mut input,
        filter,
        caveats,
    };
    match run.execute() {
        Ok(()) => EXIT_OK,
        Err(error) => fail(error),
    }
}

fn watch_verb(args: &WatchArgs, env: &Env) -> i32 {
    let path = config_path(&args.show.config, env);
    let config = match Config::load_watch(&path, env) {
        Ok(config) => config,
        Err(error) => return config_failed(&error, env),
    };
    let screen = !args.quiet
        && tui_enabled(
            env,
            io::stdin().is_terminal(),
            io::stdout().is_terminal(),
            args.show.no_tui,
        );
    if screen {
        let palette = palette_for(Some(&config), env, true);
        return match cockpit::watch::run(&config, &palette) {
            Ok(lines) => {
                for line in lines {
                    println!("{line}");
                }
                EXIT_OK
            }
            Err(error) => fail(error),
        };
    }
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let mut log = Logger::new(&mut out, colour_on(env, io::stdout().is_terminal()));
    let terminal = read_by_a_person(env, io::stdout().is_terminal());
    let icons = ui::icons(ui::glyph_form(terminal, config.glyphs(), env), config.raw());
    let options = Options {
        quiet: args.quiet,
        verbose: args.show.verbose,
        ..Options::default()
    };
    let result = watch::watch(&config, &mut log, &icons, &options);
    match result {
        Ok(()) => EXIT_OK,
        Err(error) => fail(error),
    }
}

fn setup(args: &SetupArgs, env: &Env) -> i32 {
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
        return if outcome.ok { EXIT_OK } else { EXIT_FAILED };
    }
    match written {
        Ok(path) if args.source.is_some() => {
            println!("Wrote dotsync config pointer to {path}");
            EXIT_OK
        }
        Ok(path) => {
            println!("Wrote starter dotsync config to {path}");
            EXIT_OK
        }
        Err(error) => fail(error),
    }
}

/// What `setup` did or refused to do, as the block a terminal gets.
fn setup_outcome(
    written: &Result<String, ConfigError>,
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

#[derive(Args)]
struct MappingsArgs {
    /// Path to the config file
    #[arg(short, long)]
    config: Option<String>,
    /// Print one JSON object instead of lines
    #[arg(long)]
    json: bool,
}

/// `dotsync mappings`: one line a mapping, `<flags> <scope> <path>
/// <destination>`, in columns. The flags are one character each (`!` force,
/// `>` only, `x` ignore, `@` hooks, `?` invalid), and `-` stands for no flag
/// and for a destination that is the path again under the other root.
fn mappings_verb(args: &MappingsArgs, env: &Env) -> i32 {
    let path = config_path(&args.config, env);
    let config = match Config::load(&path, Direction::Push, env) {
        Ok(config) => config,
        Err(error) => return config_failed(&error, env),
    };
    let views: Vec<cockpit::MappingView> = config
        .mappings()
        .iter()
        .map(cockpit::MappingView::of)
        .collect();
    let flags = |view: &cockpit::MappingView| -> String {
        let set: String = [
            (view.flags.force, '!'),
            (view.flags.only, '>'),
            (view.flags.ignore, 'x'),
            (view.flags.hooks, '@'),
            (view.flags.invalid, '?'),
        ]
        .into_iter()
        .filter_map(|(on, mark)| on.then_some(mark))
        .collect();
        if set.is_empty() { "-".to_string() } else { set }
    };
    if args.json {
        let rows: Vec<_> = views
            .iter()
            .map(|view| {
                json!({
                    "flags": flags(view),
                    "scope": view.scope.label,
                    "path": view.scope.path,
                    "destination": view.scope.dest,
                    "src": view.real_src,
                    "dest": view.real_dest,
                    "invalid": view.invalid.as_ref().map(|(reason, _)| reason),
                })
            })
            .collect();
        println!("{}", json!({ "mappings": rows }));
        return EXIT_OK;
    }
    let palette = palette_for(Some(&config), env, io::stdout().is_terminal());
    let cells: Vec<[String; 4]> = views
        .iter()
        .map(|view| {
            [
                flags(view),
                view.scope.label.replace(' ', ""),
                view.scope.path.clone(),
                view.scope.dest.clone().unwrap_or_else(|| "-".to_string()),
            ]
        })
        .collect();
    let widest = |at: usize| {
        cells
            .iter()
            .map(|row| row[at].chars().count())
            .max()
            .unwrap_or(0)
    };
    let (flag_width, scope_width, path_width) = (widest(0), widest(1), widest(2));
    for (view, [flags, scope, path, dest]) in views.iter().zip(&cells) {
        let line =
            format!("{flags:<flag_width$}  {scope:<scope_width$}  {path:<path_width$}  {dest}");
        if view.flags.invalid {
            println!("{}", palette.paint(tokens::FLAG_INVALID, &line));
        } else {
            println!("{line}");
        }
    }
    EXIT_OK
}

fn presence_word(presence: Presence) -> &'static str {
    match presence {
        Presence::Both => "both",
        Presence::LocalOnly => "machine",
        Presence::RemoteOnly => "mirror",
    }
}

/// `dotsync drift`: one line a file, `<lean> <held-by> <machine> <mirror>
/// <reason>`, the reason last since it holds spaces, then one line a mirror
/// repository, `repo <root> <branch> <upstream> <ahead> <behind> <dirty>`,
/// with `-` for an absent field.
fn drift_verb(args: &DriftArgs, env: &Env) -> i32 {
    let path = config_path(&args.config, env);
    let config = match Config::load(&path, Direction::Push, env) {
        Ok(config) => config,
        Err(error) => return config_failed(&error, env),
    };
    let state = SyncState::load(&config.state_path());
    let found = match drift::drift(&config, &state, args.fetch) {
        Ok(found) => found,
        Err(error) => return fail(error),
    };

    if args.json {
        let rows: Vec<_> = found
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
        let repos: Vec<_> = found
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
        println!(
            "{}",
            json!({ "rows": rows, "repos": repos, "caveats": found.caveats() })
        );
    } else {
        let palette = palette_for(Some(&config), env, io::stdout().is_terminal());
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

    if let Some(reason) = found.unread() {
        fail(reason)
    } else if found.aligned() {
        EXIT_OK
    } else if found.count(Lean::Conflict) + found.count(Lean::Unknown) > 0 {
        EXIT_UNDECIDED
    } else {
        EXIT_DRIFT
    }
}

/// `dotsync palette`: every colour decision at the depth this terminal gets,
/// `<name> <depth> <value>` a line, only the value painted, in itself.
fn palette_verb(args: &PaletteArgs, env: &Env) -> i32 {
    let palette = palette_for(None, env, io::stdout().is_terminal());
    let depth = palette.depth().word();
    if args.json {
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
        let cli = Cli::parse_from(["dotsync", "--fetch", "-c", "/x", "--no-tui", "-v"]);
        assert!(cli.command.is_none());
        assert!(cli.status.fetch && cli.status.show.no_tui && cli.status.show.verbose);
        assert_eq!(cli.status.show.config.as_deref(), Some("/x"));
        let asked = Asked::status(&cli.status);
        assert_eq!(asked.command, "status");
        assert!(asked.options.config_only);
    }

    #[test]
    fn every_verb_reports_a_configuration_it_cannot_load_through_one_function() {
        let verbs = include_str!("cli.rs").split("#[cfg(test)]").next().unwrap();
        let loads: Vec<&str> = verbs.split("Config::load").skip(1).collect();
        assert!(!loads.is_empty());
        for load in loads {
            let arm = load
                .split("Err(error) => return ")
                .nth(1)
                .and_then(|rest| rest.lines().next())
                .unwrap_or_default();
            assert!(
                arm.starts_with("config_failed(&error, ")
                    || arm.starts_with("load_failed(&error, "),
                "a configuration that fails to load goes to `{arm}`"
            );
        }
    }

    /// The palette the cockpit opens with, under a configuration holding
    /// `declared` and two mappings, in `env`.
    fn cockpit_palette(declared: &str, env: &Env) -> Palette {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dotsync.toml");
        let mappings = "[[sync.mappings]]\nlocal = \"/a\"\nremote = \"/b\"\n";
        std::fs::write(&path, format!("{declared}{mappings}")).unwrap();
        let config = Config::load(path.to_str().unwrap(), Direction::Push, env).unwrap();
        palette_for(Some(&config), env, true)
    }

    /// Every glyph the cockpit draws, read as the shared widgets and dotsync's
    /// own components read them.
    fn drawn(palette: &Palette) -> Vec<String> {
        use cli_ui::Theme;
        let glyphs = palette.glyphs();
        let mut drawn: Vec<String> = [
            glyphs.ribbon_open,
            glyphs.ribbon_close,
            glyphs.key_enter,
            glyphs.key_space,
            glyphs.spinner,
            glyphs.level_error,
            glyphs.punct_ellipsis,
            palette.glyph(tokens::GLYPH_CHECK_ON),
        ]
        .map(str::to_string)
        .to_vec();
        drawn.push(palette.icons.created.trim_end().to_string());
        drawn.push(palette.icons.force.trim_end().to_string());
        drawn
    }

    fn in_form(form: cli_ui::GlyphForm) -> Vec<String> {
        [
            tokens::GLYPH_RIBBON_OPEN,
            tokens::GLYPH_RIBBON_CLOSE,
            tokens::GLYPH_KEY_ENTER,
            tokens::GLYPH_KEY_SPACE,
            tokens::GLYPH_SPINNER,
            tokens::GLYPH_LEVEL_ERROR,
            tokens::GLYPH_PUNCT_ELLIPSIS,
            tokens::GLYPH_CHECK_ON,
            tokens::GLYPH_CHANGE_ADDED,
            tokens::GLYPH_FLAG_FORCE,
        ]
        .map(|glyph| glyph.drawn(form).to_string())
        .to_vec()
    }

    fn utf8() -> Env {
        Env::fixed([("LANG", "en_GB.UTF-8"), ("TERM", "xterm-256color")])
    }

    #[test]
    fn with_no_configuration_the_cockpit_draws_the_icon_font_form() {
        let palette = cockpit_palette("", &utf8());
        assert_eq!(drawn(&palette), in_form(cli_ui::GlyphForm::Nerd));
    }

    #[test]
    fn a_declared_glyphs_value_other_than_nerd_is_kept_on_a_utf8_terminal() {
        for form in cli_ui::GlyphForm::ALL {
            let palette = cockpit_palette(&format!("[ui]\nglyphs = \"{form}\"\n"), &utf8());
            assert_eq!(drawn(&palette), in_form(form), "{form}");
        }
    }

    #[test]
    fn a_terminal_whose_locale_is_not_utf8_draws_ascii_whatever_is_declared() {
        let c = Env::fixed([("LC_ALL", "C"), ("LANG", "en_GB.UTF-8")]);
        assert_eq!(
            drawn(&cockpit_palette("", &c)),
            in_form(cli_ui::GlyphForm::Ascii)
        );
        for form in cli_ui::GlyphForm::ALL {
            let palette = cockpit_palette(&format!("[ui]\nglyphs = \"{form}\"\n"), &c);
            assert_eq!(drawn(&palette), in_form(cli_ui::GlyphForm::Ascii), "{form}");
        }
    }
}
