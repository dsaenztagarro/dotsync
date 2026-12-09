//! `dotsync watch`: copies each file of the machine side to the mirror the
//! moment it changes, until interrupted. It never asks a question, and a
//! removal is reported, never propagated.

use std::io::BufRead;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use notify::event::{EventKind, ModifyKind};
use notify::{RecursiveMode, Watcher};

use crate::config::{Config, Direction};
use crate::error::{Error, Result};
use crate::fsutil::{files_differ, is_dir, is_file};
use crate::mapping::Mapping;
use crate::paths;
use crate::plan;
use crate::render::{Icons, Logger};
use crate::run::{self, Options, Sections};
use crate::state::SyncState;
use crate::transfer;

struct Target {
    mapping: Mapping,
    base: String,
    /// The one file name a file mapping reacts to.
    only_name: Option<String>,
}

pub fn watch(
    config: &Config,
    log: &mut Logger,
    icons: &Icons,
    options: &Options,
    stdin: &mut dyn BufRead,
) -> Result<()> {
    let options = Options {
        non_interactive: true,
        ..options.clone()
    };
    let mappings = config.mappings();
    let sections = Sections::of(&options);

    let created = run::ensure_destinations(&mappings, &options, log, stdin);
    run::show_created(log, &created);
    if sections.legend {
        run::show_mappings_legend(log, icons);
    }
    if sections.mappings {
        run::show_mappings(log, icons, &mappings);
    }
    run::show_invalid_paths(log, &mappings);

    let (sender, events) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(sender)
        .map_err(|error| Error::Message(format!("Watch error: {error}")))?;
    let mut targets = Vec::new();
    for mapping in mappings.into_iter().filter(Mapping::valid) {
        let src = mapping.src().to_string();
        let (base, only_name, mode) = if is_dir(&src) {
            (src, None, RecursiveMode::Recursive)
        } else {
            (
                paths::dir_name(&src),
                Some(paths::base_name(&src)),
                RecursiveMode::NonRecursive,
            )
        };
        if let Err(error) = watcher.watch(Path::new(&base), mode) {
            log.error(&format!("Watch error: {error}"));
        }
        targets.push(Target {
            mapping,
            base,
            only_name,
        });
    }

    if !options.quiet {
        log.action("Listening for changes...");
        log.action("Press Ctrl+C to exit.");
    }

    let interrupted = Arc::new(AtomicBool::new(false));
    let _ = signal_hook::flag::register(signal_hook::consts::SIGINT, Arc::clone(&interrupted));
    let _ = signal_hook::flag::register(signal_hook::consts::SIGTERM, Arc::clone(&interrupted));
    let mut state = SyncState::load(&config.state_path());

    while !interrupted.load(Ordering::Relaxed) {
        match events.recv_timeout(Duration::from_millis(200)) {
            Ok(Ok(event)) => {
                for path in &event.paths {
                    let path = path.to_string_lossy();
                    match event.kind {
                        EventKind::Remove(_) => removed(log, &targets, &path),
                        EventKind::Create(_)
                        | EventKind::Modify(ModifyKind::Data(_))
                        | EventKind::Modify(ModifyKind::Any)
                        | EventKind::Modify(ModifyKind::Name(_)) => {
                            changed(log, &targets, &path, &mut state);
                        }
                        _ => {}
                    }
                }
            }
            Ok(Err(error)) => log.error(&format!("Watch error: {error}")),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    log.plain("");
    log.action("Shutting down listeners...");
    Ok(())
}

fn under(path: &str, base: &str) -> bool {
    path.starts_with(&format!("{base}/"))
}

fn changed(log: &mut Logger, targets: &[Target], path: &str, state: &mut SyncState) {
    if !is_file(path) {
        return;
    }
    for target in targets.iter().filter(|target| under(path, &target.base)) {
        let one = match &target.only_name {
            Some(name) if paths::base_name(path) == *name => target.mapping.clone(),
            Some(_) => continue,
            None if target.mapping.ignore(path) => continue,
            None => target.mapping.apply_to(path),
        };
        // An editor reports one save several times; the copies after the
        // first find the two files already equal.
        if is_file(one.dest()) && !files_differ(one.src(), one.dest()).unwrap_or(true) {
            continue;
        }
        match transfer::run(&one, None) {
            Ok(()) => {
                log.info(
                    &format!(
                        "Copied file: {} → {}",
                        paths::colorize_env_vars(one.original_src()),
                        paths::colorize_env_vars(one.original_dest())
                    ),
                    "",
                );
                plan::observe_synced(state, Direction::Push, &one);
                let _ = state.save();
            }
            Err(error) => {
                let (headline, _) = error.report();
                log.error(&format!("Copy failed: {headline}"));
            }
        }
    }
}

fn removed(log: &mut Logger, targets: &[Target], path: &str) {
    let watched = targets.iter().any(|target| {
        under(path, &target.base)
            && target
                .only_name
                .as_ref()
                .is_none_or(|name| paths::base_name(path) == *name)
    });
    if watched {
        log.info(&format!("File removed: {path}"), "");
    }
}
