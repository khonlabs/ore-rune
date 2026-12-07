use ore_core::{
    Account, AccountId, Action, Call, ChangeSet, Draft, DraftId, MailIntent, MailStore, MailboxRole, MessageId,
    Organization, Outcome, Prefill, Provider, RemoteMailbox, RemoteRef, SaveOutcome, Stage, SyncScope, Timestamp,
    Upload, Work, fixture,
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

/// [`synced`] with Drafts on the server, and two drafts written here: "D-1" on its way to it,
/// "D-2" waiting to go.
fn uploading() -> (MailStore, MessageId, MessageId) {
    let mut store = synced();
    let mut listing = vec![
        RemoteMailbox::new(remote("INBOX"), MailboxRole::Inbox, "INBOX"),
        RemoteMailbox::new(remote("Drafts"), MailboxRole::Drafts, "Drafts"),
    ];
    listing.push(RemoteMailbox::nested(remote("Work/Projects"), vec!["Work".to_owned(), "Projects".to_owned()]));
    store.replace_mailboxes(HOME, listing).unwrap();
    let save = |store: &mut MailStore, id: &str, seconds: i64| {
        let draft = Draft::start(DraftId::new(id), &Prefill::default(), store.account(HOME).unwrap());
        store.save_draft(draft, None, fixture::stamp(at(seconds))).unwrap()
    };
    let one = save(&mut store, "D-1", 0);
    store.claim_saves(HOME, at(5));
    let two = save(&mut store, "D-2", 10);
    (store, one, two)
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
fn where_uploading_each_draft_stands_reads_back_as_it_was_saved() {
    let (mut store, one, two) = uploading();
    let changes = store.take_changes();
    let mut db = Database::in_memory().unwrap();
    db.save(&changes).unwrap();
    let loaded = db.load().unwrap();
    assert_eq!(loaded.uploads, saved(&changes).uploads);
    let asked = Upload::Going { stamp: fixture::stamp(at(0)), stage: Stage::Asked { since: at(5), tries: 1 } };
    let due = Upload::Going { stamp: fixture::stamp(at(10)), stage: Stage::first(at(15)) };
    assert_eq!(loaded.uploads, [(one, asked), (two, due.clone())]);

    let restored = MailStore::restore(loaded).unwrap();
    let reopened = Upload::Going { stamp: fixture::stamp(at(0)), stage: Stage::Due { at: at(5), tries: 1 } };
    assert_eq!((restored.upload(one), restored.upload(two)), (Some(&reopened), Some(&due)));
}

#[test]
fn a_draft_its_server_refused_reads_back_refused_until_it_is_saved_again_or_let_go() {
    let (mut store, one, two) = uploading();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    let save = store.claim_saves(HOME, at(15)).remove(0);
    assert_eq!(save.message, two);
    store.answer_save(&save, SaveOutcome::Refused("Too large.".to_owned()), at(16));
    db.save(&store.take_changes()).unwrap();
    assert_eq!((rows(&db, "upload"), rows(&db, "refused_draft")), (1, 1), "one on its way, one refused");
    let refused = Upload::Refused { why: "Too large.".to_owned() };
    assert_eq!(db.load().unwrap().uploads, [(one, store.upload(one).unwrap().clone()), (two, refused)]);

    let draft = store.draft(two).unwrap().clone();
    store.save_draft(draft, None, fixture::stamp(at(20))).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!((rows(&db, "upload"), rows(&db, "refused_draft")), (2, 0), "on its way again");

    store.discard_draft(&DraftId::new("D-2"), None, at(22));
    db.save(&store.take_changes()).unwrap();
    assert_eq!((rows(&db, "upload"), rows(&db, "refused_draft")), (1, 0));
}

#[test]
fn a_draft_its_server_has_or_that_went_leaves_no_upload_behind() {
    let (mut store, one, _) = uploading();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(rows(&db, "upload"), 2);

    let save = store.claim_saves(HOME, at(15)).remove(0);
    store.answer_save(&save, SaveOutcome::Saved(RemoteRef::new("d2")), at(16));
    store.discard_draft(&DraftId::new("D-1"), Some(one), at(17));
    db.save(&store.take_changes()).unwrap();
    assert_eq!(rows(&db, "upload"), 0);
    assert_eq!(rows(&db, "draft"), 1, "the one its server has");
}

#[test]
fn a_file_from_before_uploads_were_kept_takes_them_once_opened() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut store, ..) = uploading();
    let first = store.take_changes();
    Database::open(&path).unwrap().save(&first).unwrap();
    as_left_by(&path, 7);

    let mut db = Database::open(&path).unwrap();
    assert!(db.load().unwrap().uploads.is_empty());
    db.save(&first).unwrap();
    assert_eq!(db.load().unwrap().uploads.len(), 2);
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
        "UPDATE upload SET stage = 'sent'",
        "UPDATE upload SET stamp = 'abc'",
    ];
    for corruption in corruptions {
        let mut db = Database::in_memory().unwrap();
        db.save(&asking().take_changes()).unwrap();
        db.save(&uploading().0.take_changes()).unwrap();
        db.connection.execute(corruption, []).unwrap();
        let refused = match db.load() {
            Err(Error::Corrupt(_)) => true,
            Ok(saved) => MailStore::restore(saved).is_err(),
            Err(_) => false,
        };
        assert!(refused, "{corruption}");
    }
}
