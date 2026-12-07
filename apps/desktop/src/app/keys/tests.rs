use std::sync::{Arc, mpsc};

use ore_core::{AccountId, Secret, ServerError, fixture};
use ore_feature_settings::Removal;
use ore_keychain::{Error, Keychain, MemoryKeychain, STORE};

use super::*;
use crate::app::fake_web::FakeWeb;
use crate::app::{App, Mail, Outside, Source};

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
    assert_eq!(app.keys.failure(), None);
}

#[test]
fn a_password_the_keychain_wont_forget_is_told() {
    let mut keys = Keys::start(Arc::new(Locked), Wake::default());
    let store = fixture::demo();
    let account = store.account(fixture::WORK).unwrap();

    keys.forget(account.id, account.title());
    keys.close();

    let told = keys.failure().unwrap();
    let name = account.title();
    assert_eq!(told, format!("The password for “{name}” is still kept: Ore wasn’t let into {STORE}: it is locked."));
    assert_eq!(keys.failure(), None, "told once");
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
    assert_eq!(keys.failure(), None);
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
    assert_eq!((keys.failure(), keys.failure()), (Some(unrevoked.clone()), Some(unrevoked)));
    assert_eq!(keys.failure(), None);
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
