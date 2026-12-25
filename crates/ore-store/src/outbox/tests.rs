use jiff::Timestamp;
use ore_core::outbox::{Failed, Failure, Look, Looks, Unclear, Untold};
use ore_core::{
    Account, ChangeSet, Directory, Draft, DraftId, Earlier, Header, Left, MailStore, MailboxRole, Phase, Prefill,
    Provider, Receipt, RemoteMailbox, RemoteRef, ServerError, Stage, Stamp, SyncScope, fixture,
};
use rusqlite::Connection;

use crate::Database;
use crate::tests::{HOME, account, as_left_by, drafting, header, imap_account, remote, saved};

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_796_428_800 + seconds).unwrap()
}

const STAMP: Stamp =
    Stamp { date: Timestamp::constant(1_796_428_800, 0), unique: 0x0123_4567_89ab_cdef_0011_2233_4455_6677 };

/// A store with a reply carrying `files` sent and held, and a database holding it.
fn sent(files: &[(&str, &[u8])]) -> (MailStore, ore_core::OutboxId, Database) {
    let (mut store, mut draft) = drafting(files);
    draft.to = "Ploy <ploy@x.com>".to_owned();
    store.save_draft(draft.clone(), None, fixture::stamp(at(0))).unwrap();
    let id = store.queue(draft, STAMP, at(5)).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    (store, id, db)
}

/// What a server says that took a message handed over as `message_id`.
fn unnamed(message_id: &str) -> Receipt {
    Receipt { message_id: message_id.to_owned(), kept_as: None }
}

fn count(db: &Database, sql: &str) -> i64 {
    db.connection.query_row(sql, [], |row| row.get(0)).unwrap()
}

/// Where the one message in the outbox stands, as the database reads it back.
fn phase(db: &Database) -> Phase {
    let loaded = db.kept().unwrap();
    assert_eq!(loaded.outbox.len(), 1);
    loaded.outbox[0].phase.clone()
}

#[test]
fn a_message_sent_reads_back_as_it_was_sent_files_and_all() {
    let (store, id, db) = sent(&[("plan.txt", b"plan"), ("map.txt", b"map")]);
    let loaded = db.kept().unwrap();
    assert_eq!(loaded.outbox, [store.queued(id).unwrap().clone()]);
    assert!(loaded.drafts.is_empty() && loaded.messages.is_empty(), "it left Drafts");

    let restored = db.load().unwrap();
    assert_eq!(restored.queued(id).map(|queued| &queued.phase), Some(&Phase::Held { until: at(5) }));
}

/// What changed in `store` saved to `db`, and where the one message in the outbox stands as `db`
/// reads it back.
fn saved_phase(store: &mut MailStore, db: &mut Database) -> Phase {
    db.save(&store.take_changes()).unwrap();
    phase(db)
}

#[test]
fn each_phase_reads_back_as_it_stands() {
    let (mut store, id, mut db) = sending_to_file(&[]);
    assert_eq!(phase(&db), Phase::Sending { tries: 1, maybe_sent: false, name: None });

    store.not_delivered(id, Failure::Later("No connection.".to_owned()), at(6));
    let retrying = Phase::Retrying {
        at: at(21),
        tries: 1,
        error: "No connection.".to_owned(),
        earlier: Earlier::Unsent,
        left: Left::Nothing,
    };
    assert_eq!(saved_phase(&mut store, &mut db), retrying);

    store.ask_due(at(21));
    store.not_delivered(id, Failure::Uncertain("The connection dropped.".to_owned()), at(22));
    let lost =
        Phase::Unsent { tries: 2, error: "The connection dropped.".to_owned(), maybe_sent: true, left: Left::Nothing };
    assert_eq!(saved_phase(&mut store, &mut db), lost);

    store.send_now(id, at(23));
    store.ask_due(at(23));
    assert_eq!(saved_phase(&mut store, &mut db), Phase::Sending { tries: 3, maybe_sent: true, name: None });

    store.not_delivered(id, Failure::Later("Server busy.".to_owned()), at(24));
    let retrying = Phase::Retrying {
        at: at(84),
        tries: 3,
        error: "Server busy.".to_owned(),
        earlier: Earlier::Risked,
        left: Left::Nothing,
    };
    assert_eq!(saved_phase(&mut store, &mut db), retrying);

    store.ask_due(at(84));
    store.not_delivered(id, Failure::Refused("Mailbox full.".to_owned()), at(85));
    let refused = Phase::Unsent { tries: 4, error: "Mailbox full.".to_owned(), maybe_sent: true, left: Left::Nothing };
    assert_eq!(saved_phase(&mut store, &mut db), refused);
}

#[test]
fn a_message_whose_server_cant_say_reads_back_with_how_often_and_since_when() {
    let (mut store, id, mut db) = preparing(Database::in_memory().unwrap());
    let untold = || Failure::Untold("Outlook is still sending it.".to_owned());
    store.not_delivered(id, untold(), at(6));
    let known = |phase: Phase| match phase {
        Phase::Retrying { earlier, .. } | Phase::Preparing { earlier, .. } => earlier,
        phase => panic!("to be made ready again: {phase:?}"),
    };
    let once = Earlier::Untold(Untold { times: 1, since: at(6) });
    assert_eq!(known(saved_phase(&mut store, &mut db)), once);

    store.ask_due(at(21));
    assert_eq!(known(saved_phase(&mut store, &mut db)), once);
    store.not_delivered(id, untold(), at(22));
    assert_eq!(known(saved_phase(&mut store, &mut db)), Earlier::Untold(Untold { times: 2, since: at(6) }));
    store.send_now(id, at(23));
    assert_eq!(known(saved_phase(&mut store, &mut db)), Earlier::Risked);
}

#[test]
fn only_a_save_of_what_becomes_of_a_message_sent_waits_for_the_disk() {
    let (mut store, id, mut db) = sent(&[]);
    let waits = |db: &Database| count(db, "SELECT synchronous FROM pragma_synchronous") == 2;
    assert!(waits(&db), "sent, it is no draft again after a power cut");
    store.ask_due(at(5));
    db.save(&store.take_changes()).unwrap();
    assert!(waits(&db), "lost to a power cut, it would go twice");
    store.delivered(id, &unnamed("abc@ore.example"), at(6));
    db.save(&store.take_changes()).unwrap();
    assert!(waits(&db), "nor be in doubt though it went");

    let (mut store, draft) = drafting(&[]);
    store.save_draft(draft, None, fixture::stamp(at(0))).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert!(!waits(&db), "a draft is saved as it is written, again and again");
}

/// A server that keeps what it sends was handed the message whole: it is looked for in Sent, by no name.
#[test]
fn a_message_looked_for_in_sent_reads_back_as_it_stands() {
    let (_, mut draft) = drafting(&[]);
    draft.to = "Ploy <ploy@x.com>".to_owned();
    let mut store = MailStore::new();
    store.add_account(Account { provider: Provider::Demo, ..account(HOME) }, Vec::new()).unwrap();
    let id = store.queue(draft, STAMP, at(0)).unwrap();
    let mut db = Database::in_memory().unwrap();
    store.ask_due(at(0));
    store.not_delivered(id, Failure::Uncertain("The connection dropped.".to_owned()), at(1));
    let waiting = saved_phase(&mut store, &mut db);
    assert!(matches!(waiting, Phase::Settling { name: None, stage: Stage::Due { .. }, .. }), "{waiting:?}");
    store.ask_due(at(6));
    let asked = saved_phase(&mut store, &mut db);
    assert!(matches!(asked, Phase::Settling { name: None, stage: Stage::Asked { .. }, .. }), "{asked:?}");
}

#[test]
fn a_message_scheduled_reads_back_with_its_time_and_is_dated_again_when_it_goes() {
    let (mut store, mut draft) = drafting(&[]);
    draft.to = "Ploy <ploy@x.com>".to_owned();
    store.save_draft(draft.clone(), None, fixture::stamp(at(0))).unwrap();
    let id = store.schedule(draft, STAMP, at(3600)).unwrap();
    let mut db = Database::in_memory().unwrap();
    assert_eq!(saved_phase(&mut store, &mut db), Phase::Scheduled { at: at(3600) });

    store.ask_due(at(4000));
    db.save(&store.take_changes()).unwrap();
    let loaded = db.kept().unwrap();
    assert_eq!(loaded.outbox[0].stamp, Stamp { date: at(4000), ..STAMP }, "the date it went with");
    assert_eq!(loaded.outbox[0].given, STAMP.date, "looked for from when it was scheduled on");
    assert_eq!(loaded.outbox, [store.queued(id).unwrap().clone()]);
}

#[test]
fn a_messages_files_are_written_once() {
    let (mut store, id, mut db) = sent(&[("plan.txt", b"plan")]);
    store.ask_due(at(5));
    store.not_delivered(id, Failure::Later("No connection.".to_owned()), at(6));
    db.save(&store.take_changes()).unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM outbox_file"), 1);
    assert_eq!(db.kept().unwrap().outbox[0].draft.files, store.queued(id).unwrap().draft.files);
}

/// A message just sent has a Message-ID of its server's own once its copy there comes, and an answer
/// waiting to go names it by that one, whichever run of Ore sends it.
#[test]
fn what_a_waiting_answer_names_anew_reads_back_so() {
    let (mut store, answer, mut db) = sent(&[]);
    let listing = [("INBOX", MailboxRole::Inbox), ("Drafts", MailboxRole::Drafts), ("Sent", MailboxRole::Sent)];
    let listing = listing.map(|(name, role)| RemoteMailbox::new(remote(name), role, name));
    store.replace_mailboxes(HOME, listing.into()).unwrap();
    let first = Draft {
        to: "ploy@x.com".to_owned(),
        ..Draft::start(DraftId::new("D-2"), &Prefill::default(), store.account(HOME).unwrap())
    };
    let first = store.queue(first, STAMP, at(1)).unwrap();
    assert_eq!(store.ask_due(at(1)), [first]);
    let receipt = Receipt { message_id: "b@x".to_owned(), kept_as: Some(RemoteRef::new("sent-1")) };
    store.delivered(first, &receipt, at(2)).unwrap();
    db.save(&store.take_changes()).unwrap();

    let copy = Header { message_id: Some("<theirs@x>".to_owned()), ..header("sent-1", "Sent") };
    store.apply_changes(HOME, ChangeSet { upserts: vec![copy], ..ChangeSet::new(SyncScope::Account) }).unwrap();
    db.save(&store.take_changes()).unwrap();
    let loaded = db.kept().unwrap().beside.outbox.into_iter().find(|queued| queued.id == answer).unwrap();
    assert_eq!(loaded.draft.in_reply_to.as_deref(), Some("theirs@x"));
    assert_eq!(loaded.draft.references, ["a@x", "theirs@x"]);
}

#[test]
fn a_message_gone_from_the_outbox_leaves_nothing_behind() {
    let (mut store, id, mut db) = sent(&[("plan.txt", b"plan")]);
    store.take_back(id).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM outbox"), 0);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM outbox_file"), 0, "its files go with it");
    assert!(db.kept().unwrap().outbox.is_empty());
}

/// It counted looks whatever they found.
#[test]
fn a_file_from_before_what_looks_found_was_kept_has_them_begun_anew() {
    let (mut store, id, mut db) = preparing(Database::in_memory().unwrap());
    store.prepared(id, RemoteRef::new("AAk1"), at(1));
    store.not_delivered(id, Failure::Uncertain("The connection dropped.".to_owned()), at(2));
    db.save(&store.take_changes()).unwrap();
    for stage in ["settling-due", "settling-asked"] {
        db.connection.execute("UPDATE outbox SET looks = 4, stage = ?1", [stage]).unwrap();
        assert!(matches!(phase(&db), Phase::Settling { looks: None, .. }), "{stage}: {:?}", phase(&db));
    }
}

#[test]
fn a_message_in_the_outbox_holding_what_no_ore_writes_is_refused() {
    for corrupt in [
        "UPDATE outbox SET stage = 'flying'",
        "UPDATE outbox SET stage = 'held-draft'",
        "UPDATE outbox SET stage = 'settling-due-flying', error = 'Late.'",
        "UPDATE outbox SET due = NULL",
        "UPDATE outbox SET error = 'Late.'",
        "UPDATE outbox SET stamp = 'abc'",
        "UPDATE outbox SET stamp = stamp || '@noon'",
        "UPDATE outbox SET tries = -1",
    ] {
        let (_, _, db) = sent(&[]);
        db.connection.execute(corrupt, []).unwrap();
        assert!(matches!(db.load(), Err(crate::Error::Corrupt(_))), "{corrupt}");
    }
}

#[test]
fn the_outbox_is_saved_as_the_store_changed() {
    let (mut store, mut draft) = drafting(&[]);
    draft.to = "Ploy <ploy@x.com>".to_owned();
    store.queue(draft, STAMP, at(5)).unwrap();
    let changes = store.take_changes();
    let mut db = Database::in_memory().unwrap();
    db.save(&changes).unwrap();
    assert_eq!(db.kept().unwrap(), saved(&changes));
}

#[test]
fn a_file_from_before_the_outbox_takes_it_once_opened() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut store, mut draft) = drafting(&[]);
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 4);
    let tables: i64 = Connection::open(&path)
        .unwrap()
        .query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'outbox'", [], |row| row.get(0))
        .unwrap();
    assert_eq!(tables, 0, "as an older Ore left it");

    let mut db = Database::open(&path).unwrap();
    assert!(db.kept().unwrap().outbox.is_empty());
    draft.to = "Ploy <ploy@x.com>".to_owned();
    let id = store.queue(draft, STAMP, at(5)).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().outbox, [store.queued(id).unwrap().clone()]);
}

/// An IMAP account, whose server keeps no copy of what it sends, with a Sent on its server, and
/// a message from it carrying `files` on its way, nothing of it saved yet.
fn on_its_way(files: &[(&str, &[u8])]) -> (MailStore, ore_core::OutboxId) {
    let (_, mut draft) = drafting(files);
    draft.to = "Ploy <ploy@x.com>".to_owned();
    let mut store = MailStore::new();
    store.add_account(imap_account(HOME), Vec::new()).unwrap();
    let listed = [("INBOX", MailboxRole::Inbox), ("Sent", MailboxRole::Sent)];
    let listed = listed.map(|(name, role)| RemoteMailbox::new(remote(name), role, name));
    store.replace_mailboxes(HOME, listed.into()).unwrap();
    let id = store.queue(draft, STAMP, at(0)).unwrap();
    store.ask_due(at(0));
    (store, id)
}

/// [`on_its_way`], saved to a database.
fn sending_to_file(files: &[(&str, &[u8])]) -> (MailStore, ore_core::OutboxId, Database) {
    let (mut store, id) = on_its_way(files);
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    (store, id, db)
}

#[test]
fn a_copy_for_sent_keeps_its_row_and_files_until_it_is_filed() {
    let (mut store, id, mut db) = sending_to_file(&[("plan.txt", b"plan")]);
    store.delivered(id, &unnamed("abc@home.example"), at(1)).unwrap();
    db.save(&store.take_changes()).unwrap();
    let loaded = db.kept().unwrap();
    assert!(loaded.outbox.is_empty(), "gone");
    assert_eq!(loaded.sent_copies, [store.sent_copy(id).unwrap().clone()], "files and all");
    assert_eq!(count(&db, "SELECT COUNT(*) FROM outbox_file"), 1);

    store.ask_due(at(11));
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().sent_copies[0].stage, Stage::Asked { since: at(11), tries: 1 });
    let restored = db.load().unwrap();
    assert_eq!(restored.sent_copy(id).unwrap().stage, Stage::Due { at: at(11), tries: 1 }, "asked again");

    store.copy_not_filed(id, &ServerError::Unavailable("No connection.".to_owned()), at(12));
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().sent_copies[0].stage, Stage::Due { at: at(27), tries: 1 });

    store.ask_due(at(27));
    store.copy_filed(id);
    db.save(&store.take_changes()).unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM outbox"), 0);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM outbox_file"), 0, "its files go with it");
    assert!(db.kept().unwrap().sent_copies.is_empty());
}

#[test]
fn a_message_sent_and_gone_between_saves_is_written_whole_as_its_copy() {
    let (mut store, id) = on_its_way(&[("plan.txt", b"plan")]);
    store.delivered(id, &unnamed("abc@home.example"), at(1)).unwrap();
    let changes = store.take_changes();
    let mut db = Database::in_memory().unwrap();
    db.save(&changes).unwrap();
    let loaded = db.kept().unwrap();
    assert_eq!(loaded.sent_copies, [store.sent_copy(id).unwrap().clone()], "files and all");
    assert_eq!(loaded, saved(&changes));
}

#[test]
fn a_copy_for_sent_holding_what_no_ore_writes_is_refused() {
    for corrupt in [
        "UPDATE outbox SET due = NULL",
        "UPDATE outbox SET error = 'Late.'",
        "UPDATE outbox SET maybe_sent = 1",
        "UPDATE outbox SET stage = 'copy-filed'",
    ] {
        let (mut store, id, mut db) = sending_to_file(&[]);
        store.delivered(id, &unnamed("abc@home.example"), at(1)).unwrap();
        db.save(&store.take_changes()).unwrap();
        db.connection.execute(corrupt, []).unwrap();
        assert!(matches!(db.load(), Err(crate::Error::Corrupt(_))), "{corrupt}");
    }
}

/// An Outlook account, whose server sends the drafts it keeps, and a message from it carrying a file,
/// being put together there, saved to `db`.
fn preparing(mut db: Database) -> (MailStore, ore_core::OutboxId, Database) {
    let (_, mut draft) = drafting(&[("plan.txt", b"plan")]);
    draft.to = "Ploy <ploy@x.com>".to_owned();
    let mut store = MailStore::new();
    let provider = Provider::Microsoft(Directory::Organization);
    store.add_account(Account { provider, ..account(HOME) }, Vec::new()).unwrap();
    let id = store.queue(draft, STAMP, at(0)).unwrap();
    store.ask_due(at(0));
    db.save(&store.take_changes()).unwrap();
    (store, id, db)
}

#[test]
fn a_message_sent_as_its_servers_draft_reads_back_as_it_stands_with_its_name() {
    let (mut store, id, mut db) = preparing(Database::in_memory().unwrap());
    let name = || RemoteRef::new("AAk1");
    let stood = |store: &mut MailStore, db: &mut Database| {
        let saved = saved_phase(store, db);
        assert_eq!(saved, store.queued(id).unwrap().phase);
        saved
    };
    assert!(matches!(phase(&db), Phase::Preparing { left: Left::Nothing, .. }));
    for left in [Left::Unnamed, Left::Spoiled(name())] {
        let failed = Failed { why: Failure::Later("No connection.".to_owned()), left: Some(left.clone()) };
        store.not_delivered(id, failed, at(1));
        assert!(matches!(stood(&mut store, &mut db), Phase::Retrying { left: kept, .. } if kept == left));
        store.send_now(id, at(2));
        store.ask_due(at(2));
        assert!(matches!(stood(&mut store, &mut db), Phase::Preparing { left: kept, .. } if kept == left));
    }

    store.prepared(id, name(), at(3));
    assert!(matches!(stood(&mut store, &mut db), Phase::Sending { name: Some(kept), .. } if kept == name()));
    store.not_delivered(id, Failure::Uncertain("The connection dropped.".to_owned()), at(4));
    assert!(matches!(stood(&mut store, &mut db), Phase::Settling { looks: None, stage: Stage::Due { .. }, .. }));
    store.ask_due(at(9));
    assert!(matches!(stood(&mut store, &mut db), Phase::Settling { stage: Stage::Asked { tries: 1, .. }, .. }));
    for found in [Unclear::Draft, Unclear::Going, Unclear::Nothing] {
        let now = store.outbox_due().unwrap_or(at(9));
        store.ask_due(now);
        store.not_settled(id, Look::Unclear(found), now);
        let once = Some(Looks { found, times: 1 });
        assert!(
            matches!(stood(&mut store, &mut db), Phase::Settling { looks, stage: Stage::Due { .. }, .. } if looks == once)
        );
    }
    while let Some(due) = store.outbox_due() {
        store.ask_due(due);
        store.not_settled(id, Look::Unclear(Unclear::Nothing), due);
    }
    assert!(matches!(stood(&mut store, &mut db), Phase::Unsent { left: Left::Spoiled(draft), .. } if draft == name()));
    db.connection.execute("UPDATE outbox SET left_name = NULL", []).unwrap();
    assert!(matches!(db.load(), Err(crate::Error::Corrupt(_))), "a draft without the name it is known by");
}

#[test]
fn what_a_message_left_on_its_server_is_kept_without_what_it_says_until_it_is_taken_away() {
    let (mut store, id, mut db) = preparing(Database::in_memory().unwrap());
    let failed = Failed { why: Failure::Later("No connection.".to_owned()), left: Some(Left::Unnamed) };
    store.not_delivered(id, failed, at(1));
    store.withdraw(id).unwrap();
    let changes = store.take_changes();
    db.save(&changes).unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM outbox") + count(&db, "SELECT COUNT(*) FROM outbox_file"), 0);
    assert_eq!(db.kept().unwrap().leftovers, [store.leftover(id).unwrap().clone()]);

    store.ask_due(at(2));
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().leftovers, [store.leftover(id).unwrap().clone()]);
    store.cleared(id);
    db.save(&store.take_changes()).unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM leftover"), 0);
}

/// An Ore before drafts were sent by name put a large message together on Outlook as one, and kept
/// nothing of it: whether it left one there isn't known.
#[test]
fn a_file_from_before_a_messages_draft_was_kept_has_what_outlook_may_have_of_it_looked_for() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut store, id, mut db) = preparing(Database::open(&path).unwrap());
    let failed = Failed { why: Failure::Refused("Mailbox full.".to_owned()), left: Some(Left::Nothing) };
    store.not_delivered(id, failed, at(1));
    db.save(&store.take_changes()).unwrap();
    drop(db);
    as_left_by(&path, 35);

    let db = Database::open(&path).unwrap();
    assert!(matches!(phase(&db), Phase::Unsent { maybe_sent: false, left: Left::Unnamed, .. }));
}

/// It closed as Outlook was asked to send the message, and that Ore kept no name to ask after it by.
#[test]
fn a_message_such_an_ore_was_sending_as_it_closed_may_have_gone_and_is_looked_for() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut store, id, mut db) = preparing(Database::open(&path).unwrap());
    store.prepared(id, RemoteRef::new("AAk1"), at(1));
    db.save(&store.take_changes()).unwrap();
    drop(db);
    as_left_by(&path, 35);

    let db = Database::open(&path).unwrap();
    assert!(matches!(phase(&db), Phase::Unsent { maybe_sent: true, left: Left::Unnamed, .. }));
}
