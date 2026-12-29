//! The binary as a script meets it: its plain lines, its exit codes and what
//! it writes, each test in a machine and a mirror of its own.
//!
//! The contract is that a pipe never gets the cockpit, that a run narrowed to
//! a path touches nothing else, that `status --exit-code` answers with an exit
//! code a script can branch on, and that `--json` puts one document on stdout
//! and nothing else. Without these a headless verb can drift from the screen
//! it twins and nothing notices.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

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
        self.command(args).output().unwrap()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = self.command_as_typed(args);
        command.args(["-c", &self.at("dotsync.toml")]);
        command
    }

    /// The arguments alone, for a test that places `-c` itself.
    fn command_as_typed(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_dotsync"));
        command
            .args(args)
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("HOME", self.at("home"))
            .env("XDG_CONFIG_HOME", self.at("home/.config"))
            .env("ROOT", &self.root)
            .env("XDG_DATA_HOME", self.at("data"))
            .env("XDG_STATE_HOME", self.at("state"))
            .env("TERM", "xterm-256color");
        command
    }

    fn stdout(&self, args: &[&str]) -> String {
        String::from_utf8_lossy(&self.run(args).stdout).replace(&self.root, "<root>")
    }

    /// The world as a clone: a push may make the folders its mirror lacks.
    fn cloned(self) -> World {
        fs::create_dir_all(self.at(".git")).unwrap();
        self
    }

    fn pipe(&self, rel: &str) {
        let made = Command::new("mkfifo").arg(self.at(rel)).status();
        assert!(made.unwrap().success());
    }

    /// `stdout` of a run that could block: reading a pipe never ends.
    fn stdout_in_time(&self, args: &[&str]) -> String {
        let mut child = self
            .command(args)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() > deadline {
                child.kill().unwrap();
                panic!("the run hung on a pipe: {args:?}");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let out = child.wait_with_output().unwrap().stdout;
        String::from_utf8(out)
            .unwrap()
            .replace(&self.root, "<root>")
    }

    fn json(&self, args: &[&str]) -> serde_json::Value {
        let output = self.run(args);
        serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("{args:?} printed no JSON document: {error} {output:?}"))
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
    let out = world.stdout(&["push", "--diff-content"]);
    assert!(
        out.contains(
            "--- a/$ROOT/mirror/f\n+++ b/$ROOT/mirror/f\n@@ -1,2 +1,2 @@\n one\n-2\n+two\n"
        ),
        "{out}"
    );
}

#[test]
fn piped_status_prints_one_line_per_file_the_two_sides_disagree_on() {
    let world = World::two_way();
    world.write("local/mine", "x");
    world.write("mirror/theirs", "y");
    world.write("local/same", "s");
    world.write("mirror/same", "s");
    assert_eq!(
        world.stdout(&["status"]),
        "push machine <root>/local/mine <root>/mirror/mine only on this machine\n\
         pull mirror <root>/local/theirs <root>/mirror/theirs only in the mirror\n"
    );
}

fn git(world: &World, args: &[&str]) {
    let done = Command::new("git")
        .arg("-C")
        .arg(world.at("mirror"))
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(["-c", "commit.gpgsign=false", "-c", "gc.auto=0"])
        .args(["-c", "maintenance.auto=false"])
        .args(args)
        .output()
        .unwrap();
    assert!(done.status.success(), "{args:?} {done:?}");
}

#[test]
fn status_json_is_one_document_holding_drift_repositories_caveats_mappings_and_configuration() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nforce = true\nignore = [\"cache\"]\nhooks = { post_push = \"true\" }\n\n\
         [[sync.mappings]]\nlocal = \"$ROOT/home\"\nremote = \"$NOWHERE_SET/home\"\nonly = [\"zsh\"]\n",
    );
    world.write("mirror/committed", "c");
    world.write("local/committed", "c");
    git(&world, &["init", "-q", "-b", "main"]);
    git(&world, &["add", "."]);
    git(&world, &["commit", "-q", "-m", "one"]);
    world.write("mirror/uncommitted", "u");
    world.write("local/uncommitted", "u");
    world.write("local/mine", "x");

    assert_eq!(
        world.json(&["status", "--json"]),
        serde_json::json!({
            "drift": [{
                "lean": "push",
                "held_by": "machine",
                "machine": world.at("local/mine"),
                "mirror": world.at("mirror/mine"),
                "reason": "only on this machine",
            }],
            "repositories": [{
                "root": world.at("mirror"),
                "branch": "main",
                "upstream": null,
                "ahead": 0,
                "behind": 0,
                "dirty": 1,
            }],
            "caveats": ["the mirror holds 1 uncommitted file"],
            "mappings": [
                {
                    "machine": world.at("local"),
                    "mirror": world.at("mirror"),
                    "force": true,
                    "only": [],
                    "ignore": ["cache"],
                    "hooks": ["true"],
                },
                {
                    "machine": world.at("home"),
                    "mirror": "$NOWHERE_SET/home",
                    "force": false,
                    "only": ["zsh"],
                    "ignore": [],
                    "hooks": [],
                },
            ],
            "configuration": {
                "file": world.at("dotsync.toml"),
                "pointer": null,
                "includes": [],
                "backups": world.at("data/dotsync/backups"),
                "variables": [
                    { "name": "NOWHERE_SET", "value": null },
                    { "name": "ROOT", "value": world.root },
                ],
            },
        })
    );
}

#[test]
fn status_json_with_the_mirror_missing_exits_1_and_says_why_in_its_caveats_and_on_stderr() {
    let world =
        World::new("[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/dotfiles\"\n");
    world.write("local/f", "x");
    let reason = format!("{}: destination", world.at("dotfiles"));
    let reason = reason
        + " folder does not exist, and no git repository holds it — clone the mirror, or create the folder";

    let output = world.run(&["status", "--json"]);

    assert_eq!(output.status.code(), Some(1));
    let document: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(document["caveats"], serde_json::json!([reason]));
    assert_eq!(document["drift"], serde_json::json!([]));
    let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(
        failure,
        serde_json::json!({ "error": reason, "file": null, "next": null })
    );
}

#[test]
fn a_fetch_that_could_not_reach_the_remote_is_a_caveat() {
    let world = World::two_way();
    world.write("mirror/f", "x");
    world.write("local/f", "x");
    git(&world, &["init", "-q", "-b", "main"]);
    git(&world, &["add", "."]);
    git(&world, &["commit", "-q", "-m", "one"]);
    git(
        &world,
        &["remote", "add", "origin", &world.at("no-such-remote")],
    );
    let unreached =
        "the mirror's remote could not be reached — what it holds there is as of the last fetch";

    let fetched = world.json(&["status", "--json", "--fetch"]);
    assert_eq!(fetched["caveats"], serde_json::json!([unreached]));
    let unasked = world.json(&["status", "--json"]);
    assert_eq!(unasked["caveats"], serde_json::json!([]));
}

#[test]
fn status_exits_0_on_a_readable_drift_unless_exit_code_asks() {
    let world = World::two_way();
    world.write("local/f", "one");
    world.write("mirror/f", "two");
    for args in [&["status"][..], &["status", "--json"], &[]] {
        assert_eq!(world.run(args).status.code(), Some(0), "{args:?}");
    }
    for args in [
        &["status", "--exit-code"][..],
        &["status", "--json", "--exit-code"],
        &["--exit-code"],
    ] {
        assert_eq!(world.run(args).status.code(), Some(4), "{args:?}");
    }
}

#[test]
fn status_exit_code_answers_0_when_the_sides_agree_3_when_every_file_leans_one_way_4_when_one_needs_a_direction()
 {
    let world = World::two_way();
    let answer = || world.run(&["status", "--exit-code"]).status.code();
    world.write("local/f", "same");
    world.write("mirror/f", "same");
    assert_eq!(answer(), Some(0));
    world.write("local/mine", "x");
    assert_eq!(answer(), Some(3));
    world.write("mirror/f", "changed, with no record of which side moved");
    assert_eq!(answer(), Some(4));
}

#[test]
fn status_exit_code_answers_1_when_it_could_not_compare_whatever_the_face() {
    let world =
        World::new("[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/dotfiles\"\n");
    world.write("local/f", "x");
    for args in [
        &["status"][..],
        &["status", "--exit-code"],
        &["status", "--json", "--exit-code"],
    ] {
        assert_eq!(world.run(args).status.code(), Some(1), "{args:?}");
    }
}

#[test]
fn push_json_lists_the_rows_a_run_would_change_and_writes_nothing() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nhooks = { post_push = \"true {files}\" }\n",
    );
    world.write("local/new", "x");
    world.write("local/both", "one");
    world.write("mirror/both", "two");

    let preview = world.json(&["push", "--json"]);

    assert_eq!(
        preview,
        serde_json::json!({
            "direction": "push",
            "rows": [
                {
                    "kind": "added",
                    "machine": world.at("local/new"),
                    "mirror": world.at("mirror/new"),
                    "orphan": false,
                },
                {
                    "kind": "modified",
                    "machine": world.at("local/both"),
                    "mirror": world.at("mirror/both"),
                    "orphan": false,
                },
            ],
            "skipped": [],
            "hooks": [{
                "command": format!("true {} {}", world.at("mirror/new"), world.at("mirror/both")),
            }],
        })
    );
    assert!(!world.exists("mirror/new"));
    assert_eq!(world.read("mirror/both"), "two");
    assert!(!world.exists("state"), "a preview records nothing");

    let nothing = world.run(&["push", "no-such-file", "--json"]);
    assert_eq!(nothing.status.code(), Some(0));
    let nothing: serde_json::Value = serde_json::from_slice(&nothing.stdout).unwrap();
    assert_eq!(nothing["rows"], serde_json::json!([]));
}

#[test]
fn pull_json_apply_yes_reports_what_it_wrote_skipped_and_failed() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\n\n\
         [[sync.mappings]]\nlocal = \"$ROOT/forced\"\nremote = \"$ROOT/mirror-forced\"\nforce = true\n\n\
         [[sync.mappings]]\nlocal = \"$ROOT/home\"\nremote = \"$NOWHERE_SET/home\"\n",
    );
    world.write("mirror/fresh", "new");
    world.write("mirror/edited", "theirs");
    world.write("local/edited", "mine");
    world.write("mirror/thing", "a file");
    world.write("local/thing/kept", "a folder in its place");
    world.write("mirror-forced/kept", "same");
    world.write("forced/kept", "same");
    world.write("forced/stale", "gone from the mirror");
    let sides = |machine: &str, mirror: &str| serde_json::json!({ "machine": world.at(machine), "mirror": world.at(mirror) });

    let output = world.run(&["pull", "--json", "--apply", "--yes"]);
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();

    let backup = report["backup"].as_str().unwrap().to_string();
    assert_eq!(
        report,
        serde_json::json!({
            "direction": "pull",
            "written": [
                sides("local/fresh", "mirror/fresh"),
                sides("local/edited", "mirror/edited"),
            ],
            "removed": [sides("forced/stale", "mirror-forced/stale")],
            "failed": [{
                "machine": world.at("local/thing"),
                "mirror": world.at("mirror/thing"),
                "error": format!(
                    "Cannot overwrite directory '{}' with file '{}'",
                    world.at("local/thing"),
                    world.at("mirror/thing")
                ),
            }],
            "skipped": [{
                "machine": world.at("home"),
                "mirror": "$NOWHERE_SET/home",
                "reason": "$NOWHERE_SET not set",
                "fix": "export it, or define it under [vars]",
            }],
            "hooks": [],
            "backup": backup,
        })
    );
    assert_eq!(
        fs::read_to_string(format!("{backup}{}", world.at("local/edited"))).unwrap(),
        "mine"
    );
    assert_eq!(world.read("local/fresh"), "new");
    assert_eq!(world.read("local/edited"), "theirs");
    assert!(!world.exists("forced/stale"));
    assert_eq!(world.read("local/thing/kept"), "a folder in its place");
    assert_eq!(output.status.code(), Some(1), "a row failed");
}

#[test]
fn two_mappings_writing_one_mirror_file_each_appear_in_written_with_their_own_machine_path() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local/one\"\nremote = \"$ROOT/mirror\"\n\n\
         [[sync.mappings]]\nlocal = \"$ROOT/local/two\"\nremote = \"$ROOT/mirror\"\n",
    );
    world.write("local/one/f", "from one");
    world.write("local/two/f", "from two");
    let report = world.json(&["push", "--json", "--apply", "--yes"]);
    assert_eq!(
        report["written"],
        serde_json::json!([
            { "machine": world.at("local/one/f"), "mirror": world.at("mirror/f") },
            { "machine": world.at("local/two/f"), "mirror": world.at("mirror/f") },
        ])
    );
    assert_eq!(world.read("mirror/f"), "from two");
}

#[test]
fn an_apply_in_which_every_mapping_was_skipped_exits_1_and_one_beside_a_mapping_that_applied_exits_0()
 {
    let none =
        World::new("[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/dotfiles\"\n");
    none.write("local/f", "x");
    let output = none.run(&["push", "--json", "--apply", "--yes"]);
    assert_eq!(output.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["skipped"][0]["mirror"], none.at("dotfiles"));
    assert_eq!(report["written"], serde_json::json!([]));
    let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(
        failure,
        serde_json::json!({ "error": "every mapping was skipped", "file": null, "next": null })
    );
    let plain = none.run(&["push", "--apply", "--yes"]);
    assert_eq!(plain.status.code(), Some(1));
    assert_eq!(
        none.run(&["push", "--json"]).status.code(),
        Some(0),
        "a preview"
    );

    let some = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\n\n\
         [[sync.mappings]]\nlocal = \"$ROOT/home\"\nremote = \"$NOWHERE_SET/home\"\n",
    );
    some.write("local/f", "x");
    for face in [&["--json"][..], &[]] {
        let output = some.run(&[&["push", "--apply", "--yes"], face].concat());
        assert_eq!(output.status.code(), Some(0), "{face:?}");
    }
    let report = some.json(&["push", "--json", "--apply", "--yes"]);
    assert_eq!(report["skipped"][0]["mirror"], "$NOWHERE_SET/home");
}

#[test]
fn an_apply_that_could_not_write_a_row_exits_1_and_names_it_in_failed() {
    let world = World::two_way();
    world.write("local/thing", "a file");
    world.write("mirror/thing/kept", "a folder in its place");
    world.write("local/other", "x");

    let preview = world.run(&["push"]);
    assert_eq!(preview.status.code(), Some(0), "a preview fails nothing");

    let output = world.run(&["push", "--json", "--apply", "--yes"]);
    assert_eq!(output.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["failed"][0]["machine"], world.at("local/thing"));
    assert_eq!(report["failed"][0]["mirror"], world.at("mirror/thing"));
    assert_eq!(
        report["written"],
        serde_json::json!([{ "machine": world.at("local/other"), "mirror": world.at("mirror/other") }])
    );
    let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(
        failure,
        serde_json::json!({ "error": "1 file failed", "file": null, "next": null })
    );

    let plain = world.run(&["push", "--apply", "--yes"]);
    assert_eq!(plain.status.code(), Some(1));
    assert!(
        plain.stderr.is_empty(),
        "its lines already say it: {plain:?}"
    );
}

#[test]
fn a_hook_that_failed_exits_1_whichever_face_answers() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nhooks = { post_push = \"exit 3\" }\n",
    );
    world.write("local/a", "x");
    let plain = world.run(&["push", "--apply", "--yes"]);
    assert_eq!(plain.status.code(), Some(1));
    assert_eq!(world.read("mirror/a"), "x");

    world.write("local/b", "x");
    let output = world.run(&["push", "--json", "--apply", "--yes"]);
    assert_eq!(output.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["hooks"],
        serde_json::json!([{ "command": "exit 3", "succeeded": false, "stderr": "" }])
    );
    assert_eq!(report["failed"], serde_json::json!([]));
    let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(
        failure,
        serde_json::json!({ "error": "1 hook failed", "file": null, "next": null })
    );
}

#[test]
fn with_json_nothing_but_the_document_reaches_stdout() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nhooks = { post_sync = \"echo from the hook\" }\n\n\
         [[sync.mappings]]\nlocal = \"$ROOT/gone\"\nremote = \"$ROOT/gone-too\"\n",
    );
    world.write("local/f", "x");
    world.write("mirror/g", "y");
    for args in [
        &["status", "--json"][..],
        &["status", "--json", "--exit-code"],
        &["push", "--json"],
        &["pull", "--json"],
        &["push", "--json", "--force-hooks"],
        &["pull", "--json", "--apply", "--yes"],
        &["push", "--json", "--apply", "--yes", "--force-hooks"],
    ] {
        let output = world.run(args);
        let printed = String::from_utf8_lossy(&output.stdout);
        let mut documents = serde_json::Deserializer::from_str(&printed).into_iter();
        let first: Option<Result<serde_json::Value, _>> = documents.next();
        assert!(matches!(first, Some(Ok(_))), "{args:?} {printed}");
        assert!(documents.next().is_none(), "{args:?} {printed}");
        assert_eq!(printed.lines().count(), 1, "{args:?} {printed}");
    }
}

#[test]
fn with_json_a_configuration_that_cannot_load_is_one_object_on_stderr_naming_the_next_command() {
    let world = World::two_way();
    let nowhere = world.at("nowhere.toml");
    for verb in ["status", "push", "pull"] {
        let output = world
            .command_as_typed(&[verb, "--json", "-c", &nowhere])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{verb}");
        assert!(output.stdout.is_empty(), "{verb} {output:?}");
        let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(
            failure,
            serde_json::json!({
                "error": format!("Config file not found: {nowhere}"),
                "file": nowhere,
                "next": format!("dotsync setup -c {nowhere}"),
            }),
            "{verb}"
        );
    }

    let spaced = world.at("my config/dotsync.toml");
    let output = world
        .command_as_typed(&["status", "--json", "-c", &spaced])
        .output()
        .unwrap();
    let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    let next = failure["next"].as_str().unwrap();
    let ran = Command::new("sh")
        .args([
            "-c",
            &next.replacen("dotsync", env!("CARGO_BIN_EXE_dotsync"), 1),
        ])
        .env("HOME", world.at("home"))
        .status();
    assert!(ran.unwrap().success(), "{next}");
    assert!(world.exists("my config/dotsync.toml"), "{next}");

    world.write(
        "dotsync.toml",
        "[[sync.mappings]]\nlocal = \"a\"\nremot = \"b\"\n",
    );
    let output = world.run(&["status", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty(), "{output:?}");
    let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(
        failure,
        serde_json::json!({
            "error": "Config Error: Configuration error in sync.mappings #1: Each mapping must have 'local' and 'remote' keys.",
            "file": world.at("dotsync.toml"),
            "next": null,
        })
    );
}

#[test]
fn a_folder_that_cannot_be_read_stops_the_run_with_its_path() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::two_way();
    world.write("local/locked/f", "x");
    let locked = world.at("local/locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let output = world.run(&["push", "--json"]);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

    assert_eq!(output.status.code(), Some(1));
    let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(failure["file"], locked, "{failure}");
    assert_eq!(failure["next"], serde_json::Value::Null);
}

#[test]
fn json_never_opens_the_cockpit_and_never_prompts() {
    let world = World::two_way();
    world.write("local/f", "x");
    for args in [
        &["status", "--json"][..],
        &["push", "--json"],
        &["pull", "--json"],
    ] {
        assert!(world.json(args).is_object(), "{args:?}");
    }

    let unconfirmed = world.run(&["push", "--json", "--apply"]);
    assert_eq!(unconfirmed.status.code(), Some(2));
    assert!(unconfirmed.stdout.is_empty(), "{unconfirmed:?}");
    assert!(!world.exists("mirror/f"));
}

#[test]
fn drift_and_mappings_are_usage_errors() {
    let world = World::two_way();
    for args in [
        &["drift"][..],
        &["drift", "--json"],
        &["mappings"],
        &["mappings", "--json"],
    ] {
        let output = world.run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
    }
}

#[test]
fn the_help_lists_every_exit_code_a_verb_can_answer_with() {
    let world = World::two_way();
    let help = world.stdout(&["--help"]);
    let listed = help.split("Exit codes:").nth(1).expect(&help);
    let codes: Vec<&str> = listed
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert_eq!(codes, ["0", "1", "2", "3", "4"], "{help}");

    world.write("local/mine", "x");
    let mut answered = vec![
        world.run(&["push"]).status.code(),
        world
            .command_as_typed(&["status", "-c", "/nowhere"])
            .status()
            .unwrap()
            .code(),
        world.run(&["drift"]).status.code(),
        world.run(&["status", "--exit-code"]).status.code(),
    ];
    world.write("local/f", "one");
    world.write("mirror/f", "two");
    answered.push(world.run(&["status", "--exit-code"]).status.code());
    let listed: Vec<Option<i32>> = codes.iter().map(|code| code.parse().ok()).collect();
    assert_eq!(answered, listed);
}

#[test]
fn an_agent_applies_one_file_it_read_from_status_and_status_then_agrees() {
    let world = World::two_way();
    world.write("local/nvim/init.lua", "set number\n");

    let status = world.json(&["status", "--json"]);
    let drifting = status["drift"][0]["machine"].as_str().unwrap();
    assert_eq!(status["drift"][0]["lean"], "push");

    let applied = world.json(&["push", drifting, "--json", "--apply", "--yes"]);
    assert_eq!(applied["written"][0]["machine"], drifting);
    assert_eq!(
        applied["written"][0]["mirror"],
        status["drift"][0]["mirror"]
    );
    assert_eq!(applied["failed"], serde_json::json!([]));

    assert_eq!(world.read("mirror/nvim/init.lua"), "set number\n");
    let after = world.run(&["status", "--json", "--exit-code"]);
    assert_eq!(after.status.code(), Some(0));
    let after: serde_json::Value = serde_json::from_slice(&after.stdout).unwrap();
    assert_eq!(after["drift"], serde_json::json!([]));
}

#[test]
fn a_file_synced_by_a_run_then_edited_on_one_side_leans_away_from_that_side() {
    let world = World::two_way();
    world.write("local/f", "v1");
    world.run(&["push", "--apply", "--yes"]);
    world.write("mirror/f", "v2, from another machine");

    let out = world.stdout(&["status"]);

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
    assert_eq!(
        String::from_utf8_lossy(&second.stderr).lines().next(),
        Some(format!("Config Error: {} already exists.", world.at("dotsync.toml")).as_str())
    );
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
    for args in [&["status"][..], &[], &["watch"]] {
        let missing = run(args);
        assert!(
            String::from_utf8_lossy(&missing.stderr).starts_with("Config file not found: "),
            "{args:?} {missing:?}"
        );
        assert_eq!(missing.status.code(), Some(1), "{args:?}");
    }
    let written = run(&["setup"]);
    assert!(
        String::from_utf8_lossy(&written.stdout).starts_with("Wrote starter dotsync config to "),
        "{written:?}"
    );
}

#[test]
fn a_second_status_at_the_same_mirror_commit_answers_from_memory_without_walking_the_history() {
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
            .args(["status", "-c", &world.at("dotsync.toml")])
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

/// Every path under `rel` with its content, so two moments can be compared.
fn tree(world: &World, rel: &str) -> Vec<(String, String)> {
    fn visit(dir: &Path, found: &mut Vec<(String, String)>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let link = fs::read_link(&path).ok();
            let content = match &link {
                Some(target) => format!("-> {}", target.display()),
                None => fs::read_to_string(&path).unwrap_or_default(),
            };
            found.push((path.to_string_lossy().into_owned(), content));
            if link.is_none() && path.is_dir() {
                visit(&path, found);
            }
        }
    }
    let mut found = Vec::new();
    visit(Path::new(&world.at(rel)), &mut found);
    found.sort();
    found
}

#[test]
fn a_backup_restores_two_mappings_whose_paths_end_in_the_same_name() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local/config/git\"\nremote = \"$ROOT/mirror/config/git\"\n\n\
         [[sync.mappings]]\nlocal = \"$ROOT/local/data/git\"\nremote = \"$ROOT/mirror/data/git\"\n",
    );
    for side in ["config", "data"] {
        world.write(&format!("local/{side}/git/f"), &format!("my {side}"));
        world.write(&format!("mirror/{side}/git/f"), "theirs");
    }
    let before = tree(&world, "local");

    world.run(&["pull", "--apply", "--yes"]);
    assert_eq!(world.read("local/config/git/f"), "theirs");

    let backup = fs::read_dir(world.at("data/dotsync/backups"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let restored = Command::new("cp")
        .args(["-R", &format!("{}{}/.", backup.display(), world.root)])
        .arg(&world.root)
        .status()
        .unwrap();
    assert!(restored.success());
    assert_eq!(tree(&world, "local"), before);
}

#[test]
fn a_pull_that_overwrites_nothing_makes_no_backup() {
    let world = World::two_way();
    world.write("mirror/new", "x");
    let out = world.stdout(&["pull", "--apply", "--yes"]);
    assert_eq!(world.read("local/new"), "x");
    assert!(!out.contains("Backup created"), "{out}");
    assert!(!world.exists("data/dotsync/backups"));
}

#[test]
fn a_missing_destination_is_listed_by_a_preview_and_created_by_an_apply_either_way() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local/a/dir\"\nremote = \"$ROOT/mirror/a/dir\"\nforce = true\n\n\
         [[sync.mappings]]\nlocal = \"$ROOT/local/b/file\"\nremote = \"$ROOT/mirror/b/file\"\n",
    );
    let world = world.cloned();
    for (from, to, verb) in [("mirror", "local", "pull"), ("local", "mirror", "push")] {
        for side in ["local", "mirror"] {
            fs::remove_dir_all(world.at(side)).unwrap();
            fs::create_dir_all(world.at(side)).unwrap();
        }
        world.write(&format!("{from}/a/dir/f"), "x");
        world.write(&format!("{from}/b/file"), "y");

        let preview = world.stdout(&[verb]);
        assert_eq!(
            preview,
            format!(
                "Differences:\n+ $ROOT/{to}/a/dir\n+ $ROOT/{to}/a/dir/f\n+ $ROOT/{to}/b/file\n\n"
            )
        );
        assert!(tree(&world, to).is_empty(), "a preview writes nothing");

        world.run(&[verb, "--apply", "--yes"]);
        assert_eq!(world.read(&format!("{to}/a/dir/f")), "x");
        assert_eq!(world.read(&format!("{to}/b/file")), "y");
        assert_eq!(world.stdout(&[verb]), "Differences:\n  No differences\n\n");
    }
}

#[test]
fn status_lists_what_a_folder_only_one_side_has_holds() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local/a\"\nremote = \"$ROOT/mirror/a\"\n\n\
         [[sync.mappings]]\nlocal = \"$ROOT/local/b\"\nremote = \"$ROOT/mirror/b\"\n",
    )
    .cloned();
    world.write("local/a/f", "x");
    world.write("mirror/b/f", "x");
    assert_eq!(
        world.stdout(&["status"]),
        "push machine <root>/local/a/f <root>/mirror/a/f only on this machine\n\
         pull mirror <root>/local/b/f <root>/mirror/b/f only in the mirror\n"
    );
}

#[test]
fn a_mapping_naming_an_unset_variable_has_no_drift() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$NOWHERE_SET/mirror\"\n",
    );
    world.write("local/f", "x");
    let output = world.run(&["status"]);
    assert!(output.stdout.is_empty(), "{output:?}");
}

#[test]
fn the_mappings_and_invalid_paths_a_pipe_gets_hold_no_escape() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\n\n\
         [[sync.mappings]]\nlocal = \"$ROOT/gone\"\nremote = \"$ROOT/gone-too\"\n",
    );
    let out = world.stdout(&["push", "-v"]);
    assert!(out.contains("  $ROOT/local → $ROOT/mirror\n"), "{out}");
    assert!(out.contains("Invalid Paths (1):"), "{out}");
    assert!(!out.contains('\x1b'), "{out}");
}

#[test]
fn an_applied_run_copies_every_file_its_preview_lists() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nignore = [\"cache\"]\n",
    );
    world.write("local/cache/x", "x");
    world.write("local/cachet", "x");
    assert!(
        world
            .stdout(&["push", "--apply", "--yes"])
            .contains("+ $ROOT/mirror/cachet")
    );
    assert!(world.exists("mirror/cachet"));
    assert!(!world.exists("mirror/cache"));
}

#[test]
fn a_file_meeting_a_folder_is_listed_and_refused_and_the_rest_still_applies() {
    let world = World::two_way();
    world.write("local/thing", "x");
    world.write("local/zfile", "x");
    world.write("mirror/thing/kept", "k");
    let out = world.stdout(&["push", "--apply", "--yes"]);
    assert!(out.contains("~ $ROOT/mirror/thing\n"), "{out}");
    assert!(out.contains("Cannot overwrite directory"), "{out}");
    assert_eq!(world.read("mirror/thing/kept"), "k");
    assert!(world.exists("mirror/zfile"));
}

#[test]
fn a_one_file_mapping_copies_what_its_symlink_points_at_and_a_folder_recreates_its_links() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local/rc\"\nremote = \"$ROOT/mirror/rc\"\n\n\
         [[sync.mappings]]\nlocal = \"$ROOT/local/dir\"\nremote = \"$ROOT/mirror/dir\"\n",
    )
    .cloned();
    world.write("home/real", "content");
    fs::create_dir_all(world.at("local/dir")).unwrap();
    std::os::unix::fs::symlink(world.at("home/real"), world.at("local/rc")).unwrap();
    std::os::unix::fs::symlink(world.at("home/real"), world.at("local/dir/link")).unwrap();
    world.run(&["push", "--apply", "--yes"]);
    assert_eq!(world.read("mirror/rc"), "content");
    let linked = |rel: &str| {
        fs::symlink_metadata(world.at(rel))
            .unwrap()
            .file_type()
            .is_symlink()
    };
    assert!(!linked("mirror/rc"));
    assert!(linked("mirror/dir/link"));
}

#[test]
fn force_hooks_runs_the_hooks_of_a_mapping_with_no_change_over_every_file() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nhooks = { post_push = \"echo {files}\" }\n",
    );
    world.write("local/f", "same");
    world.write("mirror/f", "same");
    let quiet = world.stdout(&["push", "--apply", "--yes", "-q"]);
    assert_eq!(quiet, "Mappings pushed\n");
    let forced = world.stdout(&["push", "--apply", "--yes", "-q", "--force-hooks"]);
    assert!(
        forced.contains("Hook succeeded: echo <root>/mirror/f"),
        "{forced}"
    );
}

#[test]
fn a_whole_pull_removes_what_its_only_filter_stopped_matching_and_backs_it_up() {
    let world = World::new(
        "[vars]\nHOME_MIRROR = \"$ROOT/mirror\"\n[[sync.home]]\nonly = [\"a\", \"b\"]\n",
    );
    world.write("mirror/a", "1");
    world.write("mirror/b", "1");
    world.run(&["pull", "--apply", "--yes"]);
    assert!(world.exists("home/b"));

    world.write(
        "dotsync.toml",
        "[vars]\nHOME_MIRROR = \"$ROOT/mirror\"\n[[sync.home]]\nonly = [\"a\"]\n",
    );
    world.write("mirror/a", "22");
    let out = world.stdout(&["pull", "--apply", "--yes"]);

    assert!(
        out.contains("Orphans to remove:\n- <root>/home/b\n"),
        "{out}"
    );
    assert!(!world.exists("home/b"));
    assert_eq!(world.read("home/a"), "22");
    let saved = tree(&world, "data/dotsync/backups");
    assert!(
        saved
            .iter()
            .any(|(path, content)| path.ends_with("/home/b") && content == "1"),
        "{saved:?}"
    );
    let again = world.stdout(&["pull", "--apply", "--yes"]);
    assert!(!again.contains("Orphans"), "{again}");
}

#[test]
fn no_command_prints_into_a_pipe_what_status_prints() {
    let world = World::two_way();
    world.write("local/new", "x");
    let bare = world.stdout(&[]);
    assert_eq!(bare, world.stdout(&["status"]));
    assert!(bare.starts_with("push machine "), "{bare}");
}

#[test]
fn a_verb_or_a_flag_the_surface_dropped_is_a_usage_error() {
    let world = World::two_way();
    for args in [
        &["diff"][..],
        &["init"],
        &["push", "--dry-run"],
        &["push", "--legend"],
        &["push", "--show-mappings"],
        &["push", "--show-env"],
        &["push", "--show-options"],
        &["push", "--only-config"],
        &["push", "--only-mappings"],
        &["watch", "--show-mappings"],
        &["status", "--show-env"],
        &["status", "--quiet"],
        &["status", "--apply"],
        &["--apply"],
        &["push", "--fetch"],
        &["pull", "--fetch"],
        &["push", "--quiet", "--diff-content"],
        &["push", "--json", "--no-tui"],
        &["status", "--json", "--no-tui"],
        &["status", "--exit-code", "--no-tui"],
    ] {
        assert_eq!(world.run(args).status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn a_flag_ahead_of_a_verb_is_a_usage_error() {
    let world = World::two_way();
    let config = world.at("dotsync.toml");
    for args in [
        &["--fetch", "pull", "-c", &config][..],
        &["-c", &config, "status"],
    ] {
        let refused = world.command_as_typed(args).output().unwrap();
        assert_eq!(refused.status.code(), Some(2), "{args:?}");
    }
    for args in [&["status", "--fetch", "-c", &config][..], &["-c", &config]] {
        let read = world.command_as_typed(args).output().unwrap();
        assert_eq!(read.status.code(), Some(0), "{args:?}");
    }
}

#[test]
fn a_flag_that_would_do_nothing_is_refused() {
    let world = World::two_way();
    for flag in [
        "--create-dest",
        "--only-diff",
        "--trace",
        "--no-legend",
        "--no-config",
        "--no-mappings",
        "--no-diff-legend",
        "--no-diff",
    ] {
        let output = world.run(&["push", flag]);
        assert_eq!(output.status.code(), Some(2), "{flag}");
    }
    for verb in ["status", "watch"] {
        for flag in ["--apply", "--yes"] {
            let output = world.run(&[verb, flag, "--help"]);
            let help = String::from_utf8_lossy(&output.stdout);
            assert!(!help.contains(flag), "{verb} lists {flag}");
        }
    }
    let help = world.stdout(&["watch", "--help"]);
    for unread in ["[PATHS]", "--force-hooks", "--fetch", "--diff-content"] {
        assert!(!help.contains(unread), "watch lists {unread}");
    }
}

#[test]
fn under_force_a_file_takes_the_place_of_the_folder_its_removals_empty() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nforce = true\n",
    );
    world.write("local/thing", "now a file");
    world.write("mirror/thing/old", "x");
    world.run(&["push", "--apply", "--yes"]);
    assert_eq!(world.read("mirror/thing"), "now a file");
}

#[test]
fn a_folder_both_sides_have_outlives_the_last_file_force_removes_from_it() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nforce = true\n",
    );
    fs::create_dir_all(world.at("local/dir")).unwrap();
    world.write("mirror/dir/old", "x");
    world.run(&["push", "--apply", "--yes"]);
    assert!(world.exists("mirror/dir"));
    assert!(!world.exists("mirror/dir/old"));
    assert!(world.stdout(&["push"]).contains("No differences"));
}

#[test]
fn a_symlink_is_a_change_when_its_target_moved_and_none_once_applied_even_if_it_leads_nowhere() {
    let world = World::two_way();
    let link = |target: &str, rel: &str| std::os::unix::fs::symlink(target, world.at(rel)).unwrap();
    link("nowhere", "local/dangling");
    link("new", "local/moved");
    link("old", "mirror/moved");
    fs::create_dir_all(world.at("local/new")).unwrap();
    fs::create_dir_all(world.at("mirror/old")).unwrap();
    let out = world.stdout(&["push", "--apply", "--yes"]);
    assert!(out.contains("+ $ROOT/mirror/dangling\n"), "{out}");
    assert!(out.contains("~ $ROOT/mirror/moved\n"), "{out}");
    let target = fs::read_link(world.at("mirror/moved")).unwrap();
    assert_eq!(target.to_str(), Some("new"));
    assert!(world.stdout(&["push"]).contains("No differences"));
}

#[test]
fn an_ignore_entry_written_as_a_folder_or_from_the_root_keeps_its_files_out_of_every_run() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nignore = [\"secret/\", \"./tok\", \"cache\"]\n",
    );
    for file in ["secret/key", "tok", "cache/x", "cachet"] {
        world.write(&format!("local/{file}"), "x");
    }
    assert_eq!(
        world.stdout(&["push"]),
        "Differences:\n+ $ROOT/mirror/cachet\n\n"
    );
    let narrowed = world.stdout(&["push", "secret/key", "--apply", "--yes"]);
    assert!(narrowed.contains("No differences"), "{narrowed}");
    world.run(&["push", "--apply", "--yes"]);
    assert!(world.exists("mirror/cachet"));
    for kept in ["secret", "tok", "cache"] {
        assert!(!world.exists(&format!("mirror/{kept}")), "{kept}");
    }
}

#[test]
fn a_backup_keeps_each_link_as_a_link_and_the_guides_restore_writes_through_none() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nforce = true\n",
    );
    for file in ["old", "new", "dir/kept"] {
        world.write(&format!("outside/{file}"), file);
    }
    let link = |target: &str, rel: &str| {
        std::os::unix::fs::symlink(world.at(&format!("outside/{target}")), world.at(rel)).unwrap()
    };
    link("old", "local/retargeted");
    link("new", "mirror/retargeted");
    link("dir", "local/folder");
    link("new", "mirror/folder");
    link("dir", "local/removed_folder");
    link("nowhere", "local/removed_dangling");
    link("old", "local/became_file");
    world.write("mirror/became_file", "a file now");
    world.write("local/became_link", "a file before");
    link("new", "mirror/became_link");
    let before = tree(&world, "local");
    let outside = tree(&world, "outside");

    world.run(&["pull", "--apply", "--yes"]);
    assert_eq!(world.read("local/became_file"), "a file now");
    assert!(!world.exists("local/removed_folder"));

    restore(&world, &world.at("home"), None);
    assert_eq!(tree(&world, "local"), before);
    assert_eq!(tree(&world, "outside"), outside);
}

#[test]
fn a_pipe_or_a_socket_is_never_a_row_and_never_stops_a_run() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nforce = true\n",
    );
    world.write("local/zfile", "x");
    world.pipe("local/pipe");
    world.pipe("mirror/stale-pipe");
    let _socket = std::os::unix::net::UnixListener::bind(world.at("local/sock")).unwrap();

    let out = world.stdout_in_time(&["push", "--apply", "--yes"]);
    assert_eq!(
        out,
        "Differences:\n+ $ROOT/mirror/zfile\n\nMappings pushed\n"
    );
    assert_eq!(world.read("mirror/zfile"), "x");
}

#[test]
fn force_hooks_runs_each_mappings_hooks_once_when_its_only_changes_are_removals() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local/a\"\nremote = \"$ROOT/mirror/a\"\nforce = true\nhooks = { post_push = \"echo removals\" }\n\n\
         [[sync.mappings]]\nlocal = \"$ROOT/local/b\"\nremote = \"$ROOT/mirror/b\"\nhooks = { post_push = \"echo writes\" }\n",
    ).cloned();
    for file in ["local/a/f", "mirror/a/f", "mirror/a/extra", "local/b/f"] {
        world.write(file, "x");
    }
    let out = world.stdout(&["push", "--apply", "--yes", "--force-hooks"]);
    for command in ["echo removals", "echo writes"] {
        let ran = out.matches(&format!("Hook succeeded: {command}")).count();
        assert_eq!(ran, 1, "{command}: {out}");
    }
}

#[test]
fn the_later_of_two_mappings_writing_one_file_wins_however_the_folder_is_spelled() {
    let world = World::new(
        "[[pull.mappings]]\nsrc = \"$ROOT/base\"\ndest = \"$XDG_CONFIG_HOME/app\"\n\n\
         [[pull.mappings]]\nsrc = \"$ROOT/over\"\ndest = \"$HOME/.config/app\"\n",
    );
    world.write("base/x", "base");
    world.write("over/x", "over");
    let out = world.stdout(&["pull", "--apply", "--yes"]);
    assert_eq!(world.read("home/.config/app/x"), "over");
    assert!(!out.contains("Backup created"), "nothing was there: {out}");
    assert!(
        out.find("+ $XDG_CONFIG_HOME/app/x") > out.find("+ $HOME/.config/app/x"),
        "rows stay listed by path: {out}"
    );
}

#[test]
fn a_root_that_is_a_link_to_a_folder_is_compared_and_synced_by_what_it_holds() {
    for force in [false, true] {
        for linked in ["local", "mirror"] {
            let world = World::new(&format!(
                "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nforce = {force}\n"
            ));
            let real = format!("real-{linked}");
            fs::rename(world.at(linked), world.at(&real)).unwrap();
            std::os::unix::fs::symlink(world.at(&real), world.at(linked)).unwrap();
            world.write("local/dir/f", "new");
            world.write("mirror/stale", "x");
            // A link deeper in the tree stays a link.
            world.write("elsewhere/inside", "x");
            std::os::unix::fs::symlink(world.at("elsewhere"), world.at("local/deep")).unwrap();

            let case = format!("force = {force}, {linked} linked");
            let removal = if force { "- $ROOT/mirror/stale\n" } else { "" };
            assert_eq!(
                world.stdout(&["push"]),
                format!(
                    "Differences:\n+ $ROOT/mirror/deep\n+ $ROOT/mirror/dir\n+ $ROOT/mirror/dir/f\n{removal}\n"
                ),
                "{case}"
            );
            world.run(&["push", "--apply", "--yes"]);
            assert_eq!(world.read("mirror/dir/f"), "new", "{case}");
            assert_eq!(world.exists("mirror/stale"), !force, "{case}");
            assert!(fs::read_link(world.at("mirror/deep")).is_ok(), "{case}");
            assert!(fs::read_link(world.at(linked)).is_ok(), "{case}");
        }
    }
}

#[test]
fn a_linked_source_root_fills_a_destination_that_is_missing() {
    let world = World::two_way().cloned();
    fs::remove_dir(world.at("local")).unwrap();
    fs::remove_dir(world.at("mirror")).unwrap();
    world.write("real/f", "x");
    std::os::unix::fs::symlink(world.at("real"), world.at("local")).unwrap();
    world.run(&["push", "--apply", "--yes"]);
    assert_eq!(world.read("mirror/f"), "x");
    assert!(fs::read_link(world.at("mirror")).is_err());
}

#[test]
fn two_roots_that_are_both_links_are_compared_by_their_files() {
    let world = World::two_way();
    for side in ["local", "mirror"] {
        fs::remove_dir(world.at(side)).unwrap();
        fs::create_dir_all(world.at(&format!("real-{side}"))).unwrap();
        std::os::unix::fs::symlink(world.at(&format!("real-{side}")), world.at(side)).unwrap();
    }
    world.write("local/f", "x");
    assert_eq!(
        world.stdout(&["push"]),
        "Differences:\n+ $ROOT/mirror/f\n\n"
    );
}

#[test]
fn a_linked_root_that_leads_to_a_folder_holding_the_other_side_is_refused_as_nested() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/top/local\"\nremote = \"$ROOT/mirror\"\nforce = true\n",
    );
    world.write("top/local/f", "x");
    fs::remove_dir(world.at("mirror")).unwrap();
    std::os::unix::fs::symlink(world.at("top"), world.at("mirror")).unwrap();
    let out = world.stdout(&["push", "--apply", "--yes"]);
    assert!(out.contains("nested"), "{out}");
    assert_eq!(world.read("top/local/f"), "x");
}

/// The backup a world's one pull made, holding each path as it really is.
fn backup_of(world: &World) -> String {
    let root = world.at("data/dotsync/backups");
    let mut backups: Vec<_> = fs::read_dir(&root).unwrap().flatten().collect();
    assert_eq!(backups.len(), 1);
    backups.remove(0).path().to_str().unwrap().to_string()
}

fn link(target: &str, at: &str) {
    std::os::unix::fs::symlink(target, at).unwrap();
}

#[test]
fn a_file_behind_a_link_the_pull_replaces_is_saved_whichever_of_the_two_is_written_first() {
    let inner = "[[pull.mappings]]\nsrc = \"$ROOT/nvim\"\ndest = \"$ROOT/local/nvim\"\n\n";
    let outer = "[[pull.mappings]]\nsrc = \"$ROOT/conf\"\ndest = \"$ROOT/local\"\n\n";
    for inner_first in [true, false] {
        for absolute in [true, false] {
            let config = if inner_first {
                format!("{inner}{outer}")
            } else {
                format!("{outer}{inner}")
            };
            let world = World::new(&config);
            world.write("out/old/init", "PRECIOUS");
            world.write("out/new/init", "NEWDIR");
            world.write("nvim/init", "from the mirror");
            fs::create_dir_all(world.at("conf")).unwrap();
            let old = if absolute {
                world.at("out/old")
            } else {
                "../out/old".to_string()
            };
            link(&old, &world.at("local/nvim"));
            link(&world.at("out/new"), &world.at("conf/nvim"));
            let case = format!("inner first = {inner_first}, absolute = {absolute}");

            let out = world.stdout(&["pull", "--apply", "--yes"]);

            let backup = backup_of(&world);
            let saved = |rel: &str| format!("{backup}{}", world.at(rel));
            let mut overwritten = 0;
            for (file, held) in [("out/old/init", "PRECIOUS"), ("out/new/init", "NEWDIR")] {
                if world.read(file) != held {
                    overwritten += 1;
                    let copy = fs::read_to_string(saved(file));
                    assert_eq!(copy.ok().as_deref(), Some(held), "{case}: {file}: {out}");
                }
            }
            assert_eq!(overwritten, 1, "{case}: {out}");
            assert_eq!(
                fs::read_link(saved("local/nvim")).unwrap().to_str(),
                Some(old.as_str()),
                "{case}"
            );
        }
    }
}

#[test]
fn an_orphan_reached_through_a_link_the_pull_replaces_is_saved_before_it_is_removed() {
    for absolute in [true, false] {
        let world = World::new(
            "[vars]\nXDG_CONFIG_HOME_MIRROR = \"$ROOT/mirror\"\n\n[[sync.xdg_config]]\nonly = [\"x\"]\n",
        );
        world.write("mirror/x/f", "v1");
        world.run(&["pull", "--apply", "--yes"]);
        let local = world.at("home/.config/x");
        fs::remove_dir_all(&local).unwrap();
        world.write("out/old/f", "PRECIOUS");
        fs::create_dir_all(world.at("out/new")).unwrap();
        let old = if absolute {
            world.at("out/old")
        } else {
            "../../out/old".to_string()
        };
        link(&old, &local);
        fs::remove_dir_all(world.at("mirror/x")).unwrap();
        link(&world.at("out/new"), &world.at("mirror/x"));

        let out = world.stdout(&["pull", "--apply", "--yes"]);

        let backup = backup_of(&world);
        if !world.exists("out/old/f") {
            let copy = fs::read_to_string(format!("{backup}{}", world.at("out/old/f")));
            assert_eq!(copy.ok().as_deref(), Some("PRECIOUS"), "{out}");
        }
        assert_eq!(
            fs::read_link(format!("{backup}{local}")).unwrap().to_str(),
            Some(old.as_str()),
            "{out}"
        );
    }
}

#[test]
fn the_backup_of_a_file_two_mappings_write_holds_what_the_pull_found() {
    let world = World::new(
        "[[pull.mappings]]\nsrc = \"$ROOT/base\"\ndest = \"$ROOT/local\"\n\n\
         [[pull.mappings]]\nsrc = \"$ROOT/over\"\ndest = \"$ROOT/local\"\n",
    );
    world.write("local/x", "found");
    world.write("base/x", "base");
    world.write("over/x", "over");
    world.run(&["pull", "--apply", "--yes"]);
    assert_eq!(world.read("local/x"), "over");
    let copy = format!("{}{}", backup_of(&world), world.at("local/x"));
    assert_eq!(fs::read_to_string(copy).unwrap(), "found");
}

#[test]
fn a_file_whose_backup_fails_is_neither_overwritten_nor_removed_and_is_reported() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nforce = true\n",
    );
    world.write("local/changed", "mine");
    world.write("local/gone", "mine");
    world.write("mirror/changed", "theirs");
    world.write("mirror/new", "theirs");
    // A file where the backups folder goes, so nothing can be saved.
    world.write("data/dotsync/backups", "");

    let out = world.stdout(&["pull", "--apply", "--yes"]);

    assert_eq!(world.read("local/changed"), "mine", "{out}");
    assert_eq!(world.read("local/gone"), "mine", "{out}");
    assert_eq!(world.read("local/new"), "theirs", "{out}");
    for file in ["changed", "gone"] {
        let failed = format!("backup of '<root>/local/{file}' failed");
        assert!(out.contains(&failed), "{out}");
    }
    assert!(!out.contains("Backup created"), "{out}");
}

#[test]
fn a_link_that_leads_to_a_pipe_is_copied_as_a_link_and_the_pipe_is_never_opened() {
    let world = World::two_way();
    world.pipe("local/p");
    link(&world.at("local/p"), &world.at("local/lp"));
    world.write("local/z", "x");

    let out = world.stdout_in_time(&["push", "--apply", "--yes"]);

    assert!(out.ends_with("Mappings pushed\n"), "{out}");
    assert_eq!(world.read("mirror/z"), "x");
    assert!(fs::read_link(world.at("mirror/lp")).is_ok());
}

#[test]
fn the_content_diff_of_a_pipe_in_a_files_place_names_it_and_does_not_read_it() {
    let world = World::two_way();
    world.write("local/f", "x");
    world.pipe("mirror/f");

    let out = world.stdout_in_time(&["push", "--diff-content"]);

    assert!(out.contains("not a regular file"), "{out}");
}

#[test]
fn status_reads_two_links_that_lead_to_pipes_without_opening_them() {
    let world = World::two_way();
    world.pipe("home/p");
    world.pipe("home/q");
    link(&world.at("home/p"), &world.at("local/lp"));
    link(&world.at("home/q"), &world.at("mirror/lp"));
    // A repository, so the history is asked about what nothing else classifies.
    let init = Command::new("git")
        .args(["init", "-q", &world.at("mirror")])
        .status();
    assert!(init.unwrap().success());

    let unrecorded = world.stdout_in_time(&["status"]);
    assert!(unrecorded.contains("lp"), "{unrecorded}");

    let at = world.at("local/lp");
    let remote = world.at("mirror/lp");
    world.write(
        "state/dotsync/synced.json",
        &format!("{{\"{at}\":{{\"hash\":\"0\",\"remote\":\"{remote}\",\"at\":0}}}}"),
    );
    let recorded = world.stdout_in_time(&["status"]);
    assert!(recorded.contains("lp"), "{recorded}");
}

/// Runs the commands of the restore guide as written, on the world's one
/// backup, as the person whose home is `home`: all of it, or with `one` the
/// guide's single-file command.
fn restore(world: &World, home: &str, one: Option<&str>) {
    let guide = include_str!("../docs/guides/troubleshooting.md");
    let section = guide.split("## Restoring from a backup").nth(1).unwrap();
    let section = section.split("\n## ").next().unwrap();
    let blocks: Vec<&str> = section
        .split("```sh\n")
        .skip(1)
        .map(|rest| rest.split("```").next().unwrap())
        .collect();
    assert_eq!(blocks.len(), 3, "set up, all of it, one file");
    let mut script = format!("{}{}", blocks[0], blocks[if one.is_some() { 2 } else { 1 }]);
    if let Some(file) = one {
        script = script.replace(".zshenv", file);
    }
    let script = script.replace(
        "~/.local/share/dotsync/backups/YYYYMMDDHHMMSS",
        &backup_of(world),
    );
    let status = Command::new("sh")
        .args(["-c", &script])
        .env("HOME", home)
        .status()
        .unwrap();
    assert!(status.success(), "{script}");
}

/// Every file saved anywhere in the backups holds one of these contents.
fn saved_contents(world: &World) -> Vec<String> {
    tree(world, "data/dotsync/backups")
        .into_iter()
        .map(|(_, content)| content)
        .collect()
}

#[test]
fn a_file_behind_a_link_first_reached_after_an_earlier_row_moved_the_folder_is_saved_where_it_is() {
    let world = World::new(
        "[[pull.mappings]]\nsrc = \"$ROOT/top\"\ndest = \"$ROOT/local\"\nonly = [\"a\"]\n\n\
         [[pull.mappings]]\nsrc = \"$ROOT/second\"\ndest = \"$ROOT/local/a\"\n\n\
         [[pull.mappings]]\nsrc = \"$ROOT/third\"\ndest = \"$ROOT/local/Y/b\"\n",
    );
    world.write("out/one/f", "ONE");
    world.write("out/two/f", "TWO");
    world.write("third/f", "from the mirror");
    for folder in ["local/X", "local/Y", "top", "second"] {
        fs::create_dir_all(world.at(folder)).unwrap();
    }
    link(&world.at("out/one"), &world.at("local/X/b"));
    link(&world.at("out/one"), &world.at("local/Y/b"));
    link("X", &world.at("local/a"));
    link("Y", &world.at("top/a"));
    link(&world.at("out/two"), &world.at("second/b"));

    let out = world.stdout(&["pull", "--apply", "--yes"]);

    assert_eq!(world.read("out/one/f"), "ONE", "no row names it: {out}");
    assert_eq!(world.read("out/two/f"), "from the mirror", "{out}");
    let backup = backup_of(&world);
    let copy = fs::read_to_string(format!("{backup}{}", world.at("out/two/f")));
    assert_eq!(copy.ok().as_deref(), Some("TWO"), "{out}");
}

#[test]
fn a_link_spelled_in_another_case_is_never_written_through_from_the_backup() {
    let world = World::new(
        "[[pull.mappings]]\nsrc = \"$ROOT/conf\"\ndest = \"$ROOT/local\"\n\n\
         [[pull.mappings]]\nsrc = \"$ROOT/nv\"\ndest = \"$ROOT/local/nvim\"\n",
    );
    world.write("out/old/f", "OLD");
    world.write("out/new/f", "NEW");
    world.write("nv/f", "from the mirror");
    fs::create_dir_all(world.at("conf")).unwrap();
    link(&world.at("out/old"), &world.at("local/Nvim"));
    link(&world.at("out/new"), &world.at("conf/Nvim"));

    let out = world.stdout(&["pull", "--apply", "--yes"]);

    // A disk that ignores case overwrites out/new/f, one that does not leaves it.
    assert_eq!(world.read("out/old/f"), "OLD", "no row names it: {out}");
    if world.read("out/new/f") != "NEW" {
        assert!(saved_contents(&world).contains(&"NEW".to_string()), "{out}");
    }
}

#[test]
fn two_names_differing_in_case_never_replace_the_saved_original() {
    let world = World::new(
        "[[pull.mappings]]\nsrc = \"$ROOT/base\"\ndest = \"$ROOT/local\"\n\n\
         [[pull.mappings]]\nsrc = \"$ROOT/over\"\ndest = \"$ROOT/local\"\n",
    );
    world.write("local/Readme", "FOUND");
    world.write("base/Readme", "base");
    world.write("over/README", "over");

    let out = world.stdout(&["pull", "--apply", "--yes"]);

    assert!(
        saved_contents(&world).contains(&"FOUND".to_string()),
        "{out}"
    );
}

#[test]
fn a_second_pull_in_the_same_second_saves_into_a_folder_of_its_own() {
    let world = World::two_way();
    world.write("local/f", "first");
    world.write("mirror/f", "second");
    world.run(&["pull", "--apply", "--yes"]);
    world.write("mirror/f", "third");
    world.run(&["pull", "--apply", "--yes"]);

    let saved = saved_contents(&world);
    for content in ["first", "second"] {
        assert!(saved.contains(&content.to_string()), "{saved:?}");
    }
}

/// A home whose `.config` is a link to a folder, pulled into with `force`, so
/// that a file also takes a folder's place.
fn linked_config() -> World {
    let world = World::new(
        "[[pull.mappings]]\nsrc = \"$ROOT/conf\"\ndest = \"$ROOT/home/.config\"\nforce = true\n\n\
         [[pull.mappings]]\nsrc = \"$ROOT/zshenv\"\ndest = \"$ROOT/home/.zshenv\"\n",
    );
    world.write("home/dots/config/f", "mine");
    world.write("home/dots/config/thing/old", "in a folder");
    world.write("home/.zshenv", "my env");
    link("dots/config", &world.at("home/.config"));
    world.write("conf/f", "theirs");
    world.write("conf/thing", "now a file");
    world.write("zshenv", "their env");
    world
}

#[test]
fn the_guides_restore_gives_back_the_tree_through_a_linked_folder_and_a_file_in_a_folders_place() {
    let world = linked_config();
    let before = tree(&world, "home");
    let out = world.stdout(&["pull", "--apply", "--yes"]);
    assert_eq!(world.read("home/dots/config/thing"), "now a file", "{out}");

    restore(&world, &world.at("home"), None);

    assert_eq!(tree(&world, "home"), before);
    assert!(fs::read_link(world.at("home/.config")).is_ok());
}

#[test]
fn the_guides_single_file_restore_works_where_the_home_folders_path_runs_through_a_link() {
    let world = linked_config();
    link(&world.at("home"), &world.at("linked-home"));
    world.run(&["pull", "--apply", "--yes"]);
    assert_eq!(world.read("home/.zshenv"), "their env");

    restore(&world, &world.at("linked-home"), Some(".zshenv"));

    assert_eq!(world.read("home/.zshenv"), "my env");
    assert_eq!(world.read("home/dots/config/f"), "theirs");
}

/// The set-up block of the restore guide and what follows it, run from `/`
/// with every command that writes replaced by one that only says so.
fn restore_said(backup: &str, then: &str) -> String {
    let guide = include_str!("../docs/guides/troubleshooting.md");
    let section = guide.split("## Restoring from a backup").nth(1).unwrap();
    let block = section.split("```sh\n").nth(1).unwrap();
    let block = block.split("```").next().unwrap();
    let script = format!(
        "rm() {{ echo RAN rm; }}; cp() {{ echo RAN cp; }}; mkdir() {{ echo RAN mkdir; }}\n{block}{then}\n"
    )
    .replace("~/.local/share/dotsync/backups/YYYYMMDDHHMMSS", backup);
    let output = Command::new("sh")
        .args(["-c", &script])
        .current_dir("/")
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn the_guides_restore_of_a_backup_that_is_not_there_touches_nothing_wherever_it_is_run() {
    let world = World::two_way();
    world.write("home/.zshenv", "mine");
    let file = world.at("home/.zshenv");
    for backup in [world.at("no-such-backup"), String::new()] {
        let said = restore_said(&backup, &format!("restore \"{file}\""));
        assert!(!said.contains("RAN"), "{backup:?}: {said}");
    }
}

#[test]
fn the_guides_restore_leaves_a_folder_that_stands_where_an_entry_was() {
    let world = World::two_way();
    world.write("home/x/f", "since then");
    let entry = world.at("home/x");
    let saved = format!("backup{entry}");
    world.write(&saved, "saved");
    let said = restore_said(&world.at("backup"), &format!("restore \"{entry}\""));
    assert!(!said.contains("RAN cp"), "{said}");
}

#[test]
fn an_orphan_that_could_not_be_removed_is_listed_again_by_the_next_pull() {
    let world = World::new(
        "[vars]\nHOME_MIRROR = \"$ROOT/mirror\"\n[[sync.home]]\nonly = [\"a\", \"d/b\"]\n",
    );
    world.write("mirror/a", "1");
    world.write("mirror/d/b", "1");
    world.run(&["pull", "--apply", "--yes"]);
    world.write(
        "dotsync.toml",
        "[vars]\nHOME_MIRROR = \"$ROOT/mirror\"\n[[sync.home]]\nonly = [\"a\"]\n",
    );
    world.write("mirror/a", "22");
    let folder = world.at("home/d");
    let allow = |mode| {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
    };
    allow(0o555);
    world.run(&["pull", "--apply", "--yes"]);
    allow(0o755);
    assert!(world.exists("home/d/b"));

    world.write("mirror/a", "333");
    world.run(&["pull", "--apply", "--yes"]);
    assert!(!world.exists("home/d/b"));
}

#[test]
fn force_keeps_a_file_whose_name_a_pipe_holds_on_the_other_side() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nforce = true\n",
    );
    world.write("local/f", "x");
    world.pipe("local/p");
    world.write("mirror/p", "kept");
    world.stdout_in_time(&["push", "--apply", "--yes"]);
    assert_eq!(world.read("mirror/p"), "kept");
}

#[test]
fn a_push_never_founds_the_repository_the_mirror_is_and_says_what_to_do() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/dotfiles/config/nvim\"\n",
    );
    world.write("local/f", "x");
    let out = world.stdout(&["push", "--apply", "--yes"]);
    assert!(
        out.contains("no git repository holds it · fix: clone the mirror, or create the folder"),
        "{out}"
    );
    assert!(!world.exists("dotfiles"));
    let status = world.json(&["status", "--json"]);
    assert_eq!(
        status["caveats"],
        serde_json::json!([format!(
            "{}: destination folder does not exist, and no git repository holds it — clone the mirror, or create the folder",
            world.at("dotfiles/config/nvim")
        )])
    );

    fs::create_dir_all(world.at("dotfiles/.git")).unwrap();
    world.run(&["push", "--apply", "--yes"]);
    assert_eq!(world.read("dotfiles/config/nvim/f"), "x");
}

#[test]
fn a_pull_creates_every_folder_a_new_machine_lacks() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/new/config/nvim\"\nremote = \"$ROOT/mirror\"\n",
    );
    world.write("mirror/f", "x");
    world.run(&["pull", "--apply", "--yes"]);
    assert_eq!(world.read("new/config/nvim/f"), "x");
}

#[test]
fn force_and_the_preview_read_an_ignore_entry_the_same_way() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nforce = true\nignore = [\"cache\"]\n",
    );
    world.write("local/f", "x");
    world.write("mirror/cache/kept", "x");
    world.write("mirror/cachet", "x");
    world.run(&["push", "--apply", "--yes"]);
    assert!(world.exists("mirror/cache/kept"));
    assert!(!world.exists("mirror/cachet"));
}

#[test]
fn an_ignore_glob_keeps_what_it_matches_out_of_a_run_and_safe_from_force() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\nforce = true\nignore = [\"*.key\"]\n",
    );
    world.write("local/f", "x");
    world.write("local/ssh/id.key", "secret");
    world.write("mirror/old.key", "kept");
    world.run(&["push", "--apply", "--yes"]);
    assert!(world.exists("mirror/f") && world.exists("mirror/old.key"));
    assert!(!world.exists("mirror/ssh/id.key"));
}

#[test]
fn a_pull_never_removes_as_an_orphan_a_file_another_mapping_still_selects() {
    let two = "[vars]\nHOME_MIRROR = \"$ROOT/mirror\"\n[[sync.home]]\nonly = [\"git\", \"zsh\"]\n[[sync.home]]\nonly = [\"mac\"]\n[[sync.home]]\npath = \"env\"\n";
    let world = World::new(two);
    for file in ["git/config", "zsh/rc", "mac/m", "env/f"] {
        world.write(&format!("mirror/{file}"), "1");
    }
    world.run(&["pull", "--apply", "--yes"]);
    world.write("mirror/env/f", "22");
    let out = world.stdout(&["pull", "--apply", "--yes"]);
    assert!(!out.contains("Orphans"), "{out}");

    let moved = "[vars]\nHOME_MIRROR = \"$ROOT/mirror\"\n[[sync.home]]\nonly = [\"zsh\"]\n[[sync.home]]\npath = \"git\"\n[[sync.home]]\npath = \"env\"\n";
    world.write("dotsync.toml", moved);
    world.write("mirror/env/f", "333");
    world.run(&["pull", "--apply", "--yes"]);
    assert!(world.exists("home/git/config") && world.exists("home/zsh/rc"));
    assert!(!world.exists("home/mac/m"), "no mapping selects it now");
}

#[test]
fn a_file_ignore_kept_out_is_no_orphan_once_only_stops_selecting_its_folder() {
    let only = |entries: &str| {
        format!(
            "[vars]\nHOME_MIRROR = \"$ROOT/mirror\"\n[[sync.home]]\nonly = [{entries}]\nignore = [\"git/private\"]\n"
        )
    };
    let world = World::new(&only("\"git\", \"mac\""));
    world.write("mirror/git/config", "1");
    world.write("mirror/mac/m", "1");
    world.write("home/git/private", "mine");
    world.run(&["pull", "--apply", "--yes"]);
    world.write("dotsync.toml", &only("\"mac\""));
    world.write("mirror/mac/m", "22");
    world.run(&["pull", "--apply", "--yes"]);
    assert!(!world.exists("home/git/config"));
    assert_eq!(world.read("home/git/private"), "mine");
}

#[test]
fn a_filter_reads_the_path_inside_the_mapping_whatever_characters_its_own_folder_has() {
    let world = World::new(
        "[[sync.mappings]]\nlocal = \"$ROOT/l [work]*\"\nremote = \"$ROOT/mirror\"\nforce = true\nignore = [\"secret\", \"[id]\", \"plug?\"]\n",
    );
    for file in ["secret/k", "[id]/k", "plug1/k", "f"] {
        world.write(&format!("l [work]*/{file}"), "x");
    }
    world.write("mirror/secret/other", "kept");
    world.run(&["push", "--apply", "--yes"]);
    assert!(world.exists("mirror/f") && world.exists("mirror/secret/other"));
    for ignored in ["secret/k", "[id]", "plug1"] {
        assert!(!world.exists(&format!("mirror/{ignored}")), "{ignored}");
    }
}

#[test]
fn status_fails_and_says_why_when_the_mirror_is_not_there() {
    let world =
        World::new("[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/dotfiles\"\n");
    world.write("local/f", "x");
    let output = world.run(&["status"]);
    assert_eq!(output.status.code(), Some(1));
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains("clone the mirror"), "{said}");
}

#[test]
fn status_takes_only_the_flags_it_reads() {
    let world = World::two_way();
    for given in ["nvim", "--diff-content", "--verbose"] {
        assert_eq!(
            world.run(&["status", given]).status.code(),
            Some(2),
            "{given}"
        );
    }
}

#[test]
fn an_ignored_file_an_earlier_pull_recorded_is_never_removed_as_an_orphan() {
    let config = |entries: &str, ignore: &str| {
        format!(
            "[vars]\nHOME_MIRROR = \"$ROOT/mirror\"\n[[sync.home]]\nonly = [{entries}]\nignore = [{ignore}]\n"
        )
    };
    let world = World::new(&config("\"git\", \"mac\"", ""));
    for file in ["git/config", "git/private", "mac/m"] {
        world.write(&format!("mirror/{file}"), "1");
    }
    world.run(&["pull", "--apply", "--yes"]);
    world.write("dotsync.toml", &config("\"mac\"", "\"git/private\""));
    world.write("mirror/mac/m", "22");
    world.run(&["pull", "--apply", "--yes"]);
    assert!(!world.exists("home/git/config"));
    assert!(world.exists("home/git/private"));
}
