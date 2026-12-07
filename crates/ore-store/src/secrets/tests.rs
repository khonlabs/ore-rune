use ore_core::{AccountId, MailStore};

use crate::Database;
use crate::tests::{HOME, account, as_left_by};

#[test]
fn a_removed_accounts_secret_is_listed_with_its_removal_until_forgotten() {
    let mut store = MailStore::new();
    store.add_account(account(HOME), Vec::new()).unwrap();
    let signing_in = AccountId(9);
    store.list_secret_to_forget(signing_in);
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.load().unwrap().secrets_to_forget, [signing_in]);

    store.remove_account(HOME).unwrap();
    store.secret_forgotten(signing_in);
    db.save(&store.take_changes()).unwrap();
    let saved = db.load().unwrap();
    assert!(saved.accounts.is_empty());
    assert_eq!(saved.secrets_to_forget, [HOME], "listed in the save that removed it");

    let mut restored = MailStore::restore(saved).unwrap();
    restored.secret_forgotten(HOME);
    db.save(&restored.take_changes()).unwrap();
    assert!(db.load().unwrap().secrets_to_forget.is_empty());
}

#[test]
fn a_file_from_before_secrets_were_listed_lists_none() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = MailStore::new();
    store.add_account(account(HOME), Vec::new()).unwrap();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 14);

    let mut db = Database::open(&path).unwrap();
    assert!(db.load().unwrap().secrets_to_forget.is_empty());
    store.remove_account(HOME).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.load().unwrap().secrets_to_forget, [HOME]);
}
