//! The accounts' passwords, in the system's credential store. The window never waits on the
//! store, which can take as long as the person takes to unlock it: a worker of its own forgets
//! the password of each account removed, or never added after a sign-in kept it, in the order
//! they go, and quitting waits a moment for the last of them. Each account's syncing reads its
//! own password where it signs in; a sign-in keeps the password it was given
//! ([`super::signing_in`]).
//!
//! An account removed with its access ended has its secret read before it is forgotten, and then
//! handed to its provider to end the grant ([`Revoker`]): the secret goes from this computer even
//! when the provider can't be reached, and the person hears that the access stays.

use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use ore_core::AccountId;
use ore_keychain::Keychain;

use super::sync::Revoker;
use super::wake::Wake;

/// The longest quitting waits for the passwords still to be forgotten.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

enum Job {
    /// Forget the password of the account, named as the sidebar names it, and end Ore's access to
    /// it with the revoker, if any.
    Forget(AccountId, String, Option<Revoker>),
    /// Do nothing more; say so on the channel once everything before is done.
    Close(Sender<()>),
}

/// The window's side of the keychain's worker.
pub(crate) struct Keys {
    /// Where jobs go; `None` once closed, or when no worker started.
    jobs: Option<Sender<Job>>,
    /// What went wrong, for the person to hear.
    failures: Receiver<String>,
    /// Why no worker started, until it is told.
    unstarted: Option<String>,
}

impl Keys {
    /// Starts the worker on `keychain`, waking the window through `wake` when something it was
    /// asked fails.
    pub(crate) fn start(keychain: Arc<dyn Keychain>, wake: Wake) -> Self {
        let (jobs, inbox) = mpsc::channel();
        let (failed, failures) = mpsc::channel();
        let keeper = Keeper { keychain, failed, wake };
        match rune::task::serve("ore-keychain", inbox, move |job| keeper.run(job)) {
            Ok(()) => Self { jobs: Some(jobs), failures, unstarted: None },
            Err(err) => {
                let why = format!("Ore couldn’t start the thread that looks after your passwords: {err}.");
                Self { jobs: None, failures, unstarted: Some(why) }
            }
        }
    }

    /// Forgets the password of `account`, named `name` as the person knows it, after those
    /// forgotten before it: an account removed, or one never added.
    pub(crate) fn forget(&mut self, account: AccountId, name: &str) {
        self.send(Job::Forget(account, name.to_owned(), None));
    }

    /// Forgets the secret of `account`, named `name`, as [`Keys::forget`] does, and ends Ore's
    /// access to it at its provider with `revoker`: an account the person removed with its access.
    pub(crate) fn forget_and_revoke(&mut self, account: AccountId, name: &str, revoker: Revoker) {
        self.send(Job::Forget(account, name.to_owned(), Some(revoker)));
    }

    fn send(&mut self, job: Job) {
        if let Some(jobs) = &self.jobs {
            // Sending fails only once the worker has gone, which `failure` has said.
            jobs.send(job).ok();
        }
    }

    /// What went wrong since the last look, if anything did.
    pub(crate) fn failure(&mut self) -> Option<String> {
        self.unstarted.take().or_else(|| self.failures.try_recv().ok())
    }

    /// Does nothing more, waiting a moment for the passwords not yet forgotten.
    pub(crate) fn close(&mut self) {
        let Some(jobs) = self.jobs.take() else { return };
        let (done, finished) = mpsc::channel();
        if jobs.send(Job::Close(done)).is_ok() {
            finished.recv_timeout(CLOSE_WAIT).ok();
        }
    }
}

/// The worker's side: the keychain, and the window to tell.
struct Keeper {
    keychain: Arc<dyn Keychain>,
    failed: Sender<String>,
    wake: Wake,
}

impl Keeper {
    fn run(&self, job: Job) -> ControlFlow<()> {
        match job {
            Job::Forget(account, name, revoker) => {
                // Read before it goes: only needed to end the grant.
                let secret = revoker.as_ref().and_then(|_| self.keychain.read(account).ok().flatten());
                if let Err(err) = self.keychain.delete(account) {
                    self.tell(format!("The password for “{name}” is still kept: {err}."));
                }
                if let Some(revoker) = revoker
                    && !secret.is_some_and(|secret| revoker(&secret).is_ok())
                {
                    self.tell(unrevoked(&name));
                }
                ControlFlow::Continue(())
            }
            Job::Close(done) => {
                done.send(()).ok();
                ControlFlow::Break(())
            }
        }
    }

    /// Tells the window `why`, when it is still there to hear it.
    fn tell(&self, why: String) {
        if self.failed.send(why).is_ok() {
            self.wake.wake();
        }
    }
}

/// What the person hears when Ore couldn't end its access to the account `name`, which they removed
/// asking for that too.
pub(crate) fn unrevoked(name: &str) -> String {
    format!(
        "Ore couldn’t end its access to “{name}”. The account is removed from this computer; remove Ore from that \
         account’s security settings to end its access."
    )
}

#[cfg(test)]
mod tests;
