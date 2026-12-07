//! The accounts' passwords, in the system's credential store. The window never waits on the
//! store, which can take as long as the person takes to unlock it: a worker of its own forgets
//! the password of each account removed, or never added after a sign-in kept it, in the order
//! they go, and quitting waits a moment for the last of them. Each account's syncing reads its
//! own password where it signs in; a sign-in keeps the password it was given
//! ([`super::signing_in`]).
//!
//! A password that may still be kept for an account Ore doesn't have is listed in the mail store
//! ([`MailStore::secrets_to_forget`](ore_core::MailStore::secrets_to_forget)) until the worker
//! says it is forgotten ([`Said::Forgotten`]). The list is saved with the mail, so what couldn't be
//! forgotten (a store locked, Ore quit first) is swept again the next time Ore opens.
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
    /// it with the revoker, if any; tell the person what couldn't be done.
    Forget(AccountId, String, Option<Revoker>),
    /// Forget whatever is left for the account, telling no one when it can't be.
    Sweep(AccountId),
    /// Do nothing more; say so on the channel once everything before is done.
    Close(Sender<()>),
}

/// What the worker says.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Said {
    /// The credential store keeps no secret for the account any more.
    Forgotten(AccountId),
    /// What went wrong, for the person to hear.
    Failed(String),
}

/// The window's side of the keychain's worker.
pub(crate) struct Keys {
    /// Where jobs go; `None` once closed, or when no worker started.
    jobs: Option<Sender<Job>>,
    /// What the worker said, for the window to take in.
    said: Receiver<Said>,
    /// Why no worker started, until it is told.
    unstarted: Option<String>,
}

impl Keys {
    /// Starts the worker on `keychain`, waking the window through `wake` when it says something.
    pub(crate) fn start(keychain: Arc<dyn Keychain>, wake: Wake) -> Self {
        let (jobs, inbox) = mpsc::channel();
        let (says, said) = mpsc::channel();
        let keeper = Keeper { keychain, says, wake };
        match rune::task::serve("ore-keychain", inbox, move |job| keeper.run(job)) {
            Ok(()) => Self { jobs: Some(jobs), said, unstarted: None },
            Err(err) => {
                let why = format!("Ore couldn’t start the thread that looks after your passwords: {err}.");
                Self { jobs: None, said, unstarted: Some(why) }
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

    /// Forgets whatever secret the credential store may keep for `account`, which Ore has no
    /// account for, after those forgotten before it: one listed to forget since an earlier run,
    /// or left by a sign-in that came to nothing. When it can't be, no one is told: it stays
    /// listed, for another time.
    pub(crate) fn sweep(&mut self, account: AccountId) {
        self.send(Job::Sweep(account));
    }

    fn send(&mut self, job: Job) {
        if let Some(jobs) = &self.jobs {
            // Sending fails only once the worker has gone, which `said` has told.
            jobs.send(job).ok();
        }
    }

    /// What the worker said since the last look, one thing at a time.
    pub(crate) fn said(&mut self) -> Option<Said> {
        self.unstarted.take().map(Said::Failed).or_else(|| self.said.try_recv().ok())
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
    says: Sender<Said>,
    wake: Wake,
}

impl Keeper {
    fn run(&self, job: Job) -> ControlFlow<()> {
        match job {
            Job::Forget(account, name, revoker) => {
                // Read before it goes: only needed to end the grant.
                let secret = revoker.as_ref().and_then(|_| self.keychain.read(account).ok().flatten());
                if let Err(err) = self.forget(account) {
                    let why =
                        format!("The password for “{name}” is still kept: {err}. Ore tries again when it next opens.");
                    self.say(Said::Failed(why));
                }
                if let Some(revoker) = revoker
                    && !secret.is_some_and(|secret| revoker(&secret).is_ok())
                {
                    self.say(Said::Failed(unrevoked(&name)));
                }
                ControlFlow::Continue(())
            }
            Job::Sweep(account) => {
                // Still listed when it fails, so swept again another time.
                self.forget(account).ok();
                ControlFlow::Continue(())
            }
            Job::Close(done) => {
                done.send(()).ok();
                ControlFlow::Break(())
            }
        }
    }

    /// Forgets `account`'s secret, saying so once it is gone.
    fn forget(&self, account: AccountId) -> Result<(), ore_keychain::Error> {
        self.keychain.delete(account)?;
        self.say(Said::Forgotten(account));
        Ok(())
    }

    /// Tells the window `said`, when it is still there to hear it.
    fn say(&self, said: Said) {
        if self.says.send(said).is_ok() {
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
