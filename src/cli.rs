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
use crate::error::{ConfigError, Error};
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
/// `drift`: the two sides differ, and every difference leans one way.
pub const EXIT_DRIFT: i32 = 3;
/// `drift`: at least one difference needs a person to pick a direction.
pub const EXIT_UNDECIDED: i32 = 4;

#[derive(Parser)]
#[command(
    name = "dotsync",
    version,
    about = "Manage and synchronize your dotfiles across machines"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Sync mirror -> machine (preview by default)
    Pull(SyncArgs),
    /// Sync machine -> mirror (preview by default)
    Push(SyncArgs),
    /// Preview machine -> mirror changes without applying
    Diff(SyncArgs),
    /// Show where machine and mirror disagree, the mappings and the config
    Status(SyncArgs),
    /// Print each file machine and mirror disagree on, and which way it leans
    Drift(DriftArgs),
    /// Print each mapping: its flags, its scope, its path and where it goes
    Mappings(MappingsArgs),
    /// Watch sources and sync changes live (Ctrl+C to exit)
    Watch(SyncArgs),
    /// Write a starter configuration file
    #[command(alias = "init")]
    Setup(SetupArgs),
    /// Print the colours this terminal is drawn with
    Palette(PaletteArgs),
}

#[derive(Args, Default)]
struct SyncArgs {
    /// Narrow the run to these files or folders
    paths: Vec<String>,
    /// Path to the config file
    #[arg(short, long)]
    config: Option<String>,
    /// Apply changes (default is a dry-run preview)
    #[arg(short, long)]
    apply: bool,
    /// Preview changes without applying (default)
    #[arg(long)]
    dry_run: bool,
    /// Skip the confirmation prompt
    #[arg(short, long)]
    yes: bool,
    /// Suppress the differences section
    #[arg(short, long)]
    quiet: bool,
    /// Show all output sections
    #[arg(short, long)]
    verbose: bool,
    /// Create missing destination directories
    #[arg(long)]
    create_dest: bool,
    /// Run hooks even when nothing changed
    #[arg(long)]
    force_hooks: bool,
    /// Show the mappings and differences legends
    #[arg(long)]
    legend: bool,
    /// Show the mappings table
    #[arg(long)]
    show_mappings: bool,
    /// Show referenced environment variables
    #[arg(long)]
    show_env: bool,
    /// Show the resolved options
    #[arg(long)]
    show_options: bool,
    /// Show only the differences section
    #[arg(long)]
    only_diff: bool,
    /// Show only config/options
    #[arg(long)]
    only_config: bool,
    /// Show only the mappings table
    #[arg(long)]
    only_mappings: bool,
    /// Show unified content diffs for modified files
    #[arg(long)]
    diff_content: bool,
    /// Ask the mirror's git remote what it has before reading
    #[arg(long)]
    fetch: bool,
    /// Print classic line output instead of the interactive screen
    #[arg(long)]
    no_tui: bool,
    #[arg(long, hide = true)]
    trace: bool,
    #[arg(long, hide = true)]
    no_legend: bool,
    #[arg(long, hide = true)]
    no_config: bool,
    #[arg(long, hide = true)]
    no_mappings: bool,
    #[arg(long, hide = true)]
    no_diff_legend: bool,
    #[arg(long, hide = true)]
    no_diff: bool,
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

/// Parses the arguments and runs the verb, returning the exit code.
pub fn main() -> i32 {
    let cli = Cli::parse();
    let env = Env::process();
    match cli.command {
        Command::Pull(args) => sync("pull", Direction::Pull, args, &env),
        Command::Push(args) => sync("push", Direction::Push, args, &env),
        Command::Diff(args) => sync(
            "diff",
            Direction::Push,
            SyncArgs {
                apply: false,
                ..args
            },
            &env,
        ),
        Command::Status(args) => sync(
            "status",
            Direction::Push,
            SyncArgs {
                apply: false,
                only_config: true,
                only_mappings: true,
                ..args
            },
            &env,
        ),
        Command::Drift(args) => drift_verb(&args, &env),
        Command::Mappings(args) => mappings_verb(&args, &env),
        Command::Watch(args) => watch_verb(&args, &env),
        Command::Setup(args) => setup(&args, &env),
        Command::Palette(args) => palette_verb(&args, &env),
    }
}

fn options(command: &str, args: &SyncArgs) -> Options {
    Options {
        command: command.to_string(),
        apply: args.apply && !args.dry_run,
        yes: args.yes,
        quiet: args.quiet,
        verbose: args.verbose,
        create_dest: args.create_dest,
        force_hooks: args.force_hooks,
        legend: args.legend,
        show_mappings: args.show_mappings,
        show_env: args.show_env,
        show_options: args.show_options,
        only_config: args.only_config,
        only_mappings: args.only_mappings,
        diff_content: args.diff_content,
        non_interactive: false,
    }
}

fn palette_for(config: Option<&Config>, env: &Env, terminal: bool) -> Palette {
    let raw = config
        .map(|config| config.raw().clone())
        .unwrap_or_default();
    Palette::new(Depth::of(terminal, env), GlyphSet::load(&raw), &raw)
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

fn sync(command: &str, direction: Direction, args: SyncArgs, env: &Env) -> i32 {
    let options = options(command, &args);
    let preview = !options.apply && !options.quiet && !options.yes;
    let stdout_tty = io::stdout().is_terminal();
    let cockpit = preview && tui_enabled(env, io::stdin().is_terminal(), stdout_tty, args.no_tui);
    let path = args
        .config
        .clone()
        .unwrap_or_else(|| config::default_path(env));

    let config = match Config::load(&path, direction, env) {
        Ok(config) => config,
        Err(error) => return load_failed(&error, cockpit, env),
    };
    let filter = Filter::new(&args.paths, config.env());
    let glyphs = GlyphSet::load(config.raw());

    if cockpit {
        let mut sink = io::sink();
        let created = run::ensure_destinations(
            &config.mappings(),
            &options,
            &mut Logger::new(&mut sink, false),
            &mut io::empty(),
        );
        let session = Session {
            palette: palette_for(Some(&config), env, true),
            config,
            command: command.to_string(),
            direction,
            options,
            filter,
            created,
        };
        return match cockpit::term::run(&session, args.fetch) {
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

fn watch_verb(args: &SyncArgs, env: &Env) -> i32 {
    let path = args
        .config
        .clone()
        .unwrap_or_else(|| config::default_path(env));
    let config = match Config::load_watch(&path, env) {
        Ok(config) => config,
        Err(error) => return fail(error),
    };
    let screen = !args.quiet
        && tui_enabled(
            env,
            io::stdin().is_terminal(),
            io::stdout().is_terminal(),
            args.no_tui,
        );
    if screen {
        let mut sink = io::sink();
        run::ensure_destinations(
            &config.mappings(),
            &Options {
                non_interactive: true,
                ..options("watch", args)
            },
            &mut Logger::new(&mut sink, false),
            &mut io::empty(),
        );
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
    let icons = ui::icons(GlyphSet::load(config.raw()), config.raw());
    let result = watch::watch(
        &config,
        &mut log,
        &icons,
        &options("watch", args),
        &mut io::stdin().lock(),
    );
    match result {
        Ok(()) => EXIT_OK,
        Err(error) => fail(error),
    }
}

fn setup(args: &SetupArgs, env: &Env) -> i32 {
    let path = args
        .config
        .clone()
        .unwrap_or_else(|| config::default_path(env));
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
                ("next", "edit it, then run `dotsync status`".to_string()),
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
    let path = args
        .config
        .clone()
        .unwrap_or_else(|| config::default_path(env));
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
    let path = args
        .config
        .clone()
        .unwrap_or_else(|| config::default_path(env));
    let config = match Config::load(&path, Direction::Push, env) {
        Ok(config) => config,
        Err(error) => return fail(Error::Config(error)),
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
            json!({ "rows": rows, "repos": repos, "caveats": found.repo_caveats() })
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
            for caveat in found.repo_caveats() {
                eprintln!("warning: {caveat}");
            }
        }
    }

    if found.aligned() {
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
    fn a_dry_run_wins_over_apply_and_the_deprecated_flags_are_still_accepted() {
        let cli = Cli::parse_from([
            "dotsync",
            "pull",
            "--apply",
            "--dry-run",
            "--no-legend",
            "nvim",
        ]);
        let Command::Pull(args) = cli.command else {
            panic!("pull");
        };
        assert!(!options("pull", &args).apply);
        assert_eq!(args.paths, ["nvim"]);
    }

    #[test]
    fn init_is_setup_under_its_older_name() {
        let cli = Cli::parse_from(["dotsync", "init", "--source", "/x"]);
        assert!(matches!(cli.command, Command::Setup(_)));
    }
}
