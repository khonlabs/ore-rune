use ore_core::{Action, MailIntent, MailboxId, Scope, Timestamp, fixture};

use crate::Database;
use crate::tests::rows;

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(fixture::DAY0.as_second() + seconds).unwrap()
}

#[test]
fn a_mute_reads_back_and_goes_when_it_ends_or_its_message_does() {
    let mut store = fixture::demo();
    let id = store.messages_in(Scope::Mailbox(MailboxId(10)))[0];
    store.apply(&MailIntent::one(Action::Mute(true), id), at(0)).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.load().unwrap().mutes, [id]);

    store.apply(&MailIntent::one(Action::Mute(false), id), at(1)).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert!(db.load().unwrap().mutes.is_empty(), "unmuted");

    store.apply(&MailIntent::one(Action::Mute(true), id), at(2)).unwrap();
    db.save(&store.take_changes()).unwrap();
    store.apply(&MailIntent::one(Action::DeleteForever, id), at(3)).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(rows(&db, "mute", id), 0, "gone with its message");
}
