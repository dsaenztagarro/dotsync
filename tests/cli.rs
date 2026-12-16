//! The binary as a script meets it: its plain lines, its exit codes and what
//! it writes, each test in a machine and a mirror of its own.
//!
//! The contract is that a pipe never gets the cockpit, that a run narrowed to
//! a path touches nothing else, and that `drift` answers with an exit code a
//! script can branch on. Without these a headless verb can drift from the
//! screen it twins and nothing notices.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

struct World {
    _dir: tempfile::TempDir,
    root: String,
}

impl World {
    fn new(config: &str) -> World {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path())
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        for folder in ["local", "mirror", "home"] {
            fs::create_dir_all(format!("{root}/{folder}")).unwrap();
        }
        let world = World { _dir: dir, root };
        world.write("dotsync.toml", config);
        world
    }

    fn two_way() -> World {
        World::new("[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\n")
    }

    fn at(&self, rel: &str) -> String {
        format!("{}/{rel}", self.root)
    }

    fn write(&self, rel: &str, content: &str) {
        let path = self.at(rel);
        fs::create_dir_all(Path::new(&path).parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.at(rel)).unwrap()
    }

    fn exists(&self, rel: &str) -> bool {
        Path::new(&self.at(rel)).exists()
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_dotsync"))
            .args(args)
            .args(["-c", &self.at("dotsync.toml")])
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("HOME", self.at("home"))
            .env("ROOT", &self.root)
            .env("XDG_DATA_HOME", self.at("data"))
            .env("XDG_STATE_HOME", self.at("state"))
            .env("TERM", "xterm-256color")
            .output()
            .unwrap()
    }

    fn stdout(&self, args: &[&str]) -> String {
        String::from_utf8_lossy(&self.run(args).stdout).replace(&self.root, "<root>")
    }
}

#[test]
fn a_piped_preview_prints_plain_lines_with_no_escape_and_writes_nothing() {
    let world = World::two_way();
    world.write("local/new", "x");
    let out = world.stdout(&["push"]);
    assert_eq!(out, "Differences:\n+ $ROOT/mirror/new\n\n");
    assert!(!world.exists("mirror/new"));
}

#[test]
fn an_applied_run_narrowed_to_a_path_writes_only_what_is_under_it() {
    let world = World::two_way();
    world.write("local/nvim/init.lua", "set number\n");
    world.write("local/zsh/zshrc", "x");

    let out = world.stdout(&["push", "nvim/init.lua", "--apply", "--yes"]);

    assert!(out.contains("+ $ROOT/mirror/nvim/init.lua"), "{out}");
    assert!(!out.contains("zsh"), "{out}");
    assert!(out.ends_with("Mappings pushed\n"), "{out}");
    assert_eq!(world.read("mirror/nvim/init.lua"), "set number\n");
    assert!(!world.exists("mirror/zsh"));
}

#[test]
fn a_pull_narrowed_to_a_file_backs_up_the_one_file_it_overwrites() {
    let world = World::two_way();
    world.write("local/f", "mine");
    world.write("mirror/f", "theirs");
    world.write("local/other", "keep");
    world.write("mirror/other", "changed");

    let out = world.stdout(&["pull", &world.at("local/f"), "--apply", "--yes"]);

    assert_eq!(world.read("local/f"), "theirs");
    assert_eq!(world.read("local/other"), "keep");
    assert!(out.contains("Backup created:"), "{out}");
    let backups = fs::read_dir(world.at("data/dotsync/backups"))
        .unwrap()
        .count();
    assert_eq!(backups, 1);
}

#[test]
fn diff_content_prints_a_unified_diff_of_each_modified_file() {
    let world = World::two_way();
    world.write("local/f", "one\ntwo\n");
    world.write("mirror/f", "one\n2\n");
    let out = world.stdout(&["diff", "--diff-content"]);
    assert!(
        out.contains(
            "--- a/$ROOT/mirror/f\n+++ b/$ROOT/mirror/f\n@@ -1,2 +1,2 @@\n one\n-2\n+two\n"
        ),
        "{out}"
    );
}

#[test]
fn drift_exits_zero_when_the_two_sides_agree() {
    let world = World::two_way();
    world.write("local/f", "same");
    world.write("mirror/f", "same");
    let output = world.run(&["drift"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty());
}

#[test]
fn drift_prints_one_field_ordered_line_a_file_and_exits_three_when_every_one_leans() {
    let world = World::two_way();
    world.write("local/mine", "x");
    world.write("mirror/theirs", "y");
    let output = world.run(&["drift"]);
    let out = String::from_utf8_lossy(&output.stdout).replace(&world.root, "<root>");
    assert_eq!(
        out,
        "push machine <root>/local/mine <root>/mirror/mine only on this machine\n\
         pull mirror <root>/local/theirs <root>/mirror/theirs only in the mirror\n"
    );
    assert_eq!(output.status.code(), Some(3));
}

#[test]
fn drift_exits_four_when_a_difference_needs_a_person_to_pick_a_direction() {
    let world = World::two_way();
    world.write("local/f", "one");
    world.write("mirror/f", "two");
    assert_eq!(world.run(&["drift"]).status.code(), Some(4));
}

#[test]
fn drift_as_json_carries_the_same_fields_as_its_line() {
    let world = World::two_way();
    world.write("local/mine", "x");
    let value: serde_json::Value =
        serde_json::from_slice(&world.run(&["drift", "--json"]).stdout).unwrap();
    let row = &value["rows"][0];
    assert_eq!(row["lean"], "push");
    assert_eq!(row["held_by"], "machine");
    assert_eq!(row["machine"], world.at("local/mine"));
    assert_eq!(row["mirror"], world.at("mirror/mine"));
    assert_eq!(row["reason"], "only on this machine");
    assert!(value["repos"].as_array().unwrap().is_empty());
}

#[test]
fn a_file_synced_by_a_run_then_edited_on_one_side_leans_away_from_that_side() {
    let world = World::two_way();
    world.write("local/f", "v1");
    world.run(&["push", "--apply", "--yes"]);
    world.write("mirror/f", "v2, from another machine");

    let out = world.stdout(&["drift"]);

    assert!(out.starts_with("pull both "), "{out}");
    assert!(
        out.ends_with("changed in the mirror since the last sync\n"),
        "{out}"
    );
}

#[test]
fn a_configuration_error_goes_to_stderr_names_its_cause_and_exits_one() {
    let world = World::new("[[sync.mappings]]\nlocal = \"a\"\nremot = \"b\"\n");
    let output = world.run(&["status"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Each mapping must have 'local' and 'remote' keys"),
        "{stderr}"
    );
}

#[test]
fn a_mapping_naming_an_unset_variable_is_skipped_with_the_variable_named() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$NOWHERE_SET/mirror\"\n",
    );
    world.write("local/f", "x");
    let out = world.stdout(&["push", "--apply", "--yes"]);
    assert!(out.contains("Invalid Paths (1):"), "{out}");
    assert!(
        out.contains("$NOWHERE_SET not set · fix: export it, or define it under [vars]"),
        "{out}"
    );
    assert!(!Path::new("/mirror/f").exists());
}

#[test]
fn setup_writes_a_starter_once_and_refuses_to_replace_it() {
    let world = World::two_way();
    fs::remove_file(world.at("dotsync.toml")).unwrap();
    let first = world.run(&["setup"]);
    assert_eq!(first.status.code(), Some(0));
    assert!(world.exists("dotsync.toml"));
    let second = world.run(&["setup"]);
    assert_eq!(second.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&second.stderr).contains("already exists"));
}

#[test]
fn palette_prints_every_decision_and_no_colour_into_a_pipe() {
    let output = Command::new(env!("CARGO_BIN_EXE_dotsync"))
        .arg("palette")
        .env("COLORTERM", "truecolor")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(out.contains("change-added plain -\n"), "{out}");
    assert!(out.contains("accent plain -\n"), "{out}");
    assert!(!out.contains('\x1b'), "{out}");
}

#[test]
fn a_pipe_gets_the_plain_lines_for_a_missing_configuration_and_for_setup() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().to_str().unwrap();
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_dotsync"))
            .args(args)
            .env_clear()
            .env("HOME", home)
            .env("TERM", "xterm-256color")
            .output()
            .unwrap()
    };
    let missing = run(&["status"]);
    assert!(
        String::from_utf8_lossy(&missing.stderr).starts_with("Config file not found: "),
        "{missing:?}"
    );
    let written = run(&["setup"]);
    assert!(
        String::from_utf8_lossy(&written.stdout).starts_with("Wrote starter dotsync config to "),
        "{written:?}"
    );
}

#[test]
fn mappings_prints_one_line_a_mapping_with_its_flags_scope_path_and_destination() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nforce = true\nignore = [\"cache\"]\n\n[[sync.mappings]]\nlocal = \"$ROOT/home\"\nremote = \"$ROOT/mirror/home\"\n",
    );
    world.write("mirror/home/kept", "");
    let output = world.run(&["mappings"]);
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8_lossy(&output.stdout);
    let rows: Vec<Vec<&str>> = text
        .lines()
        .map(|line| line.split_whitespace().collect())
        .collect();
    assert_eq!(rows.len(), 2, "{text}");
    assert_eq!(rows[0][0], "!x", "{text}");
    assert_eq!(rows[1][0], "-", "{text}");
    assert!(rows.iter().all(|row| row.len() == 4), "{text}");
    assert!(!text.contains('\u{1b}'), "a pipe gets no escape");

    let json = world.run(&["mappings", "--json"]);
    let parsed: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(parsed["mappings"].as_array().unwrap().len(), 2);
    assert_eq!(parsed["mappings"][0]["flags"], "!x");
}

#[test]
fn a_second_drift_read_at_the_same_mirror_commit_answers_from_memory_without_walking_the_history() {
    let world = World::two_way();
    let git = |args: &[&str]| {
        let done = Command::new("git")
            .arg("-C")
            .arg(world.at("mirror"))
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(done.status.success(), "{args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    world.write("mirror/f", "v1\n");
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "v1"]);
    world.write("mirror/f", "v2\n");
    git(&["commit", "-q", "-am", "v2"]);
    world.write("local/f", "v1\n");

    let walks = |extra: &[(&str, &str)]| {
        let trace = world.at("trace");
        let _ = fs::remove_file(&trace);
        let mut command = Command::new(env!("CARGO_BIN_EXE_dotsync"));
        command
            .args(["drift", "-c", &world.at("dotsync.toml")])
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("HOME", world.at("home"))
            .env("ROOT", &world.root)
            .env("XDG_STATE_HOME", world.at("state"))
            .env("GIT_TRACE", &trace);
        for (name, value) in extra {
            command.env(name, value);
        }
        let out = command.output().unwrap();
        let printed = String::from_utf8_lossy(&out.stdout).replace(&world.root, "<root>");
        assert!(printed.contains("pull"), "{printed}");
        let trace = fs::read_to_string(&trace).unwrap_or_default();
        trace.lines().filter(|line| line.contains(" log ")).count()
    };

    assert_eq!(walks(&[("DOTSYNC_NO_CACHE", "1")]), 1);
    assert!(
        !world.exists("state/dotsync/history.json"),
        "no cache, nothing kept"
    );
    assert_eq!(walks(&[]), 1, "the first read walks the history");
    assert_eq!(walks(&[]), 0, "the second answers from memory");
    assert_eq!(
        walks(&[("DOTSYNC_NO_CACHE", "1")]),
        1,
        "no cache, nothing read back"
    );
    world.write("mirror/f", "v3\n");
    git(&["commit", "-q", "-am", "v3"]);
    assert_eq!(walks(&[]), 1, "a new commit is walked again");
}
