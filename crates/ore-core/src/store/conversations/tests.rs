use crate::{Action, MailIntent, Scope, Timestamp, fixture};

use super::*;

/// The demo's Inbox, and a conversation in it of more than one message, by its newest listed.
fn inbox_with_a_conversation() -> (MailStore, Vec<MessageId>, MessageId) {
    let store = fixture::demo();
    let listed = store.messages_in(Scope::AllMail).into_owned();
    let row = *listed.iter().find(|id| store.conversation_at(**id).len() > 1).expect("a conversation of several");
    (store, listed, row)
}

#[test]
fn a_conversation_lists_once_by_its_newest_message_in_place() {
    let (store, listed, row) = inbox_with_a_conversation();
    let rows = store.gather(&listed).rows().to_vec();
    assert!(rows.contains(&row));
    let thread = store.message(row).unwrap().thread;
    assert_eq!(rows.iter().filter(|id| store.message(**id).unwrap().thread == thread).count(), 1);
    let first = listed.iter().position(|id| store.message(*id).unwrap().thread == thread).unwrap();
    assert_eq!(listed[first], row, "the newest of it stands for it");
    let kept: Vec<_> = listed.iter().filter(|id| rows.contains(id)).copied().collect();
    assert_eq!(kept, rows, "in the list's order");
}

#[test]
fn a_row_stands_for_its_conversation_where_it_lies_and_gathers_it() {
    let (mut store, _, row) = inbox_with_a_conversation();
    let members = store.conversation_at(row);
    assert!(members.contains(&row) && members.len() > 1);
    let gathered = store.gathered(row).unwrap();
    assert_eq!(gathered.count, members.len());
    assert!(!gathered.senders.is_empty());

    // One of it thrown away no longer counts with the rest, and stands alone in Trash.
    let other = *members.iter().find(|id| **id != row).unwrap();
    store.apply(&MailIntent::one(Action::Trash, other), Timestamp::from_second(1).unwrap()).unwrap();
    assert!(!store.conversation_at(row).contains(&other));
    assert_eq!(store.conversation_at(other), [other], "Trash's row reaches only what is in Trash");
}

#[test]
fn the_person_is_me_among_those_who_wrote() {
    let store = fixture::demo();
    let listed = store.messages_in(Scope::AllMail).into_owned();
    let mine = listed.iter().find(|id| {
        let from = &store.message(**id).unwrap().from.email;
        store.accounts().iter().any(|account| account.can_send_from(from))
    });
    let row = *mine.expect("a message the person sent");
    assert!(store.gathered(row).unwrap().senders.iter().any(|name| name == ME));
}

/// The message of `store` whose Message-ID is `id`.
fn by_message_id(store: &MailStore, id: &str) -> MessageId {
    let all = store.messages_in(Scope::AllMail).into_owned();
    *all.iter().find(|m| store.message(**m).unwrap().message_id.as_deref() == Some(id)).expect(id)
}

#[test]
fn a_row_acts_on_what_the_list_shows_of_its_conversation_and_leaves_the_persons_replies_in_sent() {
    let store = fixture::demo();
    let reply = by_message_id(&store, "reader-r2-re1@ore.example");
    let newest = by_message_id(&store, "reader-r2-re2@ore.example");
    let first = by_message_id(&store, "reader-r2@ore.example");

    let inbox = store.gather(&store.messages_in(Scope::Mailbox(fixture::WORK_INBOX)));
    let row = *inbox.iter().find(|id| [newest, first].contains(id)).unwrap();
    assert_eq!(row, newest, "its newest in the Inbox stands for it");
    let stood = inbox.stood_for(&store, [row]);
    assert!(stood.contains(&newest) && !stood.contains(&reply), "the reply in Sent is not the Inbox's");
    assert_eq!(inbox.stood_for(&store, [reply]), stood, "opened from it, a message of it stands for the row");

    let everything = store.gather(&store.messages_in(Scope::AllMail));
    assert!(everything.stood_for(&store, [newest]).contains(&reply), "All Mail shows the reply too");
    assert!(store.conversation_at(row).contains(&reply), "the row still shows the whole conversation");

    let by_message = Gathering::by_message(store.messages_in(Scope::Mailbox(fixture::WORK_INBOX)).into_owned());
    assert_eq!(by_message.stood_for(&store, [row, row]), [row], "a message alone, once");
}
