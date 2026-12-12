use ore_core::{Action, MailIntent, MailboxId, Scope, Timestamp, fixture};

use crate::Database;
use crate::tests::rows;

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(fixture::DAY0.as_second() + seconds).unwrap()
}

#[test]
fn a_snooze_reads_back_and_goes_when_it_ends_or_its_message_does() {
    let mut store = fixture::demo();
    let id = store.messages_in(Scope::Mailbox(MailboxId(10)))[0];
    store.apply(&MailIntent::one(Action::Snooze { until: at(3600) }, id), at(0)).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.load().unwrap().snoozes, [(id, at(3600))]);

    store.wake_snoozed(at(3600));
    db.save(&store.take_changes()).unwrap();
    assert!(db.load().unwrap().snoozes.is_empty(), "it came back");

    store.apply(&MailIntent::one(Action::Snooze { until: at(7200) }, id), at(3601)).unwrap();
    db.save(&store.take_changes()).unwrap();
    store.apply(&MailIntent::one(Action::DeleteForever, id), at(3602)).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(rows(&db, "snooze", id), 0, "gone with its message");
}
