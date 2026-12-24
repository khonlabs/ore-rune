use jiff::SignedDuration;

use crate::fixture::{self, DAY0};
use crate::{Action, Address, MailIntent, MailStore, MailboxId, MessageId, NewMessage, Scope, Timestamp};

/// A moment `hours` after the fixtures' day began.
fn at(hours: i64) -> Timestamp {
    DAY0 + SignedDuration::from_hours(hours)
}

/// The first message of the work inbox.
fn answered(store: &MailStore) -> MessageId {
    store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0]
}

/// The demo, and in it the answer the person scheduled for `hours` on, changed as `edit` does.
fn holding(hours: i64, edit: impl FnOnce(&mut NewMessage)) -> (MailStore, MessageId) {
    let mut store = fixture::demo();
    let mut answer = fixture::scheduled(store.message(answered(&store)).unwrap(), at(hours));
    edit(&mut answer);
    let id = store.ingest(answer).unwrap();
    (store, id)
}

/// When the store says message `id` goes, seen `hours` after the day began.
fn goes(store: &MailStore, id: MessageId, hours: i64) -> Option<Timestamp> {
    store.scheduled_for(store.message(id).unwrap(), at(hours))
}

#[test]
fn mail_the_person_scheduled_on_gmail_waits_until_its_time() {
    let (store, id) = holding(8, |_| {});
    assert_eq!(goes(&store, id, 0), Some(at(8)));
    assert_eq!(goes(&store, id, 8), None, "its time has come");
}

#[test]
fn mail_filed_where_it_has_settled_waits_for_nothing() {
    let settled: [(MailboxId, &str); 5] = [
        (fixture::WORK_SENT, "sent, on a clock behind Gmail’s"),
        (fixture::WORK_DRAFTS, "still being written"),
        (fixture::WORK_INBOX, "come to the person"),
        (fixture::WORK_TRASH, "thrown away"),
        (fixture::WORK_SPAM, "junk"),
    ];
    for (mailbox, why) in settled {
        let (store, id) = holding(8, |answer| answer.mailboxes = vec![mailbox]);
        assert_eq!(goes(&store, id, 0), None, "{why}");
    }
    let (store, id) = holding(8, |answer| answer.mailboxes = vec![fixture::DESIGN]);
    assert_eq!(goes(&store, id, 0), Some(at(8)), "a label of the person’s says nothing of it");
}

#[test]
fn only_the_persons_own_mail_waits_and_only_where_sent_mail_is_labelled_so() {
    let (store, id) = holding(8, |answer| answer.from = Address::email("ploy@ore.example").into());
    assert_eq!(goes(&store, id, 0), None, "someone else’s, dated ahead");

    let (store, id) = holding(8, |answer| {
        answer.account = fixture::PERSONAL;
        answer.from = Address::email("nok@example.com").into();
        answer.mailboxes = vec![fixture::PERSONAL_ARCHIVE];
    });
    assert_eq!(goes(&store, id, 0), None, "a folder of the person’s may hold mail sent");
}

#[test]
fn the_next_to_go_is_the_soonest_still_waiting() {
    let (mut store, _) = holding(8, |_| {});
    let sooner = fixture::scheduled(store.message(answered(&store)).unwrap(), at(4));
    store.ingest(sooner).unwrap();
    assert_eq!(store.next_scheduled(at(0)), Some(at(4)));
    assert_eq!(store.next_scheduled(at(4)), Some(at(8)));
    assert_eq!(store.next_scheduled(at(8)), None);
}

#[test]
fn a_conversations_row_says_when_what_waits_in_it_goes() {
    let (store, _) = holding(8, |_| {});
    let row = answered(&store);
    assert_eq!(store.gathered(row, at(0)).unwrap().scheduled, Some(at(8)));
    assert_eq!(store.gathered(row, at(8)).unwrap().scheduled, None);
}

/// Junk is what others send: the person's answer still goes where they scheduled it to.
#[test]
fn junking_a_conversation_leaves_what_the_person_scheduled_in_it_to_go() {
    let (mut store, id) = holding(8, |_| {});
    let received = answered(&store);
    let junked = MailIntent::new(Action::MarkJunk, store.conversation_at(received));
    assert!(junked.messages.contains(&id), "the answer is of the conversation");
    store.apply(&junked, at(0)).unwrap();
    assert!(store.is_junk(store.message(received).unwrap()));
    assert_eq!(goes(&store, id, 0), Some(at(8)));

    // Once Gmail has sent it, it is in Sent; one it never sent is mail like any other.
    store.apply(&MailIntent::one(Action::MarkJunk, id), at(9)).unwrap();
    assert!(store.is_junk(store.message(id).unwrap()));
}
