//! Signing in with what the person entered on the account sheet, before Ore keeps anything of it:
//! Add Account and Password Required. Each sign-in runs on a worker of its own, which keeps the
//! password in the system's credential store once the servers took it. The window then adds the
//! account, or has the account whose password was renewed sync again.
//!
//! A sign-in the person cancelled is left to finish, as a connection can't be taken back half
//! made; what it comes to changes nothing on the sheet. A password it kept for an account never
//! added is forgotten; one it kept for an account Ore has is the password the person gave, and the
//! account syncs with it.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use ore_core::adding::{NotSignedIn, Trial};
use ore_core::{AccountId, Protocol, Secret, ServerError, Servers};
use ore_feature_accounts::{self as accounts, Attempt};
use ore_keychain::Keychain;
use ore_sync::Credentials;

use super::wake::Wake;
use super::{App, random_bytes};

/// What signs in to an account's servers with a password.
pub(crate) trait SignIn: Send + Sync {
    /// Signs in to the servers `trial` tries with `password`, and leaves: the servers as they took
    /// it, or which of them didn't, and why.
    fn sign_in(&self, trial: &Trial, password: &Secret) -> Result<Servers, NotSignedIn>;
}

/// The servers themselves, over the network.
pub(crate) struct Network;

impl SignIn for Network {
    fn sign_in(&self, trial: &Trial, password: &Secret) -> Result<Servers, NotSignedIn> {
        ore_sync::sign_in(trial, &Credentials::given(password.clone()))
    }
}

/// No server at all: a run that must leave the person's servers alone (the demo, the scenes).
pub(crate) struct Nowhere;

impl SignIn for Nowhere {
    fn sign_in(&self, _: &Trial, _: &Secret) -> Result<Servers, NotSignedIn> {
        let why = "This run of Ore reaches no mail server: its accounts and passwords last as long as it does.";
        Err(NotSignedIn { protocol: Protocol::Imap, error: ServerError::Unavailable(why.to_owned()) })
    }
}

/// Whose password a sign-in tries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whose {
    /// An account to add, under this id once its servers take it.
    New(AccountId),
    /// The account Ore has, whose password is renewed.
    Known(AccountId),
}

impl Whose {
    fn account(self) -> AccountId {
        match self {
            Self::New(account) | Self::Known(account) => account,
        }
    }
}

/// A sign-in handed to a worker.
struct Job {
    ticket: u64,
    whose: Whose,
    trial: Trial,
    password: Secret,
}

/// What came of a sign-in: its servers took it and its password is kept, or what to tell the
/// person.
struct Signed {
    ticket: u64,
    whose: Whose,
    came: Result<Taken, String>,
}

/// A sign-in the servers took: what it tried, and the servers as they took it.
struct Taken {
    trial: Trial,
    servers: Servers,
}

/// The window's side of the sign-ins.
pub(crate) struct SignIns {
    sign_in: Arc<dyn SignIn>,
    keychain: Arc<dyn Keychain>,
    /// Where the workers hand what came of their sign-ins, and the window takes it from.
    done: Sender<Signed>,
    signed: Receiver<Signed>,
    wake: Wake,
    /// The ticket the next sign-in takes.
    next: u64,
    /// The sign-in the sheet waits for; none once the person cancelled it, or when none runs.
    awaited: Option<u64>,
    /// Sign-ins started whose end hasn't come in, those cancelled included.
    out: usize,
}

impl SignIns {
    pub(crate) fn new(sign_in: Arc<dyn SignIn>, keychain: Arc<dyn Keychain>, wake: Wake) -> Self {
        let (done, signed) = mpsc::channel();
        Self { sign_in, keychain, done, signed, wake, next: 0, awaited: None, out: 0 }
    }

    /// Signs in to `trial`'s servers with `password`, for `whose` account, on a worker of its own,
    /// the sheet waiting for it. When no worker can start, what came of it comes at once.
    fn start(&mut self, whose: Whose, trial: Trial, password: Secret) {
        let ticket = self.next;
        self.next += 1;
        self.awaited = Some(ticket);
        self.out += 1;
        let job = Job { ticket, whose, trial, password };
        let (sign_in, keychain, done, wake) =
            (self.sign_in.clone(), self.keychain.clone(), self.done.clone(), self.wake.clone());
        let started = rune::task::spawn("ore-sign-in", move || {
            let signed = run(&*sign_in, &*keychain, job);
            // Sending fails only once the window has gone, and with it anyone to tell.
            if done.send(signed).is_ok() {
                wake.wake();
            }
        });
        if let Err(err) = started {
            let came = Err(format!("Ore couldn’t start signing in: {err}."));
            // The receiving end is this one's own, so it is there to take it.
            self.done.send(Signed { ticket, whose, came }).ok();
        }
    }

    /// The person cancelled: what the sign-in under way comes to changes nothing on the sheet.
    fn stop_waiting(&mut self) {
        self.awaited = None;
    }

    /// What came of the sign-ins since the last look, each with whether the sheet waits for it.
    fn take(&mut self) -> Vec<(Signed, bool)> {
        let signed: Vec<Signed> = self.signed.try_iter().collect();
        self.out -= signed.len();
        signed
            .into_iter()
            .map(|signed| {
                let awaited = self.awaited == Some(signed.ticket);
                if awaited {
                    self.awaited = None;
                }
                (signed, awaited)
            })
            .collect()
    }

    /// Whether every sign-in started has ended, and what came of it has been taken in.
    pub(crate) fn is_idle(&self) -> bool {
        self.out == 0
    }
}

/// Signs in as `job` says, and keeps its password once the servers took it.
fn run(sign_in: &dyn SignIn, keychain: &dyn Keychain, job: Job) -> Signed {
    let Job { ticket, whose, trial, password } = job;
    let came = match sign_in.sign_in(&trial, &password) {
        Ok(servers) => match keychain.write(whose.account(), &password) {
            Ok(()) => Ok(Taken { trial, servers }),
            Err(err) => Err(format!("Ore signed in, but couldn’t keep the password: {err}.")),
        },
        Err(not) => Err(trial.why_not(&not)),
    };
    Signed { ticket, whose, came }
}

impl App {
    /// Signs in as `attempt` says, for the account sheet: an account to add takes an id no
    /// account has had.
    pub(crate) fn sign_in(&mut self, attempt: Attempt) {
        let Attempt { trial, password, renewing } = attempt;
        let whose = match renewing {
            Some(account) => Whose::Known(account),
            None => Whose::New(self.store.fresh_account_id(random_u64)),
        };
        self.sign_ins.start(whose, trial, password);
    }

    /// The person cancelled the sign-in the sheet waited for.
    pub(crate) fn stop_signing_in(&mut self) {
        self.sign_ins.stop_waiting();
    }

    /// Takes in what came of the sign-ins: an account added, or one that syncs again with the
    /// password the person gave; and tells the sheet what came of the one it waits for. True when
    /// what the window shows changed.
    pub(crate) fn take_signed_in(&mut self) -> bool {
        let taken = self.sign_ins.take();
        let changed = !taken.is_empty();
        for (Signed { whose, came, .. }, awaited) in taken {
            let told = match (whose, came) {
                (Whose::New(account), Ok(taken)) if awaited => self.add_signed_in(account, taken),
                // Never added: nothing is to sign in with the password kept for it.
                (Whose::New(account), Ok(taken)) => {
                    self.keys.forget(account, &taken.trial.email);
                    continue;
                }
                (Whose::Known(account), Ok(_)) => {
                    self.refresh_account(account);
                    Ok(())
                }
                (_, Err(why)) => Err(why),
            };
            if awaited {
                accounts::signed_in(self, told);
            }
        }
        changed
    }

    /// Adds the account `taken` signed in to, under `account`; or says why it couldn't be, its
    /// password then forgotten.
    fn add_signed_in(&mut self, account: AccountId, taken: Taken) -> Result<(), String> {
        let Taken { trial, servers } = taken;
        match self.store.add_account(trial.account(account, servers), Vec::new()) {
            Ok(()) => Ok(()),
            Err(err) => {
                self.keys.forget(account, &trial.email);
                Err(format!("Ore couldn’t add the account: {err}."))
            }
        }
    }
}

/// A random number, for an account's id.
fn random_u64() -> u64 {
    let bytes = random_bytes();
    u64::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7]])
}

#[cfg(test)]
mod tests;
