use jiff::Timestamp;
use ore_core::outbox::Failure;
use ore_core::{MailStore, Phase, Stamp, fixture};
use rusqlite::Connection;

use crate::Database;
use crate::tests::{as_left_by, drafting, saved};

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

fn count(db: &Database, sql: &str) -> i64 {
    db.connection.query_row(sql, [], |row| row.get(0)).unwrap()
}

/// Where the one message in the outbox stands, as the database reads it back.
fn phase(db: &Database) -> Phase {
    let loaded = db.load().unwrap();
    assert_eq!(loaded.outbox.len(), 1);
    loaded.outbox[0].phase.clone()
}

#[test]
fn a_message_sent_reads_back_as_it_was_sent_files_and_all() {
    let (store, id, db) = sent(&[("plan.txt", b"plan"), ("map.txt", b"map")]);
    let loaded = db.load().unwrap();
    assert_eq!(loaded.outbox, [store.queued(id).unwrap().clone()]);
    assert!(loaded.drafts.is_empty() && loaded.messages.is_empty(), "it left Drafts");

    let restored = MailStore::restore(loaded).unwrap();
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
    let (mut store, id, mut db) = sent(&[]);

    store.send_due(at(5));
    assert_eq!(saved_phase(&mut store, &mut db), Phase::Sending { tries: 1 });

    store.not_delivered(id, Failure::Later("No connection.".to_owned()), at(6));
    let retrying = Phase::Retrying { at: at(21), tries: 1, error: "No connection.".to_owned() };
    assert_eq!(saved_phase(&mut store, &mut db), retrying);

    store.send_due(at(21));
    store.not_delivered(id, Failure::Uncertain("The connection dropped.".to_owned()), at(22));
    let lost = Phase::Unsent { tries: 2, error: "The connection dropped.".to_owned(), maybe_sent: true };
    assert_eq!(saved_phase(&mut store, &mut db), lost);

    store.send_now(id);
    store.not_delivered(id, Failure::Refused("Mailbox full.".to_owned()), at(23));
    let refused = Phase::Unsent { tries: 3, error: "Mailbox full.".to_owned(), maybe_sent: false };
    assert_eq!(saved_phase(&mut store, &mut db), refused);
}

#[test]
fn a_messages_files_are_written_once() {
    let (mut store, id, mut db) = sent(&[("plan.txt", b"plan")]);
    store.send_due(at(5));
    store.not_delivered(id, Failure::Later("No connection.".to_owned()), at(6));
    db.save(&store.take_changes()).unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM outbox_file"), 1);
    assert_eq!(db.load().unwrap().outbox[0].draft.files, store.queued(id).unwrap().draft.files);
}

#[test]
fn a_message_gone_from_the_outbox_leaves_nothing_behind() {
    let (mut store, id, mut db) = sent(&[("plan.txt", b"plan")]);
    store.take_back(id).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM outbox"), 0);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM outbox_file"), 0, "its files go with it");
    assert!(db.load().unwrap().outbox.is_empty());
}

#[test]
fn a_message_in_the_outbox_holding_what_no_ore_writes_is_refused() {
    for corrupt in [
        "UPDATE outbox SET stage = 'flying'",
        "UPDATE outbox SET due = NULL",
        "UPDATE outbox SET error = 'Late.'",
        "UPDATE outbox SET stamp = 'abc'",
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
    assert_eq!(db.load().unwrap(), saved(&changes));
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
    assert!(db.load().unwrap().outbox.is_empty());
    draft.to = "Ploy <ploy@x.com>".to_owned();
    let id = store.queue(draft, STAMP, at(5)).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.load().unwrap().outbox, [store.queued(id).unwrap().clone()]);
}
