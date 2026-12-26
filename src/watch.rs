//! `dotsync watch`: copies each file of the machine side to the mirror the
//! moment it changes, until interrupted. It never asks a question, and a
//! removal is reported, never propagated.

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

/// One thing the watch saw or did, which each face says in its own words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Happened {
    /// A file copied to the mirror, both sides as the configuration writes them.
    Copied {
        src: String,
        dest: String,
    },
    CopyFailed {
        src: String,
        cause: String,
    },
    /// A watched file deleted on the machine; the mirror's copy is kept.
    Removed {
        path: String,
        display: String,
    },
    WatchError {
        cause: String,
    },
}

/// The watchers of every valid mapping, and what they report.
pub struct Listening {
    _watcher: notify::RecommendedWatcher,
    events: mpsc::Receiver<notify::Result<notify::Event>>,
    targets: Vec<Target>,
    state: SyncState,
    /// What went wrong while the watchers were set up.
    pub refused: Vec<Happened>,
}

impl Listening {
    pub fn start(config: &Config) -> Result<Listening> {
        let (sender, events) = mpsc::channel();
        let mut watcher = notify::recommended_watcher(sender)
            .map_err(|error| Error::Message(format!("Watch error: {error}")))?;
        let mut targets = Vec::new();
        let mut refused = Vec::new();
        for mapping in config.mappings().into_iter().filter(Mapping::valid) {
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
                refused.push(Happened::WatchError {
                    cause: error.to_string(),
                });
            }
            targets.push(Target {
                mapping,
                base,
                only_name,
            });
        }
        Ok(Listening {
            _watcher: watcher,
            events,
            targets,
            state: SyncState::load(&config.state_path()),
            refused,
        })
    }

    /// Waits up to `patience` for the next report and reacts to it. `None`
    /// means the watchers are gone.
    pub fn next(&mut self, patience: Duration) -> Option<Vec<Happened>> {
        match self.events.recv_timeout(patience) {
            Ok(Ok(event)) => {
                let mut happened = Vec::new();
                for path in &event.paths {
                    let path = path.to_string_lossy();
                    match event.kind {
                        EventKind::Remove(_) => happened.extend(removed(&self.targets, &path)),
                        EventKind::Create(_)
                        | EventKind::Modify(ModifyKind::Data(_))
                        | EventKind::Modify(ModifyKind::Any)
                        | EventKind::Modify(ModifyKind::Name(_)) => {
                            happened.extend(changed(&self.targets, &path, &mut self.state));
                        }
                        _ => {}
                    }
                }
                Some(happened)
            }
            Ok(Err(error)) => Some(vec![Happened::WatchError {
                cause: error.to_string(),
            }]),
            Err(mpsc::RecvTimeoutError::Timeout) => Some(Vec::new()),
            Err(mpsc::RecvTimeoutError::Disconnected) => None,
        }
    }
}

/// The plain stream's line for one report.
fn say(log: &mut Logger, happened: &Happened) {
    match happened {
        Happened::Copied { src, dest } => log.info(&format!("Copied file: {} → {}", src, dest), ""),
        Happened::CopyFailed { cause, .. } => log.error(&format!("Copy failed: {cause}")),
        Happened::Removed { path, .. } => log.info(&format!("File removed: {path}"), ""),
        Happened::WatchError { cause } => log.error(&format!("Watch error: {cause}")),
    }
}

pub fn watch(config: &Config, log: &mut Logger, icons: &Icons, options: &Options) -> Result<()> {
    let mappings = config.mappings();
    let sections = Sections::of(options);

    if sections.legend {
        run::show_mappings_legend(log, icons);
    }
    if sections.mappings {
        run::show_mappings(log, icons, &mappings);
    }
    run::show_invalid_paths(log, &mappings);

    let mut listening = Listening::start(config)?;
    for refusal in std::mem::take(&mut listening.refused) {
        say(log, &refusal);
    }

    if !options.quiet {
        log.action("Listening for changes...");
        log.action("Press Ctrl+C to exit.");
    }

    let interrupted = Arc::new(AtomicBool::new(false));
    let _ = signal_hook::flag::register(signal_hook::consts::SIGINT, Arc::clone(&interrupted));
    let _ = signal_hook::flag::register(signal_hook::consts::SIGTERM, Arc::clone(&interrupted));

    while !interrupted.load(Ordering::Relaxed) {
        let Some(happened) = listening.next(Duration::from_millis(200)) else {
            break;
        };
        for one in &happened {
            say(log, one);
        }
    }
    log.plain("");
    log.action("Shutting down listeners...");
    Ok(())
}

fn under(path: &str, base: &str) -> bool {
    path.starts_with(&format!("{base}/"))
}

fn changed(targets: &[Target], path: &str, state: &mut SyncState) -> Vec<Happened> {
    let mut happened = Vec::new();
    if !is_file(path) {
        return happened;
    }
    for target in targets.iter().filter(|target| under(path, &target.base)) {
        let one = match &target.only_name {
            Some(name) if paths::base_name(path) == *name => target.mapping.clone(),
            Some(_) => continue,
            None if target.mapping.skip(path) => continue,
            None => target.mapping.apply_to(path),
        };
        // An editor reports one save several times; the copies after the
        // first find the two files already equal.
        if is_file(one.dest()) && !files_differ(one.src(), one.dest()).unwrap_or(true) {
            continue;
        }
        match transfer::copy_file(one.src(), one.dest()) {
            Ok(()) => {
                happened.push(Happened::Copied {
                    src: one.original_src().to_string(),
                    dest: one.original_dest().to_string(),
                });
                plan::observe_synced(state, Direction::Push, &one);
                let _ = state.save();
            }
            Err(error) => {
                let (headline, _) = error.report();
                happened.push(Happened::CopyFailed {
                    src: one.original_src().to_string(),
                    cause: headline,
                });
            }
        }
    }
    happened
}

fn removed(targets: &[Target], path: &str) -> Option<Happened> {
    let target = targets.iter().find(|target| {
        under(path, &target.base)
            && target
                .only_name
                .as_ref()
                .is_none_or(|name| paths::base_name(path) == *name)
    })?;
    let display = match &target.only_name {
        Some(_) => target.mapping.original_src().to_string(),
        None => target.mapping.apply_to(path).original_src().to_string(),
    };
    Some(Happened::Removed {
        path: path.to_string(),
        display,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapping::Attributes;
    use crate::paths::Env;

    #[test]
    fn a_change_outside_only_or_inside_an_ignored_folder_is_never_copied() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let root = root.to_str().unwrap();
        let mapping = Mapping::new(
            Attributes {
                src: format!("{root}/local"),
                dest: format!("{root}/mirror"),
                only: vec!["git".to_string()],
                ignore: vec!["git/secret?".to_string()],
                ..Attributes::default()
            },
            &Env::fixed([("HOME", root.to_string())]),
        );
        let targets = [Target {
            mapping,
            base: format!("{root}/local"),
            only_name: None,
        }];
        let mut state = SyncState::load(&format!("{root}/state.json"));
        let mut copied = |rel: &str| {
            let path = format!("{root}/local/{rel}");
            std::fs::create_dir_all(paths::dir_name(&path)).unwrap();
            std::fs::write(&path, "x").unwrap();
            !changed(&targets, &path, &mut state).is_empty()
        };
        assert!(copied("git/config"));
        assert!(!copied("gh/hosts.yml"));
        assert!(!copied("git/secret1/key"));
    }
}
