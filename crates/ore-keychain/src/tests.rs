use std::any::Any;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use keyring_core::api::{CredentialApi, CredentialStoreApi};
use keyring_core::{Credential, CredentialStore, Entry, mock};
use ore_core::{AccountId, Secret};

use super::*;

const SERVICE: &str = "com.khonlabs.ore.tests";
const HOME: AccountId = AccountId(1);
const WORK: AccountId = AccountId(2);

/// A keychain over `store`, as `SystemKeychain` stands on this computer's.
fn over(store: &Arc<mock::Store>) -> SystemKeychain {
    let store: Arc<CredentialStore> = store.clone();
    SystemKeychain::with(SERVICE, Box::new(move || Ok(Arc::clone(&store))))
}

/// The mock credential `store` keeps for `account`, to break or look into.
fn kept(store: &mock::Store, account: AccountId) -> Entry {
    store.build(SERVICE, &account.0.to_string(), None).unwrap()
}

fn cred(entry: &Entry) -> &mock::Cred {
    entry.as_any().downcast_ref().unwrap()
}

/// Every keychain keeps, replaces and forgets a secret alike.
fn keeps_replaces_and_forgets(keychain: &dyn Keychain) {
    assert_eq!(keychain.read(HOME).unwrap(), None);
    keychain.write(HOME, &Secret::new("first")).unwrap();
    keychain.write(WORK, &Secret::new("work")).unwrap();
    keychain.write(HOME, &Secret::new("second")).unwrap();
    assert_eq!(keychain.read(HOME).unwrap(), Some(Secret::new("second")));

    assert!(keychain.replace(HOME, &Secret::new("second"), &Secret::new("third")).unwrap());
    assert_eq!(keychain.read(HOME).unwrap(), Some(Secret::new("third")));
    assert!(!keychain.replace(HOME, &Secret::new("second"), &Secret::new("late")).unwrap(), "another is kept by now");
    assert_eq!(keychain.read(HOME).unwrap(), Some(Secret::new("third")), "and stays");

    keychain.delete(HOME).unwrap();
    assert_eq!(keychain.read(HOME).unwrap(), None);
    keychain.delete(HOME).unwrap();
    assert_eq!(keychain.read(WORK).unwrap(), Some(Secret::new("work")), "each account's own");
    assert!(
        !keychain.replace(HOME, &Secret::new("third"), &Secret::new("fourth")).unwrap(),
        "forgotten, none to replace"
    );
    assert_eq!(keychain.read(HOME).unwrap(), None, "and none is brought back");
}

/// Every vault keeps and forgets a secret by its name alike.
fn keeps_and_forgets_by_name(vault: &dyn Vault) {
    assert_eq!(vault.secret("openai").unwrap(), None);
    vault.keep("openai", &Secret::new("sk-first")).unwrap();
    vault.keep("claude", &Secret::new("sk-claude")).unwrap();
    vault.keep("openai", &Secret::new("sk-second")).unwrap();
    assert_eq!(vault.secret("openai").unwrap(), Some(Secret::new("sk-second")));
    vault.forget("openai").unwrap();
    vault.forget("openai").unwrap();
    assert_eq!(vault.secret("openai").unwrap(), None);
    assert_eq!(vault.secret("claude").unwrap(), Some(Secret::new("sk-claude")), "each name's own");
}

#[test]
fn a_memory_vault_keeps_and_forgets_by_name() {
    keeps_and_forgets_by_name(&MemoryKeychain::new());
}

#[test]
fn the_system_vault_keeps_and_forgets_by_name() {
    let store = mock::Store::new().unwrap();
    keeps_and_forgets_by_name(&over(&store));
    over(&store).keep("gemini", &Secret::new("key")).unwrap();
    assert_eq!(store.build(SERVICE, "gemini", None).unwrap().get_password().unwrap(), "key");
}

#[test]
fn a_memory_keychain_keeps_replaces_and_forgets() {
    keeps_replaces_and_forgets(&MemoryKeychain::new());
}

#[test]
fn the_system_keychain_keeps_replaces_and_forgets() {
    keeps_replaces_and_forgets(&over(&mock::Store::new().unwrap()));
}

#[test]
fn a_secret_is_kept_under_the_service_named_by_its_account() {
    let store = mock::Store::new().unwrap();
    over(&store).write(WORK, &Secret::new("work")).unwrap();
    assert_eq!(kept(&store, WORK).get_password().unwrap(), "work");

    let other: Arc<CredentialStore> = store.clone();
    let other = SystemKeychain::with("another.app", Box::new(move || Ok(Arc::clone(&other))));
    assert_eq!(other.read(WORK).unwrap(), None, "another service's secrets are its own");
}

#[test]
fn a_store_out_of_reach_is_tried_again_until_it_is_reached() {
    let store = mock::Store::new().unwrap();
    let tries = Arc::new(AtomicUsize::new(0));
    let keychain = {
        let (store, tries): (Arc<CredentialStore>, _) = (store.clone(), tries.clone());
        SystemKeychain::with(
            SERVICE,
            Box::new(move || match tries.fetch_add(1, Ordering::SeqCst) {
                0 => Err(keyring_core::Error::PlatformFailure("no secret service is running".into())),
                _ => Ok(Arc::clone(&store)),
            }),
        )
    };

    let error = keychain.read(HOME).unwrap_err();
    assert_eq!(error, Error::Unavailable("no secret service is running".to_owned()));
    keychain.write(HOME, &Secret::new("pw")).unwrap();
    keychain.read(HOME).unwrap();
    assert_eq!(tries.load(Ordering::SeqCst), 2, "reached once, then kept");
}

#[test]
fn a_locked_store_says_so() {
    let store = mock::Store::new().unwrap();
    let entry = kept(&store, HOME);
    cred(&entry).set_error(keyring_core::Error::NoStorageAccess("the keychain is locked".into()));
    assert_eq!(over(&store).read(HOME), Err(Error::Locked("the keychain is locked".to_owned())));
}

#[test]
fn what_no_ore_saved_is_refused_without_showing_it() {
    let store = mock::Store::new().unwrap();
    let entry = kept(&store, HOME);
    cred(&entry).inner.lock().unwrap().get_mut().secret = Some(vec![0xff, b's', b'e', b'c']);

    let error = over(&store).read(HOME).unwrap_err();
    assert!(matches!(error, Error::Failed(_)));
    assert!(!format!("{error} {error:?}").contains("sec"));
}

#[test]
fn a_secret_the_store_loses_is_not_kept() {
    let keychain = SystemKeychain::with(SERVICE, Box::new(|| Ok(Arc::new(Forgetful))));
    let error = keychain.write(HOME, &Secret::new("pw")).unwrap_err();
    assert_eq!(error, Error::Failed("the password didn’t stay saved".to_owned()));
}

#[test]
fn a_secret_too_long_for_the_store_is_kept_whole_in_pieces() {
    let store = Arc::new(Narrow::default());
    let keychain = {
        let store = store.clone();
        SystemKeychain::with(SERVICE, Box::new(move || Ok(store.clone())))
    };
    let long = |letter: &str, length: usize| Secret::new(letter.repeat(length));

    for (secret, entries) in [
        (long("a", 1280), 1),
        (long("b", 1281), 4),
        (long("c", 6000), 11),
        (long("😀", 700), 3),
        (long("d", 2000), 5),
        (Secret::new("short"), 1),
    ] {
        keychain.write(HOME, &secret).unwrap();
        assert_eq!(keychain.read(HOME).unwrap(), Some(secret));
        assert_eq!(store.count(), entries, "none of the one before stays");
    }

    keychain.write(HOME, &long("e", 3000)).unwrap();
    assert!(keychain.replace(HOME, &long("e", 3000), &long("f", 3000)).unwrap());
    assert_eq!(keychain.read(HOME).unwrap(), Some(long("f", 3000)));
    keychain.delete(HOME).unwrap();
    assert_eq!((keychain.read(HOME).unwrap(), store.count()), (None, 0));
}

#[test]
fn a_secret_whose_successor_is_kept_only_in_part_stays() {
    let store = Arc::new(Narrow::default());
    let keychain = {
        let store = store.clone();
        SystemKeychain::with(SERVICE, Box::new(move || Ok(store.clone())))
    };
    keychain.write(HOME, &Secret::new("a".repeat(3000))).unwrap();
    store.breaks_in(3);
    assert!(keychain.write(HOME, &Secret::new("b".repeat(3000))).is_err());
    assert_eq!(keychain.read(HOME).unwrap(), Some(Secret::new("a".repeat(3000))));
    keychain.write(HOME, &Secret::new("c".repeat(3000))).unwrap();
    assert_eq!(keychain.read(HOME).unwrap(), Some(Secret::new("c".repeat(3000))));
}

#[test]
fn a_store_that_fails_partway_leaves_a_whole_secret_and_once_it_is_forgotten_nothing() {
    let secret = |character: &str, length| Secret::new(character.repeat(length));
    for (old, new) in [(3000, 3000), (3000, 5), (5, 3000), (1300, 6000)] {
        let (old, new) = (secret("a", old), secret("b", new));
        for (keeping, forgetting) in (0..24).flat_map(|keeping| (0..24).map(move |forgetting| (keeping, forgetting))) {
            let store = Arc::new(Narrow::default());
            let keychain = {
                let store = store.clone();
                SystemKeychain::with(SERVICE, Box::new(move || Ok(store.clone())))
            };
            keychain.write(HOME, &old).unwrap();
            store.breaks_in(keeping);
            let kept = if keychain.write(HOME, &new).is_ok() { &new } else { &old };
            assert_eq!(keychain.read(HOME).unwrap().as_ref(), Some(kept), "{keeping} changes before it broke");

            store.breaks_in(forgetting);
            if keychain.delete(HOME).is_err() {
                keychain.delete(HOME).unwrap();
            }
            assert_eq!(store.count(), 0, "{keeping} changes before it broke, and {forgetting}");
        }
    }
}

#[test]
fn the_store_is_named_in_what_went_wrong() {
    let error = Error::Locked("it is locked".to_owned());
    assert_eq!(error.to_string(), format!("Ore wasn’t let into {STORE}: it is locked"));
}

/// A store that takes every secret and keeps none.
#[derive(Debug)]
struct Forgetful;

impl CredentialStoreApi for Forgetful {
    fn vendor(&self) -> String {
        "forgetful".to_owned()
    }

    fn id(&self) -> String {
        "forgetful".to_owned()
    }

    fn build(&self, _: &str, _: &str, _: Option<&HashMap<&str, &str>>) -> keyring_core::Result<Entry> {
        Ok(Entry::new_with_credential(Arc::new(Forgetful)))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl CredentialApi for Forgetful {
    fn set_secret(&self, _: &[u8]) -> keyring_core::Result<()> {
        Ok(())
    }

    fn get_secret(&self) -> keyring_core::Result<Vec<u8>> {
        Err(keyring_core::Error::NoEntry)
    }

    fn delete_credential(&self) -> keyring_core::Result<()> {
        Err(keyring_core::Error::NoEntry)
    }

    fn get_credential(&self) -> keyring_core::Result<Option<Arc<Credential>>> {
        Ok(None)
    }

    fn get_specifiers(&self) -> Option<(String, String)> {
        None
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A store that takes no secret longer than 1280 characters in UTF-16, as Credential Manager.
#[derive(Clone, Debug, Default)]
struct Narrow {
    kept: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    /// How many more secrets it takes or lets go of before it fails to, once, where it is to.
    breaks_in: Arc<Mutex<Option<usize>>>,
}

/// An entry of [`Narrow`].
#[derive(Debug)]
struct Slot {
    store: Narrow,
    name: String,
}

impl Narrow {
    fn count(&self) -> usize {
        self.kept.lock().unwrap().len()
    }

    fn breaks_in(&self, changes: usize) {
        *self.breaks_in.lock().unwrap() = Some(changes);
    }

    /// Counts a change down, and fails it when it is the one to.
    fn change(&self) -> keyring_core::Result<()> {
        let mut breaks_in = self.breaks_in.lock().unwrap();
        let fails = *breaks_in == Some(0);
        *breaks_in = breaks_in.and_then(|left| left.checked_sub(1));
        if fails { Err(keyring_core::Error::PlatformFailure("the disk is full".into())) } else { Ok(()) }
    }
}

impl CredentialStoreApi for Narrow {
    fn vendor(&self) -> String {
        "narrow".to_owned()
    }

    fn id(&self) -> String {
        "narrow".to_owned()
    }

    fn build(&self, _: &str, user: &str, _: Option<&HashMap<&str, &str>>) -> keyring_core::Result<Entry> {
        Ok(Entry::new_with_credential(Arc::new(Slot { store: self.clone(), name: user.to_owned() })))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl CredentialApi for Slot {
    fn set_secret(&self, secret: &[u8]) -> keyring_core::Result<()> {
        if str::from_utf8(secret).unwrap().encode_utf16().count() > 1280 {
            return Err(keyring_core::Error::TooLong("secret".to_owned(), 2560));
        }
        self.store.change()?;
        self.store.kept.lock().unwrap().insert(self.name.clone(), secret.to_vec());
        Ok(())
    }

    fn get_secret(&self) -> keyring_core::Result<Vec<u8>> {
        self.store.kept.lock().unwrap().get(&self.name).cloned().ok_or(keyring_core::Error::NoEntry)
    }

    fn delete_credential(&self) -> keyring_core::Result<()> {
        self.get_secret()?;
        self.store.change()?;
        self.store.kept.lock().unwrap().remove(&self.name).map(|_| ()).ok_or(keyring_core::Error::NoEntry)
    }

    fn get_credential(&self) -> keyring_core::Result<Option<Arc<Credential>>> {
        Ok(None)
    }

    fn get_specifiers(&self) -> Option<(String, String)> {
        None
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
