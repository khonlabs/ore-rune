//! Signing in from the account sheet, before Ore keeps anything of it: Add Account, Password
//! Required and Sign In Required. Each sign-in runs on a worker of its own. One with a password
//! signs in to the account's servers; one on a service's page has the person's browser open the
//! page, and waits for them to come back from it ([`web`]). Once that was taken, the worker keeps
//! what signs the account in, in the system's credential store: the password, or the refresh token
//! the service gave. The window then adds the account, or has the account it renewed sync again.
//!
//! A sign-in the person cancelled changes nothing on the sheet. One with a password is left to
//! finish, as a connection can't be taken back half made; one on a service's page stops waiting
//! for the person. What either kept for an account never added is forgotten; what it kept for an
//! account Ore has is what the person gave, and the account syncs with it.
//!
//! An account to add has its id listed among the secrets to forget before its sign-in can keep
//! anything, and stays listed until the account is added or the credential store keeps nothing
//! for it ([`super::keys`]): a sign-in Ore quit in the middle of leaves nothing behind for good.
//! One that renewed an account removed meanwhile is listed then.

mod web;

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use ore_core::adding::{self, NotSignedIn, Service, Trial, WebSignIn};
use ore_core::{AccountId, Directory, Protocol, Provider, Secret, ServerError, Servers};
use ore_feature_accounts::{self as accounts, Attempt};
use ore_keychain::Keychain;
use ore_oauth::SignedIn;
use ore_sync::Credentials;
use rune::Tx;

pub(crate) use web::{Browser, OnWeb, Page, Stop};

use super::links::unopened;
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

/// Whose sign-in it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whose {
    /// An account to add, under this id once its sign-in is taken.
    New(AccountId),
    /// The account Ore has, which signs in again.
    Known(AccountId),
}

impl Whose {
    fn account(self) -> AccountId {
        match self {
            Self::New(account) | Self::Known(account) => account,
        }
    }
}

/// What a sign-in handed to a worker signs in with.
enum Job {
    /// The servers `trial` tries, with `password`.
    Password { trial: Box<Trial>, password: Secret },
    /// The service's page, in the person's browser.
    Web(WebSignIn),
}

/// What a worker says of its sign-in.
enum Report {
    /// The service's page the sign-in `ticket` waits on is ready, for the person's browser.
    Page { ticket: u64, page: Page },
    /// The sign-in ended.
    Signed(Signed),
}

/// What came of a sign-in: it was taken and what signs the account in is kept, or what to tell
/// the person.
struct Signed {
    ticket: u64,
    whose: Whose,
    came: Result<Taken, String>,
}

/// A sign-in taken.
enum Taken {
    /// The servers `trial` tried took the password, as they took it.
    Servers { trial: Box<Trial>, servers: Servers },
    /// Someone signed in on a service's page to an account of `provider`'s as `email`, by `name`
    /// there when it gave one.
    Web { provider: Provider, email: String, name: Option<String> },
}

impl Taken {
    /// The address of the account signed in to.
    fn email(&self) -> &str {
        match self {
            Self::Servers { trial, .. } => &trial.email,
            Self::Web { email, .. } => email,
        }
    }
}

/// What the window hears of the sign-ins.
enum Heard {
    /// The page the sheet's sign-in, `ticket`, waits on is ready, at `address`.
    Page { ticket: u64, address: String },
    /// A sign-in ended, and whether the sheet waited for it.
    Signed { signed: Signed, awaited: bool },
}

/// The sign-in the sheet waits for.
struct Awaited {
    ticket: u64,
    /// What stops it waiting for the person on a service's page, once that is ready.
    stop: Option<Stop>,
}

/// The window's side of the sign-ins.
pub(crate) struct SignIns {
    sign_in: Arc<dyn SignIn>,
    on_web: Arc<dyn OnWeb>,
    keychain: Arc<dyn Keychain>,
    /// Where the workers say what came of their sign-ins, and the window hears it.
    reports: Sender<Report>,
    heard: Receiver<Report>,
    wake: Wake,
    /// The ticket the next sign-in takes.
    next: u64,
    /// The sign-in the sheet waits for; none once the person cancelled it, or when none runs.
    awaited: Option<Awaited>,
    /// Sign-ins started whose end hasn't come in, those cancelled included.
    out: usize,
}

impl SignIns {
    pub(crate) fn new(
        sign_in: Arc<dyn SignIn>,
        on_web: Arc<dyn OnWeb>,
        keychain: Arc<dyn Keychain>,
        wake: Wake,
    ) -> Self {
        let (reports, heard) = mpsc::channel();
        Self { sign_in, on_web, keychain, reports, heard, wake, next: 0, awaited: None, out: 0 }
    }

    /// Whether people can sign in on `service`'s page.
    fn offers(&self, service: Service) -> bool {
        self.on_web.offers(service)
    }

    /// Signs in as `job` says, for `whose` account, on a worker of its own, the sheet waiting for
    /// it. When no worker can start, what came of it comes at once.
    fn start(&mut self, whose: Whose, job: Job) {
        let ticket = self.next;
        self.next += 1;
        self.awaited = Some(Awaited { ticket, stop: None });
        self.out += 1;
        let (sign_in, on_web, keychain, reports, wake) =
            (self.sign_in.clone(), self.on_web.clone(), self.keychain.clone(), self.reports.clone(), self.wake.clone());
        let started = rune::task::spawn("ore-sign-in", move || {
            // Saying fails only once the window has gone, and with it anyone to tell.
            let say = |report| {
                if reports.send(report).is_ok() {
                    wake.wake();
                }
            };
            let came = run(&*sign_in, &*on_web, &*keychain, whose, job, &mut |page| say(Report::Page { ticket, page }));
            say(Report::Signed(Signed { ticket, whose, came }));
        });
        if let Err(err) = started {
            let came = Err(format!("Ore couldn’t start signing in: {err}."));
            // The receiving end is this one's own, so it is there to take it.
            self.reports.send(Report::Signed(Signed { ticket, whose, came })).ok();
        }
    }

    /// The sign-in `ticket`, while the sheet waits for it.
    fn awaited(&mut self, ticket: u64) -> Option<&mut Awaited> {
        self.awaited.as_mut().filter(|awaited| awaited.ticket == ticket)
    }

    /// The person cancelled: what the sign-in under way comes to changes nothing on the sheet, and
    /// one waiting for them on a service's page stops.
    fn stop_waiting(&mut self) {
        if let Some(Awaited { stop: Some(stop), .. }) = self.awaited.take() {
            halt(stop);
        }
    }

    /// What the workers said since the last look. A page the sheet no longer waits on is stopped
    /// at once.
    fn take(&mut self) -> Vec<Heard> {
        let reports: Vec<Report> = self.heard.try_iter().collect();
        let mut heard = Vec::with_capacity(reports.len());
        for report in reports {
            match report {
                Report::Page { ticket, page } => match self.awaited(ticket) {
                    Some(awaited) => {
                        awaited.stop = Some(page.stop);
                        heard.push(Heard::Page { ticket, address: page.address });
                    }
                    None => halt(page.stop),
                },
                Report::Signed(signed) => {
                    self.out -= 1;
                    let awaited = self.awaited(signed.ticket).is_some();
                    if awaited {
                        self.awaited = None;
                    }
                    heard.push(Heard::Signed { signed, awaited });
                }
            }
        }
        heard
    }

    /// Whether every sign-in started has ended, and what came of it has been taken in.
    pub(crate) fn is_idle(&self) -> bool {
        self.out == 0
    }
}

/// Stops a sign-in waiting for the person, on a worker, as stopping reaches the way back to Ore on
/// this computer. Only when the system has no thread left to give does the window stop it itself.
fn halt(stop: Stop) {
    let worker = stop.clone();
    if rune::task::spawn("ore-sign-in", move || worker()).is_err() {
        stop();
    }
}

/// Signs in as `job` says, for `whose` account, handing `ready` the page a sign-in on a service's
/// page waits on; and keeps what signs the account in once the sign-in was taken.
fn run(
    sign_in: &dyn SignIn,
    on_web: &dyn OnWeb,
    keychain: &dyn Keychain,
    whose: Whose,
    job: Job,
    ready: &mut dyn FnMut(Page),
) -> Result<Taken, String> {
    match job {
        Job::Password { trial, password } => {
            let servers = sign_in.sign_in(&trial, &password).map_err(|not| trial.why_not(&not))?;
            keychain
                .write(whose.account(), &password)
                .map_err(|err| format!("Ore signed in, but couldn’t keep the password: {err}."))?;
            Ok(Taken::Servers { trial, servers })
        }
        Job::Web(web) => {
            let signed = on_web.sign_in(&web, ready)?;
            if let Some(why) = web.mismatch(&signed.email) {
                return Err(why);
            }
            keychain
                .write(whose.account(), &signed.refresh)
                .map_err(|err| format!("Ore signed in, but couldn’t keep the sign-in: {err}."))?;
            Ok(Taken::Web { provider: provider(web.service(), &signed), email: signed.email, name: signed.name })
        }
    }
}

/// The provider of the account `signed` in to on `service`'s page: a Microsoft account's directory
/// is the one its sign-in named.
fn provider(service: Service, signed: &SignedIn) -> Provider {
    match service {
        Service::Google => Provider::Gmail,
        Service::Microsoft => Provider::Microsoft(Directory::of_tenant(signed.tenant.as_deref())),
    }
}

impl App {
    /// Signs in as `attempt` says, for the account sheet: an account to add takes an id no
    /// account has had.
    pub(crate) fn sign_in(&mut self, attempt: Attempt) {
        let (renewing, job) = match attempt {
            Attempt::Password { trial, password, renewing } => (renewing, Job::Password { trial, password }),
            Attempt::Web(web) => {
                let renewing = match &web {
                    WebSignIn::Add(_) => None,
                    WebSignIn::Renew(renewal) => Some(renewal.account),
                };
                (renewing, Job::Web(web))
            }
        };
        let whose = match renewing {
            Some(account) => Whose::Known(account),
            None => {
                let account = self.store.fresh_account_id(random_u64);
                self.store.list_secret_to_forget(account);
                Whose::New(account)
            }
        };
        self.sign_ins.start(whose, job);
    }

    /// Whether people can sign in on `service`'s page.
    pub(crate) fn signs_in_on(&self, service: Service) -> bool {
        self.sign_ins.offers(service)
    }

    /// The person cancelled the sign-in the sheet waited for.
    pub(crate) fn stop_signing_in(&mut self) {
        self.sign_ins.stop_waiting();
    }

    /// Takes in what came of the sign-ins: a page for the person's browser to open, an account
    /// added, or one that syncs again with what the person gave; and tells the sheet what came of
    /// the one it waits for. True when what the window shows changed.
    pub(crate) fn take_signed_in(&mut self, tx: &mut Tx) -> bool {
        let heard = self.sign_ins.take();
        let changed = !heard.is_empty();
        for heard in heard {
            match heard {
                Heard::Page { ticket, address } => self.open_sign_in_page(ticket, address, tx),
                Heard::Signed { signed, awaited } => self.end_sign_in(signed, awaited),
            }
        }
        changed
    }

    /// Has the person's browser open `page`, which the sheet's sign-in `ticket` waits on, and tells
    /// the sheet whether it did.
    fn open_sign_in_page(&mut self, ticket: u64, page: String, tx: &mut Tx) {
        let told = page.clone();
        let asked = tx.open_url_then(&page, move |app: &mut App, opened, _| {
            // The person may have cancelled meanwhile, and started another.
            if app.sign_ins.awaited(ticket).is_some() {
                accounts::page_opened(app, told, opened.map_err(unopened));
            }
        });
        if let Err(err) = asked {
            accounts::page_opened(self, page, Err(unopened(err)));
        }
    }

    /// Takes in what came of a sign-in, telling the sheet when it `awaited` it.
    fn end_sign_in(&mut self, signed: Signed, awaited: bool) {
        let Signed { whose, came, .. } = signed;
        let told = match (whose, came) {
            (Whose::New(account), Ok(taken)) if awaited => self.add_signed_in(account, taken),
            // Never added: nothing is to sign in with what was kept for it.
            (Whose::New(account), Ok(taken)) => {
                self.keys.forget(account, taken.email());
                return;
            }
            // Whatever it kept before it failed is for no account.
            (Whose::New(account), Err(why)) => {
                self.keys.sweep(account);
                Err(why)
            }
            // Removed while it signed in again: what it kept is for no account either.
            (Whose::Known(account), Ok(_)) if self.store.account(account).is_none() => {
                self.store.list_secret_to_forget(account);
                self.keys.sweep(account);
                Ok(())
            }
            (Whose::Known(account), Ok(_)) => {
                self.reconnected(account);
                Ok(())
            }
            (Whose::Known(_), Err(why)) => Err(why),
        };
        if awaited {
            accounts::signed_in(self, told);
        }
    }

    /// `account` signed in again: its mail and calendars are asked for at once, and each body its
    /// server couldn't give is asked for again as it shows, with no Try Again to press.
    fn reconnected(&mut self, account: AccountId) {
        self.account_signed_in(account);
        let store = &self.store;
        let its_own = |message| store.message(message).is_some_and(|message| message.account == account);
        self.bodies.forget_failed(|message, _, _| its_own(message));
    }

    /// Adds the account `taken` signed in to, under `account`; or says why it couldn't be, what
    /// was kept for it then forgotten.
    fn add_signed_in(&mut self, account: AccountId, taken: Taken) -> Result<(), String> {
        let email = taken.email().to_owned();
        let new = match taken {
            Taken::Servers { trial, servers } => Ok(trial.account(account, servers)),
            // Only the service said who signed in, so only now is it known whether Ore has them.
            Taken::Web { provider, email, name } => match adding::already_in(&self.store, &email) {
                Some(why) => Err(why),
                None => Ok(adding::signed_in(account, provider, &email, name.as_deref())),
            },
        };
        let added = new.and_then(|new| {
            self.store.add_account(new, Vec::new()).map_err(|err| format!("Ore couldn’t add the account: {err}."))
        });
        if added.is_err() {
            self.keys.forget(account, &email);
        }
        added
    }
}

/// A random number, for an account's id.
fn random_u64() -> u64 {
    let bytes = random_bytes();
    u64::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7]])
}

#[cfg(test)]
mod tests;
