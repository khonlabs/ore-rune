use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};

use ore_core::adding::{Kind, NotSignedIn, Offer, Trial, Tries};
use ore_core::sync::Status;
use ore_core::{
    Account, AccountId, Call, ChangeSet, DraftSave, MailStore, MailboxRole, Protocol, Provider, RemoteMailbox,
    RemoteRef, SavedCopy, Scope, Secret, ServerError, Servers, SyncScope, SyncState, fixture,
};
use ore_feature_accounts::Purpose;
use ore_feature_settings::Page;
use ore_feature_settings::Removal;
use ore_feature_sidebar::status_key;
use ore_keychain::{Error, Keychain, MemoryKeychain};
use ore_mime::builder::Built;
use ore_sync::{Answered, CalendarSession, Session, Transport, Watch};
use rune::{Key, Mods, Runtime};

use super::SignIn;
use crate::app::fake_web::FakeWeb;
use crate::app::sync::{self, Revoker, Servers as AccountServers};
use crate::app::{App, Mail, Outside, Source};
use crate::testing::{command, press, settle, shows, type_text, window};

const ICLOUD_PASSWORD: &str = "abcd-efgh-ijkl-mnop";

/// Servers that take every password, each signed in to as the first username it tries.
struct Takes;

impl SignIn for Takes {
    fn sign_in(&self, trial: &Trial, _: &Secret) -> Result<Servers, NotSignedIn> {
        Ok(taken(trial))
    }
}

fn taken(trial: &Trial) -> Servers {
    let first = |tries: &Tries| tries.each().next().expect("a username to try");
    Servers { imap: first(&trial.imap), smtp: first(&trial.smtp) }
}

/// Servers that turn every password down, counting the sign-ins tried.
#[derive(Default)]
struct Refuses {
    tried: AtomicUsize,
}

impl SignIn for Refuses {
    fn sign_in(&self, _: &Trial, _: &Secret) -> Result<Servers, NotSignedIn> {
        self.tried.fetch_add(1, Ordering::Relaxed);
        let error = ServerError::SignInRefused("Authentication failed.".to_owned());
        Err(NotSignedIn { protocol: Protocol::Imap, error })
    }
}

/// Servers that take every password, once the test lets each sign-in end.
struct Held {
    go: Mutex<Receiver<()>>,
}

impl Held {
    fn new() -> (Self, mpsc::Sender<()>) {
        let (go, wait) = mpsc::channel();
        (Self { go: Mutex::new(wait) }, go)
    }
}

impl SignIn for Held {
    fn sign_in(&self, trial: &Trial, _: &Secret) -> Result<Servers, NotSignedIn> {
        self.go.lock().expect("one sign-in at a time").recv().expect("the test lets it end");
        Ok(taken(trial))
    }
}

/// A keychain in memory that says which accounts a password was kept for.
#[derive(Default)]
pub(super) struct Watched {
    kept: MemoryKeychain,
    written: Mutex<Vec<AccountId>>,
}

impl Watched {
    pub(super) fn written(&self) -> Vec<AccountId> {
        self.written.lock().expect("never poisoned").clone()
    }
}

impl Keychain for Watched {
    fn read(&self, account: AccountId) -> Result<Option<Secret>, Error> {
        self.kept.read(account)
    }

    fn write(&self, account: AccountId, password: &Secret) -> Result<(), Error> {
        self.written.lock().expect("never poisoned").push(account);
        self.kept.write(account, password)
    }

    fn delete(&self, account: AccountId) -> Result<(), Error> {
        self.kept.delete(account)
    }

    fn replace(&self, account: AccountId, old: &Secret, new: &Secret) -> Result<bool, Error> {
        self.written.lock().expect("never poisoned").push(account);
        self.kept.replace(account, old, new)
    }
}

/// A keychain Ore isn't let into.
struct Locked;

impl Keychain for Locked {
    fn read(&self, _: AccountId) -> Result<Option<Secret>, Error> {
        Err(Error::Locked("it is locked".to_owned()))
    }

    fn write(&self, _: AccountId, _: &Secret) -> Result<(), Error> {
        Err(Error::Locked("it is locked".to_owned()))
    }

    fn delete(&self, _: AccountId) -> Result<(), Error> {
        Err(Error::Locked("it is locked".to_owned()))
    }

    fn replace(&self, _: AccountId, _: &Secret, _: &Secret) -> Result<bool, Error> {
        Err(Error::Locked("it is locked".to_owned()))
    }
}

/// Ore on `store` in a window, signing in through `sign_in` and keeping passwords in `keychain`.
fn ore(store: MailStore, sign_in: Arc<dyn SignIn>, keychain: Arc<dyn Keychain>) -> (Runtime<App>, Receiver<()>) {
    let outside = Outside { sign_in, keychain, ..Outside::memory(Arc::new(FakeWeb::default()), None) };
    let (mut rt, woken) = window(App::start(Source::Memory, store, Mail::Open, outside));
    settle(&mut rt, &woken);
    (rt, woken)
}

/// Clicks `key` and draws what that changed, leaving any sign-in it starts under way.
pub(super) fn click(rt: &mut Runtime<App>, key: &str) {
    assert!(rt.find(key).is_some(), "no {key} to click");
    rt.click(key);
    rt.frame(1.0 / 60.0);
}

/// Clicks into the sheet's field keyed `key` and types `text` there.
pub(super) fn type_into(rt: &mut Runtime<App>, key: &str, text: &str) {
    click(rt, key);
    type_text(rt, text);
}

/// From the welcome, enters an iCloud Mail address and its app-specific password and signs in,
/// leaving the sign-in under way.
fn sign_in_to_icloud(rt: &mut Runtime<App>, email: &str) {
    click(rt, "welcome-add-icloud");
    type_into(rt, "account-sheet-email", email);
    type_into(rt, "account-sheet-password", ICLOUD_PASSWORD);
    click(rt, "account-sheet-submit");
}

pub(super) fn shown(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().into_iter().any(|element| !element.exiting && element.key.as_deref() == Some(key))
}

pub(super) fn said(rt: &Runtime<App>) -> Option<String> {
    rt.state.account_sheet.form().and_then(|form| form.servers_said()).map(|failure| failure.why.clone())
}

#[test]
fn an_icloud_account_whose_servers_take_its_password_is_added_with_the_password_kept() {
    let keychain = Arc::new(Watched::default());
    let (mut rt, woken) = ore(MailStore::new(), Arc::new(Takes), keychain.clone());
    assert!(shown(&rt, "welcome"), "no account yet");

    sign_in_to_icloud(&mut rt, "pim@icloud.com");
    settle(&mut rt, &woken);

    let [account] = rt.state.store.accounts() else { panic!("one account: {:?}", rt.state.store.accounts()) };
    assert_eq!((account.email.as_str(), account.display_name.as_str()), ("pim@icloud.com", "pim"));
    assert!(matches!(account.provider, Provider::Icloud(_)));
    assert_eq!(keychain.read(account.id).unwrap(), Some(Secret::new(ICLOUD_PASSWORD)));
    assert_eq!(rt.state.store.secrets_to_forget().count(), 0, "the password is the account's own");
    assert!(!rt.state.account_sheet.is_open());
    assert!(!shown(&rt, "welcome"), "its mailboxes take the welcome's place");
}

#[test]
fn a_password_the_servers_turn_down_is_said_on_the_sheet_and_nothing_is_kept() {
    let keychain = Arc::new(Watched::default());
    let refuses = Arc::new(Refuses::default());
    let (mut rt, woken) = ore(MailStore::new(), refuses.clone(), keychain.clone());
    sign_in_to_icloud(&mut rt, "pim@icloud.com");
    settle(&mut rt, &woken);

    assert!(said(&rt).is_some_and(|said| said.starts_with("iCloud Mail turned down the address or password.")));
    assert!(shown(&rt, "account-sheet-servers-said"));
    assert!(rt.state.store.accounts().is_empty());
    assert!(keychain.written().is_empty());

    // The entries stay to try again.
    click(&mut rt, "account-sheet-submit");
    settle(&mut rt, &woken);
    assert_eq!(refuses.tried.load(Ordering::Relaxed), 2);
    assert!(said(&rt).is_some());
    assert!(keychain.written().is_empty());
    rt.state.keys.close();
    rt.state.take_keys();
    assert_eq!(rt.state.store.secrets_to_forget().count(), 0, "nothing kept, nothing left to forget");
}

#[test]
fn a_password_ore_cant_keep_adds_no_account_and_says_why() {
    let (mut rt, woken) = ore(MailStore::new(), Arc::new(Takes), Arc::new(Locked));
    sign_in_to_icloud(&mut rt, "pim@icloud.com");
    settle(&mut rt, &woken);

    let why = "Ore signed in, but couldn’t keep the password: Ore wasn’t let into";
    assert!(said(&rt).is_some_and(|said| said.starts_with(why)), "{:?}", said(&rt));
    assert!(rt.state.store.accounts().is_empty());
}

#[test]
fn a_sign_in_cancelled_adds_nothing_and_the_password_it_kept_is_forgotten() {
    let keychain = Arc::new(Watched::default());
    let (held, go) = Held::new();
    let (mut rt, woken) = ore(MailStore::new(), Arc::new(held), keychain.clone());
    sign_in_to_icloud(&mut rt, "pim@icloud.com");
    assert!(shows(&rt, "Signing In…"));
    assert_eq!(rt.state.store.secrets_to_forget().count(), 1, "listed before anything is kept");
    click(&mut rt, "account-sheet-cancel");
    assert!(!rt.state.account_sheet.is_open(), "the sheet closes at once");

    go.send(()).unwrap();
    settle(&mut rt, &woken);
    assert!(rt.state.store.accounts().is_empty());
    assert!(shown(&rt, "welcome"));
    // Waits for the keychain's worker to forget it.
    rt.state.keys.close();
    let [account] = keychain.written()[..] else { panic!("kept once: {:?}", keychain.written()) };
    assert_eq!(keychain.read(account).unwrap(), None);
    rt.state.take_keys();
    assert_eq!(rt.state.store.secrets_to_forget().count(), 0, "listed until forgotten");
}

#[test]
fn the_sheet_opened_again_while_a_cancelled_sign_in_ends_hears_nothing_of_it() {
    let (held, go) = Held::new();
    let (mut rt, woken) = ore(MailStore::new(), Arc::new(held), Arc::new(Watched::default()));
    sign_in_to_icloud(&mut rt, "pim@icloud.com");
    click(&mut rt, "account-sheet-cancel");
    rt.update(|app, _| ore_feature_accounts::add(app, Offer::OTHER));
    rt.frame(1.0 / 60.0);

    go.send(()).unwrap();
    settle(&mut rt, &woken);
    let form = rt.state.account_sheet.form().expect("still open");
    assert_eq!(form.kind(), Some(Kind::Imap));
    assert_eq!(said(&rt), None);
    assert!(rt.state.store.accounts().is_empty());
}

#[test]
fn add_account_in_settings_opens_the_sheet_over_it_and_escape_closes_the_sheet_alone() {
    let (mut rt, woken) = ore(fixture::demo(), Arc::new(Takes), Arc::new(Watched::default()));
    press(&mut rt, Key::Text(",".to_owned()), command());
    rt.update(|app, _| app.settings.show(Page::Accounts));
    rt.frame(1.0 / 60.0);
    click(&mut rt, "settings-add-account");
    settle(&mut rt, &woken);
    assert!(rt.state.account_sheet.is_open() && rt.state.settings.is_open());

    press(&mut rt, Key::Escape, Mods::default());
    settle(&mut rt, &woken);
    assert!(!rt.state.account_sheet.is_open(), "Escape closes the sheet on top");
    assert!(rt.state.settings.is_open(), "and leaves Settings under it open");
}

// Giving an account's password again.

/// The demo's server, keeping `account`'s mail, signed in to only with the password `keychain`
/// keeps for it, as an IMAP server would be.
struct Guarded {
    account: AccountId,
    keychain: Arc<dyn Keychain>,
}

impl AccountServers for Guarded {
    fn session(&mut self, account: &Account) -> Option<Box<dyn Session>> {
        let session = Box::new(sync::demo::server(account).session());
        (account.id == self.account)
            .then(|| Box::new(Signed { session, keychain: self.keychain.clone(), account: account.id }) as _)
    }

    fn transport(&mut self, _: &Account) -> Option<Box<dyn Transport>> {
        None
    }

    fn watch(&mut self, _: &Account) -> Option<Box<dyn Watch>> {
        None
    }

    fn calendar(&mut self, _: &Account) -> Option<Box<dyn CalendarSession>> {
        None
    }

    fn revoker(&self, _: &Account) -> Option<Revoker> {
        None
    }
}

/// A session that asks for the account's password before each job, as each connection signs in.
struct Signed {
    session: Box<dyn Session>,
    keychain: Arc<dyn Keychain>,
    account: AccountId,
}

impl Signed {
    fn signed_in(&self) -> Result<(), ServerError> {
        match self.keychain.read(self.account) {
            Ok(Some(_)) => Ok(()),
            _ => Err(ServerError::NoCredentials),
        }
    }
}

impl Session for Signed {
    fn mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, ServerError> {
        self.signed_in()?;
        self.session.mailboxes()
    }

    fn scopes(&self, mailboxes: &[RemoteMailbox]) -> Vec<SyncScope> {
        self.session.scopes(mailboxes)
    }

    fn sync(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        self.signed_in()?;
        self.session.sync(scope, state)
    }

    fn older(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        self.signed_in()?;
        self.session.older(scope, state)
    }

    fn perform(&mut self, call: &Call) -> Answered {
        if let Err(refused) = self.signed_in() {
            return Answered { each: Vec::new(), rest: Some(refused) };
        }
        self.session.perform(call)
    }

    fn save_draft(&mut self, save: &DraftSave, message: &Built) -> Result<SavedCopy, ServerError> {
        self.signed_in()?;
        self.session.save_draft(save, message)
    }

    fn refetch(&mut self, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
        self.signed_in()?;
        self.session.refetch(references)
    }

    fn source(&mut self, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
        self.signed_in()?;
        self.session.source(reference)
    }

    fn search(
        &mut self,
        search: &ore_core::ServerSearch,
        found: &mut dyn FnMut(ore_core::SearchHits),
    ) -> Result<ore_core::SearchPage, ServerError> {
        self.signed_in()?;
        self.session.search(search, found)
    }

    fn search_thread(&mut self, thread: &ore_core::ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
        self.signed_in()?;
        self.session.search_thread(thread)
    }
}

/// The demo's iCloud account kept in step with the demo's server, signed in to with the password
/// `keychain` keeps for it, in a window that signs in through `sign_in`.
fn guarded(sign_in: impl SignIn + 'static, keychain: Arc<Watched>) -> (Runtime<App>, Receiver<()>) {
    let outside = Outside {
        sign_in: Arc::new(sign_in),
        keychain: keychain.clone(),
        ..Outside::memory(Arc::new(FakeWeb::default()), None)
    };
    let guarded = Guarded { account: fixture::PERSONAL, keychain };
    let app = App::start(Source::Memory, fixture::demo(), Mail::Open, outside).syncing_with(Box::new(guarded));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken)
}

/// The demo's iCloud account with no password kept, waiting for the person to give it, in a
/// window that signs in through `sign_in`.
fn signed_out(sign_in: impl SignIn + 'static, keychain: Arc<Watched>) -> (Runtime<App>, Receiver<()>) {
    let (rt, woken) = guarded(sign_in, keychain);
    assert_eq!(status(&rt.state), Some(Status::SignedOut));
    (rt, woken)
}

/// Where keeping the demo's iCloud account in step stands.
fn status(app: &App) -> Option<Status> {
    app.account_status(fixture::PERSONAL)
}

fn in_step(app: &App) -> bool {
    matches!(status(app), Some(Status::Updated(Some(_))))
}

#[test]
fn a_password_given_again_from_the_sidebar_is_kept_and_the_account_syncs_with_it() {
    let keychain = Arc::new(Watched::default());
    let (mut rt, woken) = signed_out(Takes, keychain.clone());
    click(&mut rt, &status_key(fixture::PERSONAL));
    let form = rt.state.account_sheet.form().expect("Reconnect Account");
    assert!(matches!(form.purpose(), Purpose::Renew { account, .. } if *account == fixture::PERSONAL));
    assert!(shows(&rt, "Reconnect Account"));

    type_into(&mut rt, "account-sheet-password", ICLOUD_PASSWORD);
    click(&mut rt, "account-sheet-submit");
    settle(&mut rt, &woken);

    assert!(!rt.state.account_sheet.is_open());
    assert_eq!(keychain.read(fixture::PERSONAL).unwrap(), Some(Secret::new(ICLOUD_PASSWORD)));
    assert!(in_step(&rt.state), "{:?}", status(&rt.state));
    assert!(!shown(&rt, &status_key(fixture::PERSONAL)), "nothing to mark");
    assert_eq!(rt.state.store.accounts().len(), 2, "no account is added");
}

#[test]
fn a_password_given_again_and_cancelled_once_the_servers_took_it_is_kept() {
    let keychain = Arc::new(Watched::default());
    let (held, go) = Held::new();
    let (mut rt, woken) = signed_out(held, keychain.clone());
    rt.update(|app, _| ore_feature_accounts::renew(app, fixture::PERSONAL));
    rt.frame(1.0 / 60.0);
    type_into(&mut rt, "account-sheet-password", ICLOUD_PASSWORD);
    click(&mut rt, "account-sheet-submit");
    click(&mut rt, "account-sheet-cancel");

    go.send(()).unwrap();
    settle(&mut rt, &woken);
    // The one Ore kept before was turned down: the one the servers took is better.
    assert_eq!(keychain.read(fixture::PERSONAL).unwrap(), Some(Secret::new(ICLOUD_PASSWORD)));
    assert!(in_step(&rt.state), "{:?}", status(&rt.state));
    assert!(!rt.state.account_sheet.is_open());
}

#[test]
fn the_sheet_asking_for_an_account_removed_meanwhile_closes() {
    let (mut rt, woken) = signed_out(Takes, Arc::new(Watched::default()));
    rt.update(|app, _| ore_feature_accounts::renew(app, fixture::PERSONAL));
    settle(&mut rt, &woken);
    assert!(rt.state.account_sheet.is_open());

    rt.update(|app, tx| app.remove_account(fixture::PERSONAL, Removal::Here, tx.clock()));
    settle(&mut rt, &woken);
    assert!(!rt.state.account_sheet.is_open());
}

#[test]
fn a_password_given_again_for_an_account_removed_meanwhile_is_forgotten() {
    let keychain = Arc::new(Watched::default());
    let (held, go) = Held::new();
    let (mut rt, woken) = signed_out(held, keychain.clone());
    rt.update(|app, _| ore_feature_accounts::renew(app, fixture::PERSONAL));
    rt.frame(1.0 / 60.0);
    type_into(&mut rt, "account-sheet-password", ICLOUD_PASSWORD);
    click(&mut rt, "account-sheet-submit");
    rt.update(|app, tx| app.remove_account(fixture::PERSONAL, Removal::Here, tx.clock()));

    // The servers take it once the account is gone, and the password is kept again.
    go.send(()).unwrap();
    settle(&mut rt, &woken);
    rt.state.keys.close();
    assert_eq!(keychain.written().last(), Some(&fixture::PERSONAL));
    assert_eq!(keychain.read(fixture::PERSONAL).unwrap(), None, "forgotten after it was kept");
    rt.state.take_keys();
    assert_eq!(rt.state.store.secrets_to_forget().count(), 0);
}

#[test]
fn a_message_its_server_wouldnt_give_comes_once_its_account_reconnects_from_the_reader() {
    let keychain = Arc::new(Watched::default());
    keychain.write(fixture::PERSONAL, &Secret::new(ICLOUD_PASSWORD)).unwrap();
    let (mut rt, woken) = guarded(Takes, keychain.clone());
    assert!(in_step(&rt.state), "{:?}", status(&rt.state));
    let store = &rt.state.store;
    let archive = store.mailbox_with_role(fixture::PERSONAL, MailboxRole::Archive).unwrap().id;
    let welcome = store
        .messages_in(Scope::Mailbox(archive))
        .iter()
        .copied()
        .find(|&id| store.message(id).is_some_and(|message| message.subject == "Welcome aboard!"));
    let welcome = welcome.expect("older mail, downloaded once opened");

    // The password Ore kept stops working, as one changed with the provider does.
    keychain.delete(fixture::PERSONAL).unwrap();
    rt.update(|app, _| {
        app.open_scope(Scope::Mailbox(archive));
        app.open_message(welcome);
    });
    settle(&mut rt, &woken);
    let email = rt.state.store.account(fixture::PERSONAL).unwrap().email.clone();
    assert!(shows(&rt, &format!("Ore isn’t signed in to this account. Reconnect {email} to read it.")));
    assert!(!shown(&rt, &format!("reader-download-again-{}", welcome.0)), "asking again can't change it");

    click(&mut rt, &format!("reader-reconnect-{}", welcome.0));
    assert!(shows(&rt, "Reconnect Account"));
    type_into(&mut rt, "account-sheet-password", ICLOUD_PASSWORD);
    click(&mut rt, "account-sheet-submit");
    settle(&mut rt, &woken);

    assert!(!rt.state.account_sheet.is_open());
    assert!(shows(&rt, "Your desk is the one by the window"), "it comes on its own, with no Try Again to press");
    assert!(!shown(&rt, &format!("reader-download-failed-{}", welcome.0)));
}
