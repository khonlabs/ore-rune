//! The person's preferences, kept between launches by `rune::prefs`: `prefs.json` in Ore's config
//! folder. They are read once, as Ore starts and before its first frame, which shows them; the
//! file holds a few lines. Each change is written on a worker of its own, in the order made, so a
//! slow disk never holds up a frame, and quitting waits for the last of them, as for the mail.

use std::ops::ControlFlow;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use ore_core::AccountId;
use ore_feature_sidebar::Arrangement;
use rune::prefs::Prefs;

use super::wake::Wake;

/// The longest quitting waits for the preferences still to be written.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

/// Where each preference is kept in the file. Never changed: a file an earlier Ore wrote reads by
/// them.
const SIDEBAR_ORDER: &str = "sidebar.order";
const CLOSED_ACCOUNTS: &str = "sidebar.closed-accounts";

/// A preference the person changed.
pub(crate) enum Preference {
    /// How they arranged the sidebar.
    Sidebar(Vec<&'static str>, Vec<AccountId>),
}

impl Preference {
    pub(crate) fn sidebar(arrangement: &Arrangement) -> Self {
        Self::Sidebar(arrangement.order(), arrangement.closed().collect())
    }
}

/// What the preferences held as Ore started.
pub(crate) struct Kept {
    pub(crate) arrangement: Arrangement,
}

impl Kept {
    /// What `prefs` holds, each preference it lacks or can't read at its default.
    fn read(prefs: &Prefs) -> Self {
        let order: Vec<String> = prefs.get(SIDEBAR_ORDER).unwrap_or_default();
        let closed: Vec<u64> = prefs.get(CLOSED_ACCOUNTS).unwrap_or_default();
        Self { arrangement: Arrangement::restore(&order, closed.into_iter().map(AccountId)) }
    }
}

enum Job {
    Keep(Preference),
    /// Write nothing more; say so on the channel once everything before has been written.
    Close(Sender<()>),
}

/// Writes the preferences the person changes, on a worker.
pub(crate) struct Preferences {
    /// Where changes go; `None` once closed, or when no worker started.
    jobs: Option<Sender<Job>>,
    /// Why writing started failing, each time it starts.
    failures: Receiver<String>,
    /// Why no worker started, until it is told.
    unstarted: Option<String>,
}

impl Preferences {
    /// Reads `prefs`, then hands it to a worker that writes each change made from now on, waking
    /// the window through `wake` when one can't be.
    pub(crate) fn start(prefs: Prefs, wake: Wake) -> (Self, Kept) {
        let kept = Kept::read(&prefs);
        let (jobs, inbox) = mpsc::channel();
        let (failed, failures) = mpsc::channel();
        let mut writer = Writer { prefs, failing: false, failed, wake };
        let (jobs, unstarted) = match rune::task::serve("ore-prefs", inbox, move |job| writer.run(job)) {
            Ok(()) => (Some(jobs), None),
            Err(err) => (None, Some(format!("Ore couldn’t start keeping your preferences: {err}."))),
        };
        (Self { jobs, failures, unstarted }, kept)
    }

    /// Writes `preference`, after those changed before it.
    pub(crate) fn keep(&mut self, preference: Preference) {
        if let Some(jobs) = &self.jobs {
            // Sending fails only once the worker has gone, which `failure` has said.
            jobs.send(Job::Keep(preference)).ok();
        }
    }

    /// Why keeping the preferences started failing since the last look, if it did.
    pub(crate) fn failure(&mut self) -> Option<String> {
        self.unstarted.take().or_else(|| self.failures.try_iter().last())
    }

    /// Writes nothing more, waiting a moment for the changes not yet written.
    pub(crate) fn close(&mut self) {
        let Some(jobs) = self.jobs.take() else { return };
        let (done, written) = mpsc::channel();
        if jobs.send(Job::Close(done)).is_ok() {
            written.recv_timeout(CLOSE_WAIT).ok();
        }
    }
}

/// The worker's side: the preferences, written to as changes come.
struct Writer {
    prefs: Prefs,
    /// Whether the last write failed, so a run of failures is told once.
    failing: bool,
    failed: Sender<String>,
    wake: Wake,
}

impl Writer {
    fn run(&mut self, job: Job) -> ControlFlow<()> {
        match job {
            Job::Keep(preference) => {
                let written = match preference {
                    Preference::Sidebar(order, closed) => {
                        let closed: Vec<u64> = closed.into_iter().map(|account| account.0).collect();
                        self.prefs.set(SIDEBAR_ORDER, &order).and_then(|()| self.prefs.set(CLOSED_ACCOUNTS, &closed))
                    }
                };
                match written {
                    Ok(()) => self.failing = false,
                    Err(err) if !self.failing => {
                        self.failing = true;
                        // Sending fails only once the window has gone, and with it anyone to tell.
                        if self.failed.send(format!("Ore couldn’t keep your preferences: {err}.")).is_ok() {
                            self.wake.wake();
                        }
                    }
                    Err(_) => {}
                }
                ControlFlow::Continue(())
            }
            Job::Close(done) => {
                done.send(()).ok();
                ControlFlow::Break(())
            }
        }
    }
}

#[cfg(test)]
mod tests;
