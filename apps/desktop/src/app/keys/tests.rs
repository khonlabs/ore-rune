use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use ore_core::{Account, AccountId, Provider, Secret, ServerError, fixture};
use ore_feature_settings::Removal;
use ore_keychain::{Error, Keychain, MemoryKeychain, STORE};
use rune::Runtime;

use super::*;
use crate::app::fake_web::FakeWeb;
use crate::app::{App, Mail, Outside, Source};
use crate::testing::{settle, told, window};

/// A keychain that stays locked: nothing is read from it, kept in it or forgotten.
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

#[test]
fn removing_an_account_forgets_its_password_and_no_other() {
    let keychain = Arc::new(MemoryKeychain::new());
    for account in [fixture::PERSONAL, fixture::WORK] {
        keychain.write(account, &Secret::new(format!("pw {}", account.0))).unwrap();
    }
    let outside = Outside { keychain: keychain.clone(), ..Outside::memory(Arc::new(FakeWeb::default()), None) };
    let mut app = App::start(Source::Memory, fixture::demo(), Mail::Open, outside);

    app.remove_account(fixture::PERSONAL, Removal::Here, 0.0);
    // Closing waits for what the worker was asked before.
    app.keys.close();

    assert_eq!(keychain.read(fixture::PERSONAL).unwrap(), None);
    assert_eq!(keychain.read(fixture::WORK).unwrap(), Some(Secret::new("pw 2")));
    assert_eq!(app.keys.said(), Some(Said::Forgotten(fixture::PERSONAL)));
    assert_eq!(app.keys.said(), None);
}

#[test]
fn a_password_the_keychain_wont_forget_is_told() {
    let mut keys = Keys::start(Arc::new(Locked), Wake::default());
    let store = fixture::demo();
    let account = store.account(fixture::WORK).unwrap();

    keys.forget(account.id, account.title());
    keys.close();

    let name = account.title();
    let why = format!(
        "The password for “{name}” is still kept: Ore wasn’t let into {STORE}: it is locked. Ore tries again when it \
         next opens."
    );
    assert_eq!(keys.said(), Some(Said::Failed(why)));
    assert_eq!(keys.said(), None, "told once");
}

#[test]
fn a_sweep_says_what_it_forgot_and_nothing_of_what_it_couldnt() {
    let keychain = Arc::new(MemoryKeychain::new());
    keychain.write(fixture::WORK, &Secret::new("pw")).unwrap();
    let mut keys = Keys::start(keychain.clone(), Wake::default());
    keys.sweep(fixture::WORK);
    keys.sweep(AccountId(77));
    keys.close();
    assert_eq!(keychain.read(fixture::WORK).unwrap(), None);
    let said: Vec<Said> = std::iter::from_fn(|| keys.said()).collect();
    assert_eq!(said, [Said::Forgotten(fixture::WORK), Said::Forgotten(AccountId(77))], "none kept is forgotten too");

    let mut locked = Keys::start(Arc::new(Locked), Wake::default());
    locked.sweep(fixture::WORK);
    locked.close();
    assert_eq!(locked.said(), None);
}

/// A revoker that answers `answer`, and the secrets it was handed, in turn.
fn revoker(answer: Result<(), ServerError>) -> (Revoker, mpsc::Receiver<Secret>) {
    let (handed, secrets) = mpsc::channel();
    let revoker: Revoker = Box::new(move |secret: &Secret| {
        handed.send(secret.clone()).unwrap();
        answer
    });
    (revoker, secrets)
}

#[test]
fn ending_an_accounts_access_hands_its_provider_the_secret_kept_for_it_which_goes() {
    let keychain = Arc::new(MemoryKeychain::new());
    keychain.write(fixture::WORK, &Secret::new("1//refresh")).unwrap();
    let mut keys = Keys::start(keychain.clone(), Wake::default());
    let (revoker, handed) = revoker(Ok(()));

    keys.forget_and_revoke(fixture::WORK, "Work", revoker);
    keys.close();

    assert_eq!(handed.try_iter().collect::<Vec<_>>(), [Secret::new("1//refresh")]);
    assert_eq!(keychain.read(fixture::WORK).unwrap(), None);
    assert_eq!(keys.said(), Some(Said::Forgotten(fixture::WORK)));
    assert_eq!(keys.said(), None);
}

#[test]
fn access_that_couldnt_be_ended_is_told_and_the_secret_goes_all_the_same() {
    let unrevoked = unrevoked("Work");
    assert_eq!(
        unrevoked,
        "Ore couldn’t end its access to “Work”. The account is removed from this computer; remove Ore from that \
         account’s security settings to end its access."
    );

    let keychain = Arc::new(MemoryKeychain::new());
    keychain.write(fixture::WORK, &Secret::new("1//refresh")).unwrap();
    let mut keys = Keys::start(keychain.clone(), Wake::default());
    let (refused, asked) = revoker(Err(ServerError::Unavailable("Google is down.".to_owned())));
    keys.forget_and_revoke(fixture::WORK, "Work", refused);
    // Nothing kept to hand over: the provider isn't asked.
    let (unasked, unhanded) = revoker(Ok(()));
    keys.forget_and_revoke(fixture::WORK, "Work", unasked);
    keys.close();

    assert_eq!(keychain.read(fixture::WORK).unwrap(), None);
    assert_eq!((asked.try_iter().count(), unhanded.try_iter().count()), (1, 0));
    let failed = |said: &Said| matches!(said, Said::Failed(why) if *why == unrevoked);
    let said: Vec<Said> = std::iter::from_fn(|| keys.said()).collect();
    assert_eq!(said.iter().filter(|said| failed(said)).count(), 2, "{said:?}");
    assert_eq!(said.len(), 4, "each forgotten, a second time as none was kept");
}

#[test]
fn nothing_is_asked_once_closed() {
    let keychain = Arc::new(MemoryKeychain::new());
    keychain.write(fixture::WORK, &Secret::new("pw")).unwrap();
    let mut keys = Keys::start(keychain.clone(), Wake::default());
    keys.close();

    let store = fixture::demo();
    let account = store.account(fixture::WORK).unwrap();
    keys.forget(account.id, account.title());
    assert_eq!(keychain.read(fixture::WORK).unwrap(), Some(Secret::new("pw")));
}

/// A keychain that can be locked, nothing read from it, kept in it or forgotten meanwhile.
#[derive(Default)]
struct Lockable {
    kept: MemoryKeychain,
    locked: AtomicBool,
}

impl Lockable {
    fn lock(&self, locked: bool) {
        self.locked.store(locked, Ordering::Relaxed);
    }

    fn open(&self) -> Result<&MemoryKeychain, Error> {
        match self.locked.load(Ordering::Relaxed) {
            true => Err(Error::Locked("it is locked".to_owned())),
            false => Ok(&self.kept),
        }
    }
}

impl Keychain for Lockable {
    fn read(&self, account: AccountId) -> Result<Option<Secret>, Error> {
        self.open()?.read(account)
    }

    fn write(&self, account: AccountId, secret: &Secret) -> Result<(), Error> {
        self.open()?.write(account, secret)
    }

    fn delete(&self, account: AccountId) -> Result<(), Error> {
        self.open()?.delete(account)
    }

    fn replace(&self, account: AccountId, old: &Secret, new: &Secret) -> Result<bool, Error> {
        self.open()?.replace(account, old, new)
    }
}

/// Lets the window take in what its workers say until `done` holds of it.
fn until(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, done: impl Fn(&App) -> bool) {
    rt.frame(1.0 / 60.0);
    while !done(&rt.state) {
        woken.recv_timeout(Duration::from_secs(10)).expect("what a worker says wakes the window");
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn a_password_the_keychain_wouldnt_forget_is_forgotten_when_ore_next_opens() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let keychain = Arc::new(Lockable::default());
    let ore = || {
        let outside = Outside { keychain: keychain.clone(), ..Outside::memory(Arc::new(FakeWeb::default()), None) };
        let (mut rt, woken) = window(App::on_file(path.clone(), outside));
        settle(&mut rt, &woken);
        (rt, woken)
    };
    let (mut rt, woken) = ore();
    let account = Account::new(AccountId(1), Provider::Demo, "me@home.example", "Me");
    rt.state.store.add_account(account.clone(), Vec::new()).unwrap();
    keychain.write(account.id, &Secret::new("pw")).unwrap();
    keychain.lock(true);

    rt.update(|app, tx| app.remove_account(account.id, Removal::Here, tx.clock()));
    until(&mut rt, &woken, |app| app.notices.showing().next().is_some());
    let why = told(&rt).pop().map(|(_, why)| why).unwrap_or_default();
    let kept = format!("The password for “{}” is still kept", account.title());
    assert!(why.starts_with(&kept) && why.ends_with("when it next opens."), "{why}");
    rt.update(|app, tx| app.close(tx));
    keychain.lock(false);
    assert_eq!(keychain.read(account.id).unwrap(), Some(Secret::new("pw")), "kept still");

    let listed =
        || -> Vec<_> { ore_store::Database::open(&path).unwrap().load().unwrap().secrets_to_forget().collect() };
    assert_eq!(listed(), [account.id], "listed in the file with its removal");

    let (mut next, woken) = ore();
    until(&mut next, &woken, |app| app.store.secrets_to_forget().next().is_none());
    assert_eq!(keychain.read(account.id).unwrap(), None);
    next.update(|app, tx| app.close(tx));
    assert!(listed().is_empty(), "nor listed");
}
