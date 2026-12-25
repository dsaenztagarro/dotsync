//! The cockpit's reads, on a thread of their own, so the screen answers keys
//! while git and the two sides are asked. What a read finds comes back as a
//! value the loop hands to the app; the app never holds the thread
//! ([ADR 0011](../../docs/architecture/decisions/0011-the-cockpit-reads-off-the-terminal-loop.md)).

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use crate::drift::Drift;
use crate::error::Result;
use crate::textdiff::FileDiff;

use super::app::DiffAsk;
use super::{Session, Snapshot};

pub enum Job {
    /// Read both sides again; `fetch` asks the mirror's remote first.
    Read {
        generation: u64,
        fetch: bool,
    },
    Diff(DiffAsk),
}

pub enum Done {
    Read {
        generation: u64,
        result: Result<Box<Snapshot>>,
    },
    Diff {
        ask: DiffAsk,
        diff: FileDiff,
    },
    /// The drift of read `generation`, its rows that waited on the mirror's
    /// history now classified.
    Settled {
        generation: u64,
        drift: Box<Drift>,
    },
}

pub struct Reader {
    jobs: Sender<Job>,
    done: Receiver<Done>,
}

impl Reader {
    /// Starts the thread. It is never joined: a person who quits during a
    /// slow fetch leaves at once, and the process ending stops it.
    pub fn start(session: Arc<Session>) -> Reader {
        let (jobs, asked) = mpsc::channel::<Job>();
        let (answer, done) = mpsc::channel();
        thread::spawn(move || {
            // A read's rows that wait on the mirror's history, settled once
            // nothing else is asked; a newer read replaces them.
            let mut unsettled: Option<(u64, Drift)> = None;
            loop {
                let mut waiting: Vec<Job> = asked.try_iter().collect();
                if waiting.is_empty() {
                    if let Some((generation, mut drift)) = unsettled.take() {
                        session.settle(&mut drift);
                        let settled = Done::Settled {
                            generation,
                            drift: Box::new(drift),
                        };
                        if answer.send(settled).is_err() {
                            return;
                        }
                        continue;
                    }
                    match asked.recv() {
                        Ok(first) => waiting.push(first),
                        Err(_) => return,
                    }
                    waiting.extend(asked.try_iter());
                }
                let done = work(&session, waiting);
                if let Done::Read { generation, result } = &done {
                    unsettled = result
                        .as_ref()
                        .ok()
                        .and_then(|snapshot| snapshot.drift.as_ref())
                        .filter(|drift| !drift.unsettled.is_empty())
                        .map(|drift| (*generation, drift.clone()));
                }
                if answer.send(done).is_err() {
                    return;
                }
            }
        });
        Reader { jobs, done }
    }

    /// `false` once the thread has stopped.
    pub fn ask(&self, job: Job) -> bool {
        self.jobs.send(job).is_ok()
    }

    /// What has come back, waiting up to `patience` for the first of it.
    /// `None` once the thread has stopped.
    pub fn take(&self, patience: Duration) -> Option<Vec<Done>> {
        let first = match self.done.recv_timeout(patience) {
            Ok(done) => done,
            Err(RecvTimeoutError::Timeout) => return Some(Vec::new()),
            Err(RecvTimeoutError::Disconnected) => return None,
        };
        Some(std::iter::once(first).chain(self.done.try_iter()).collect())
    }
}

#[cfg(test)]
impl Reader {
    /// A reader whose thread has already stopped.
    pub fn stopped() -> Reader {
        let (jobs, _) = mpsc::channel();
        let (_, done) = mpsc::channel();
        Reader { jobs, done }
    }
}

/// Answers the newest of what is waiting. A read outdates every difference
/// asked before it, since a new snapshot asks for its own; of several reads
/// the newest answers, and fetches if any of them asked to.
fn work(session: &Session, waiting: Vec<Job>) -> Done {
    let mut read: Option<(u64, bool)> = None;
    let mut diff = None;
    for job in waiting {
        match job {
            Job::Read { generation, fetch } => {
                let fetch = fetch || read.is_some_and(|(_, earlier)| earlier);
                read = Some((generation, fetch));
            }
            Job::Diff(ask) => diff = Some(ask),
        }
    }
    match (read, diff) {
        (Some((generation, fetch)), _) => Done::Read {
            generation,
            result: session.snapshot(fetch).map(Box::new),
        },
        (None, Some(ask)) => Done::Diff {
            diff: ask.read(),
            ask,
        },
        (None, None) => unreachable!("a batch holds at least the job that woke the thread"),
    }
}
