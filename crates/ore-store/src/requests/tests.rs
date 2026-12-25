use ore_core::{
    Account, AccountId, Action, Call, ChangeSet, Deletion, Draft, DraftId, DraftVersion, Hold, MailIntent, MailStore,
    MailboxRole, MessageId, Organization, Outcome, Prefill, Provider, RemoteMailbox, RemoteRef, SaveOutcome, SavedCopy,
    Stage, SyncScope, Timestamp, Upload, UploadTry, Work, fixture,
};

use crate::tests::{HOME, as_left_by, delete_forever, header, imap_account, remote, saved, synced};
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
        RemoteMailbox::new(remote("TRASH"), MailboxRole::Trash, "Trash"),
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
    ask(&mut store);
    store
}

/// Has the server of [`synced`] mail in `store` asked to move "1" into the folder and to delete "2"
/// for good.
fn ask(store: &mut MailStore) {
    let projects = store.mailbox_named(HOME, &remote("Work/Projects")).unwrap().id;
    let (one, two) = (named(store, HOME, "1"), named(store, HOME, "2"));
    act(store, Action::Move { to: projects, from: None }, one, 0);
    delete_forever(store, two, at(0));
    store.claim(HOME, at(5));
}

/// [`synced`] with Drafts on the server, and two drafts written here: "D-1" on its way to it,
/// "D-2" waiting to go.
fn uploading() -> (MailStore, MessageId, MessageId) {
    let mut store = synced();
    let mut listing = vec![
        RemoteMailbox::new(remote("INBOX"), MailboxRole::Inbox, "INBOX"),
        RemoteMailbox::new(remote("Drafts"), MailboxRole::Drafts, "Drafts"),
        RemoteMailbox::new(remote("Trash"), MailboxRole::Trash, "Trash"),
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

/// A try at uploading HOME's draft "D-1", by the Message-ID its copy went with.
fn tried(message_id: &str) -> UploadTry {
    UploadTry { account: HOME, draft: DraftId::new("D-1"), message_id: message_id.to_owned() }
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
    delete_forever(&mut store, two, at(8));

    let changes = store.take_changes();
    let mut db = Database::in_memory().unwrap();
    db.save(&changes).unwrap();
    let loaded = db.kept().unwrap();
    assert_eq!(loaded, saved(&changes));
    assert_eq!((loaded.requests.len(), loaded.waiting.len(), loaded.doomed.len()), (2, 2, 1));

    let restored = db.load().unwrap();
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
    let asked = |work: Work, name: &str| Call {
        account: HOME,
        work,
        references: vec![RemoteRef::new(name)],
        from: None,
        tries: 1,
    };
    let moved = store.request(named(&store, HOME, "1")).unwrap().change.clone();
    let moved = moved.named(|mailbox| store.mailbox(*mailbox)?.remote.clone()).unwrap();
    store.answer(&asked(Work::Change(moved), "1"), Outcome::Done { renamed: Vec::new() }, at(6));
    store.answer(&asked(Work::DeleteForever, "2"), Outcome::Done { renamed: Vec::new() }, at(6));
    db.save(&store.take_changes()).unwrap();

    for table in ["request", "request_mailbox", "waiting", "doomed"] {
        assert_eq!(rows(&db, table), 0, "{table}");
    }
}

/// A message filed in a mailbox that isn't there is refused by the file, and everything saved with it.
#[test]
fn what_is_taken_back_once_a_label_is_gone_is_saved_with_the_rest() {
    let mut store = with_labels();
    let w1 = named(&store, WORK, "w1");
    let label = |store: &MailStore, name: &str| store.mailbox_named(WORK, &remote(name)).map(|mailbox| mailbox.id);
    let (inbox, design) = (label(&store, "INBOX").unwrap(), label(&store, "Label_1").unwrap());
    act(&mut store, Action::Labels { add: vec![design], remove: Vec::new() }, w1, 0);
    let mut listing = vec![
        RemoteMailbox::new(remote("INBOX"), MailboxRole::Inbox, "INBOX"),
        RemoteMailbox::new(remote("TRASH"), MailboxRole::Trash, "Trash"),
        RemoteMailbox::new(remote("Label_1"), MailboxRole::Custom, "Design"),
    ];
    store.replace_mailboxes(WORK, listing.clone()).unwrap();
    let undo = store.apply(&MailIntent::one(Action::Trash, w1), at(1)).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();

    listing.retain(|mailbox| mailbox.id != remote("Label_1"));
    store.replace_mailboxes(WORK, listing).unwrap();
    store.undo(&undo, at(2));
    db.save(&store.take_changes()).unwrap();
    let restored = db.load().unwrap();
    assert_eq!(*restored.message(w1).unwrap().mailboxes, [inbox]);
}

/// An IMAP account whose server lists `mail` in its Inbox.
fn on_imap(mail: &[&str]) -> MailStore {
    let mut store = MailStore::new();
    store.add_account(imap_account(HOME), Vec::new()).unwrap();
    let listing = vec![
        RemoteMailbox::new(remote("INBOX"), MailboxRole::Inbox, "INBOX"),
        RemoteMailbox::new(remote("Trash"), MailboxRole::Trash, "Trash"),
    ];
    store.replace_mailboxes(HOME, listing).unwrap();
    let upserts = mail.iter().map(|name| header(name, "INBOX")).collect();
    store.apply_changes(HOME, ChangeSet { upserts, ..ChangeSet::new(SyncScope::Mailbox(remote("INBOX"))) }).unwrap();
    store
}

#[test]
fn what_is_sought_for_its_name_reads_back_as_it_was_saved() {
    let mut store = on_imap(&["INBOX:7:1", "INBOX:7:2"]);
    let [one, two] = ["INBOX:7:1", "INBOX:7:2"].map(|name| named(&store, HOME, name));
    act(&mut store, Action::Trash, one, 0);
    act(&mut store, Action::Trash, two, 0);
    let mut db = Database::in_memory().unwrap();
    let call = store.claim(HOME, at(5)).remove(0);
    store.apply(&MailIntent::one(Action::DeleteForever, two), at(6)).unwrap();
    let changes = store.take_changes();
    db.save(&changes).unwrap();
    assert_eq!(db.kept().unwrap(), saved(&changes), "being moved");

    store.answer(&call, Outcome::Done { renamed: Vec::new() }, at(7));
    db.save(&store.take_changes()).unwrap();
    let mut restored = db.load().unwrap();
    assert_eq!(restored.server_copy(one).unwrap().reference, None);
    let trash = SyncScope::Mailbox(remote("Trash"));
    assert_eq!((restored.sought(HOME), store.sought(HOME)), ([(trash.clone(), 2)].into(), [(trash.clone(), 2)].into()));

    restored.apply_changes(HOME, ChangeSet { is_through: true, ..ChangeSet::new(trash) }).unwrap();
    db.save(&restored.take_changes()).unwrap();
    assert_eq!((rows(&db, "sought"), rows(&db, "server_copy")), (0, 0), "neither is there");
}

#[test]
fn what_is_sought_in_two_mailboxes_is_saved_as_sought_in_each() {
    let mut store = on_imap(&["INBOX:7:1"]);
    let one = named(&store, HOME, "INBOX:7:1");
    act(&mut store, Action::Trash, one, 0);
    let call = store.claim(HOME, at(5)).remove(0);
    store.answer(&call, Outcome::Later, at(6));
    let inbox = SyncScope::Mailbox(remote("INBOX"));
    store.apply_changes(HOME, ChangeSet { reset: true, ..ChangeSet::new(inbox.clone()) }).unwrap();
    store.apply(&MailIntent::one(Action::DeleteForever, one), at(7)).unwrap();

    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    let mut restored = db.load().unwrap();
    assert_eq!((restored.sought(HOME), rows(&db, "sought")), (store.sought(HOME), 2));

    restored.apply_changes(HOME, ChangeSet { is_through: true, ..ChangeSet::new(inbox) }).unwrap();
    db.save(&restored.take_changes()).unwrap();
    let trash = SyncScope::Mailbox(remote("Trash"));
    assert_eq!((db.load().unwrap().sought(HOME), rows(&db, "sought")), ([(trash, 1)].into(), 1));
}

/// An Ore before this kept calling a message it moved what it had been called where that was.
#[test]
fn a_file_from_before_names_could_be_unknown_seeks_the_mail_called_by_another_mailbox() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = on_imap(&["INBOX:7:1", "Trash:9:4"]);
    let elsewhere = named(&store, HOME, "Trash:9:4");
    act(&mut store, Action::Flag(true), elsewhere, 0);
    let one = named(&store, HOME, "INBOX:7:1");
    let others = Account::new(WORK, Provider::Demo, "me@work.example", "Me");
    store.add_account(others, Vec::new()).unwrap();
    store.replace_mailboxes(WORK, vec![RemoteMailbox::new(remote("INBOX"), MailboxRole::Inbox, "INBOX")]).unwrap();
    let theirs = ChangeSet { upserts: vec![header("w1", "INBOX")], ..ChangeSet::new(SyncScope::Account) };
    store.apply_changes(WORK, theirs).unwrap();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 39);

    let mut store = Database::open(&path).unwrap().load().unwrap();
    assert_eq!(
        (named(&store, HOME, "INBOX:7:1"), store.server_copy(elsewhere).unwrap().reference.clone()),
        (one, None)
    );
    assert!(store.message_named(WORK, &RemoteRef::new("w1")).is_some(), "named so wherever it is");
    assert_eq!((store.unsent_changes(HOME), store.claim(HOME, at(60))), (1, Vec::new()), "its flag waits for its name");
}

#[test]
fn a_message_gmail_keeps_in_its_trash_is_remembered_as_deleted() {
    let mut store = with_labels();
    let w1 = named(&store, WORK, "w1");
    delete_forever(&mut store, w1, at(0));
    store.claim(WORK, at(0));
    let deleted =
        Call { account: WORK, work: Work::DeleteForever, references: vec![RemoteRef::new("w1")], from: None, tries: 1 };
    store.answer(&deleted, Outcome::Done { renamed: Vec::new() }, at(1));

    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().doomed, vec![(WORK, RemoteRef::new("w1"), Deletion::Trashed { since: at(1) })]);
}

#[test]
fn the_copy_of_a_draft_let_go_of_is_remembered_in_the_version_last_known() {
    let (mut store, _, _) = uploading();
    let version = DraftVersion::new("CQAAABYA").saying("7f");
    let copy = SavedCopy { version: Some(version.clone()), ..RemoteRef::new("d2").into() };
    let save = store.claim_saves(HOME, at(15)).remove(0);
    store.answer_save(&save, SaveOutcome::Saved(copy), at(16));
    store.discard_draft(&DraftId::new("D-2"), None, at(17));
    let mut db = Database::in_memory().unwrap();
    let changes = store.take_changes();
    db.save(&changes).unwrap();

    let loaded = db.kept().unwrap();
    let let_go = Deletion::letting_go(Some(version.clone()), at(17));
    assert_eq!(loaded.doomed, [(HOME, RemoteRef::new("d2"), let_go)]);
    assert_eq!(loaded.doomed, saved(&changes).doomed);
    let calls = db.load().unwrap().claim(HOME, at(17));
    assert_eq!(calls.iter().map(|call| &call.work).collect::<Vec<_>>(), [&Work::LetGo(Some(version))]);
}

/// What an older Ore wrote down to delete is deleted, as it was going to be.
#[test]
fn a_file_from_before_copies_were_let_go_of_deletes_what_it_was_to() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    Database::open(&path).unwrap().save(&asking().take_changes()).unwrap();
    as_left_by(&path, 35);
    let doomed = Database::open(&path).unwrap().kept().unwrap().beside.doomed;
    let asked = Deletion::Asked(Stage::Asked { since: at(5), tries: 1 });
    assert_eq!(doomed, [(HOME, RemoteRef::new("2"), asked)]);
}

#[test]
fn a_file_from_before_requests_were_kept_takes_them_once_opened() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = synced();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 6);

    let mut db = Database::open(&path).unwrap();
    let loaded = db.kept().unwrap();
    assert!(loaded.requests.is_empty() && loaded.waiting.is_empty() && loaded.doomed.is_empty());
    let two = named(&store, HOME, "2");
    delete_forever(&mut store, two, at(0));
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().doomed, vec![(HOME, RemoteRef::new("2"), Deletion::first(at(0)))]);
}

#[test]
fn where_uploading_each_draft_stands_reads_back_as_it_was_saved() {
    let (mut store, one, two) = uploading();
    let changes = store.take_changes();
    let mut db = Database::in_memory().unwrap();
    db.save(&changes).unwrap();
    let loaded = db.kept().unwrap();
    // The person writes none of them as Ore opens.
    let going = |saved: i64, stage| Upload::Going { stamp: fixture::stamp(at(saved)), hold: Hold::Done, stage };
    let (asked, due) = (going(0, Stage::Asked { since: at(5), tries: 1 }), going(10, Stage::first(at(15))));
    assert_eq!(loaded.uploads, [(one, asked), (two, due.clone())]);

    let restored = db.load().unwrap();
    let reopened = going(0, Stage::Due { at: at(5), tries: 1 });
    assert_eq!((restored.upload(one), restored.upload(two)), (Some(&reopened), Some(&due)));
}

#[test]
fn a_draft_whose_upload_may_have_left_a_copy_is_remembered_until_none_may_have() {
    let (mut store, _, _) = uploading();
    store.discard_draft(&DraftId::new("D-1"), None, at(11));
    let mut db = Database::in_memory().unwrap();
    let changes = store.take_changes();
    db.save(&changes).unwrap();
    let loaded = db.kept().unwrap();
    let message_id = fixture::stamp(at(0)).message_id("me@home.example");
    assert_eq!(loaded.strays, [(tried(&message_id), at(5))], "gone since, its answer is yet to come");
    assert_eq!(loaded.strays, saved(&changes).strays);

    let mut store = db.load().unwrap();
    store.settle_strays(HOME, &SyncScope::Account, at(4_000));
    db.save(&store.take_changes()).unwrap();
    assert_eq!(rows(&db, "stray"), 0);
}

/// Only a try yet to be answered is known to have been in doubt.
#[test]
fn a_file_from_before_strays_were_kept_takes_those_its_uploads_may_have_left() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut store, _, _) = uploading();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 32);
    let loaded = Database::open(&path).unwrap().kept().unwrap();
    assert_eq!(loaded.strays, [(tried(""), at(5))]);
}

/// Of a draft with one row for all its tries, the last alone is known, and not by which Message-ID.
#[test]
fn a_file_from_before_each_try_was_told_apart_keeps_what_it_knew_to_be_in_doubt() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut store, _, _) = uploading();
    store.discard_draft(&DraftId::new("D-2"), None, at(11));
    store.lose_answers(HOME, at(12));
    assert_eq!(store.claim_saves(HOME, at(60)).len(), 1);
    let mut db = Database::open(&path).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(rows(&db, "stray"), 2, "each try's");
    drop(db);
    as_left_by(&path, 35);

    let mut db = Database::open(&path).unwrap();
    let loaded = db.kept().unwrap();
    assert_eq!(loaded.strays, [(tried(""), at(60))]);
    let mut store = db.load().unwrap();
    store.settle_strays(HOME, &SyncScope::Account, at(4_000));
    db.save(&store.take_changes()).unwrap();
    assert_eq!(rows(&db, "stray"), 0);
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
    let loaded = db.kept().unwrap().beside.uploads;
    assert!(matches!(&loaded[0], (id, Upload::Going { stage: Stage::Asked { .. }, .. }) if *id == one), "{loaded:?}");
    assert_eq!(loaded[1..], [(two, Upload::Refused { why: "Too large.".to_owned() })]);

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
    store.answer_save(&save, SaveOutcome::Saved(RemoteRef::new("d2").into()), at(16));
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
    assert!(db.kept().unwrap().uploads.is_empty());
    db.save(&first).unwrap();
    assert_eq!(db.kept().unwrap().uploads.len(), 2);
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
        "UPDATE upload SET stage = 'sent'",
        "UPDATE upload SET stamp = 'abc'",
    ];
    let (mut store, ..) = uploading();
    ask(&mut store);
    let changes = store.take_changes();
    for corruption in corruptions {
        let mut db = Database::in_memory().unwrap();
        db.save(&changes).unwrap();
        assert!(db.load().is_ok(), "as Ore writes it");
        assert!(db.connection.execute(corruption, []).unwrap() > 0, "{corruption} changes nothing");
        assert!(matches!(db.load(), Err(Error::Corrupt(_) | Error::Refused(_))), "{corruption}");
    }
}

/// Saved as deleted and as here all the same, a message is here: opened, Ore asks its server to
/// delete nothing it shows.
#[test]
fn a_message_saved_as_deleted_and_here_is_here() {
    let mut store = asking();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    db.connection.execute("UPDATE doomed SET name = '1'", []).unwrap();
    let mut restored = db.load().unwrap();
    assert!(restored.message_named(HOME, &RemoteRef::new("1")).is_some());
    assert!(restored.claim(HOME, at(60)).iter().all(|call| call.work != Work::DeleteForever));
}
