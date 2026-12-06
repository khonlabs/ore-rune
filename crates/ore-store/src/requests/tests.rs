use ore_core::{
    Account, AccountId, Action, Call, ChangeSet, MailIntent, MailStore, MailboxRole, MessageId, Organization, Outcome,
    Provider, RemoteMailbox, RemoteRef, Stage, SyncScope, Timestamp, Work,
};

use crate::tests::{HOME, as_left_by, header, remote, saved, synced};
use crate::{Database, Error};

const WORK: AccountId = AccountId(2);

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_796_428_800 + seconds).unwrap()
}

/// [`synced`], with a second account whose mail carries labels, its server's message "w1" in its
/// Inbox.
fn with_labels() -> MailStore {
    let mut store = synced();
    let work = Account::new(WORK, Provider::Gmail, "me@work.example", "Me").with_organization(Organization::Labels);
    store.add_account(work, Vec::new()).unwrap();
    let listing = vec![
        RemoteMailbox::new(remote("INBOX"), MailboxRole::Inbox, "INBOX"),
        RemoteMailbox::new(remote("Label_1"), MailboxRole::Custom, "Design"),
    ];
    store.replace_mailboxes(WORK, listing).unwrap();
    store
        .apply_changes(WORK, ChangeSet { upserts: vec![header("w1", "INBOX")], ..ChangeSet::new(SyncScope::Account) })
        .unwrap();
    store
}

fn named(store: &MailStore, account: AccountId, name: &str) -> MessageId {
    store.message_named(account, &RemoteRef::new(name)).unwrap()
}

fn act(store: &mut MailStore, action: Action, message: MessageId, seconds: i64) {
    store.apply(&MailIntent::one(action, message), at(seconds)).unwrap();
}

/// [`synced`] with its server asked to move "1" into the folder and to delete "2" for good.
fn asking() -> MailStore {
    let mut store = synced();
    let projects = store.mailbox_named(HOME, &remote("Work/Projects")).unwrap().id;
    let (one, two) = (named(&store, HOME, "1"), named(&store, HOME, "2"));
    act(&mut store, Action::Move { to: projects, from: None }, one, 0);
    act(&mut store, Action::DeleteForever, two, 0);
    store.claim(HOME, at(5));
    store
}

fn rows(db: &Database, table: &str) -> i64 {
    db.connection.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get(0)).unwrap()
}

#[test]
fn what_a_server_is_asked_reads_back_as_it_was_saved() {
    let mut store = with_labels();
    let (one, two, w1) = (named(&store, HOME, "1"), named(&store, HOME, "2"), named(&store, WORK, "w1"));
    let projects = store.mailbox_named(HOME, &remote("Work/Projects")).unwrap().id;
    let design = store.mailbox_named(WORK, &remote("Label_1")).unwrap().id;
    act(&mut store, Action::Move { to: projects, from: None }, one, 0);
    act(&mut store, Action::Labels { add: vec![design], remove: Vec::new() }, w1, 0);
    act(&mut store, Action::Archive, w1, 0);
    store.claim(HOME, at(5));
    store.claim(WORK, at(5));
    act(&mut store, Action::Flag(true), one, 6);
    act(&mut store, Action::MarkRead(false), w1, 7);
    act(&mut store, Action::DeleteForever, two, 8);

    let changes = store.take_changes();
    let mut db = Database::in_memory().unwrap();
    db.save(&changes).unwrap();
    let loaded = db.load().unwrap();
    assert_eq!(loaded, saved(&changes));
    assert_eq!((loaded.requests.len(), loaded.waiting.len(), loaded.doomed.len()), (2, 2, 1));

    let restored = MailStore::restore(loaded).unwrap();
    for id in [one, w1] {
        assert_eq!(restored.request(id).map(|r| &r.change), store.request(id).map(|r| &r.change), "{id:?}");
        assert_eq!(restored.waiting_since(id), store.waiting_since(id), "{id:?}");
    }
    assert_eq!(restored.request(one).unwrap().stage, Stage::Due { at: at(5), tries: 1 }, "asked again at once");
    assert_eq!(restored.requests_due(HOME), Some(at(5)));
}

#[test]
fn what_a_server_has_done_leaves_nothing_behind() {
    let mut store = asking();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!((rows(&db, "request"), rows(&db, "request_mailbox"), rows(&db, "doomed")), (1, 1, 1));

    let calls = store.claim(HOME, at(5));
    assert!(calls.is_empty(), "both were asked already");
    let asked = |work: Work, name: &str| Call { account: HOME, work, references: vec![RemoteRef::new(name)], tries: 1 };
    let moved = store.request(named(&store, HOME, "1")).unwrap().change.clone();
    let moved = moved.named(|mailbox| store.mailbox(*mailbox)?.remote.clone()).unwrap();
    store.answer(&asked(Work::Change(moved), "1"), Outcome::Done { renamed: Vec::new() }, at(6));
    store.answer(&asked(Work::DeleteForever, "2"), Outcome::Done { renamed: Vec::new() }, at(6));
    db.save(&store.take_changes()).unwrap();

    for table in ["request", "request_mailbox", "waiting", "doomed"] {
        assert_eq!(rows(&db, table), 0, "{table}");
    }
}

#[test]
fn a_file_from_before_requests_were_kept_takes_them_once_opened() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = synced();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 6);

    let mut db = Database::open(&path).unwrap();
    let loaded = db.load().unwrap();
    assert!(loaded.requests.is_empty() && loaded.waiting.is_empty() && loaded.doomed.is_empty());
    let two = named(&store, HOME, "2");
    act(&mut store, Action::DeleteForever, two, 0);
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.load().unwrap().doomed, vec![(HOME, RemoteRef::new("2"), Stage::first(at(0)))]);
}

#[test]
fn a_request_no_ore_writes_is_refused() {
    let corruptions = [
        "UPDATE request SET stage = 'sent'",
        "UPDATE request SET tries = -1",
        "UPDATE request SET refile = NULL",
        "UPDATE request SET refile = 'copy'",
        "UPDATE request_mailbox SET side = 'out'",
        "UPDATE request_mailbox SET side = 'up'",
        "DELETE FROM request_mailbox",
        "UPDATE doomed SET stage = 'gone'",
        "UPDATE doomed SET name = '1'",
    ];
    for corruption in corruptions {
        let mut db = Database::in_memory().unwrap();
        db.save(&asking().take_changes()).unwrap();
        db.connection.execute(corruption, []).unwrap();
        let refused = match db.load() {
            Err(Error::Corrupt(_)) => true,
            Ok(saved) => MailStore::restore(saved).is_err(),
            Err(_) => false,
        };
        assert!(refused, "{corruption}");
    }
}
