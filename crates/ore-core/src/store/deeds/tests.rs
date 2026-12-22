use super::*;
use crate::store::sync::tests::{HOME, WORK, at, header, inbox, listed, named, store, upserts};
use crate::store::tests::saved;
use crate::{Flags, Header, MailboxRole};

/// A message of HOME's inbox, read, which came `seconds` in and answers `answers`.
fn come(store: &mut MailStore, remote: &str, seconds: i64, answers: &[&str]) -> MessageId {
    let new = Header {
        subject: "Notes".to_owned(),
        flags: Flags::SEEN,
        message_id: Some(message_id(remote)),
        references: answers.iter().copied().map(message_id).collect(),
        ..header(remote, &["INBOX"], seconds)
    };
    store.apply_changes(HOME, upserts(inbox(), vec![new])).unwrap();
    named(store, HOME, remote)
}

fn message_id(remote: &str) -> String {
    format!("<{remote}@example.com>")
}

fn role_of(store: &MailStore, message: MessageId) -> MailboxRole {
    store.mailbox(store.message(message).unwrap().mailboxes[0]).unwrap().role
}

/// The store as Ore opens it again.
fn reopened(store: &mut MailStore) -> MailStore {
    MailStore::restore(saved(&store.take_changes())).unwrap()
}

#[test]
fn what_was_done_to_a_conversation_is_done_to_what_comes_of_it_after_ore_opened_again() {
    let mut store = listed();
    let answer = come(&mut store, "answer", 20, &["notes"]);
    let deed = store.note_deed(answer, Action::Archive, at(30)).unwrap();
    let mut store = reopened(&mut store);
    assert_eq!(store.deeds().map(|(id, _)| id).collect::<Vec<_>>(), [deed]);
    assert!(store.take_changes().is_empty(), "as it was saved");

    let notes = come(&mut store, "notes", 10, &[]);
    let done = store.do_deeds([deed], &[notes], at(40));
    assert_eq!(role_of(&store, notes), MailboxRole::Archive);
    assert_eq!(done.len(), 1);
    let (by, undo) = &done[0];
    assert_eq!(*by, deed);
    store.undo(undo, at(41));
    assert_eq!(role_of(&store, notes), MailboxRole::Inbox, "with what takes it back");

    store.forget_deed(deed);
    assert_eq!(store.take_changes().deeds_over().collect::<Vec<_>>(), [deed]);
    let next = store.note_deed(answer, Action::Trash, at(50)).unwrap();
    assert!(next > deed, "its id names no other while Ore is open");
}

#[test]
fn moved_back_to_the_inbox_a_conversation_is_as_if_it_had_never_been_filed() {
    let until = at(100);
    let after = |done: &[Action]| {
        let mut store = store();
        let answer = come(&mut store, "answer", 20, &["notes"]);
        let deeds: Vec<DeedId> =
            done.iter().map(|action| store.note_deed(answer, action.clone(), at(30)).unwrap()).collect();
        let unread = Header { flags: Flags::empty(), ..header("notes", &["INBOX"], 10) };
        store.apply_changes(HOME, upserts(inbox(), vec![unread])).unwrap();
        let notes = named(&store, HOME, "notes");
        store.do_deeds(deeds, &[notes], at(50));
        (role_of(&store, notes), store.message(notes).unwrap().is_read())
    };
    let read = Action::MarkRead(true);
    assert_eq!(after(&[read.clone(), Action::Trash]), (MailboxRole::Trash, true));
    assert_eq!(after(&[read, Action::Snooze { until }, Action::MoveToInbox]), (MailboxRole::Inbox, true));
    assert_eq!(after(&[Action::Trash, Action::MoveToInbox, Action::Archive]), (MailboxRole::Archive, false));
    assert_eq!(after(&[Action::Snooze { until: at(50) }]), (MailboxRole::Inbox, false), "it is over");
}

/// Its message gone, a conversation is found by another of it, or by the name one went by where
/// moving it made it another to its server.
#[test]
fn a_conversation_whose_message_went_is_found_by_what_is_left_of_it() {
    let mut store = store();
    let (one, two) = (come(&mut store, "one", 10, &[]), come(&mut store, "two", 20, &["one"]));
    let deed = store.note_deed(two, Action::Archive, at(30)).unwrap();
    assert_eq!(store.done_to(deed), Some(two));
    store.apply(&MailIntent::one(Action::DeleteForever, two), at(31)).unwrap();
    assert_eq!(store.done_to(deed), Some(one));
    store.apply(&MailIntent::one(Action::DeleteForever, one), at(31)).unwrap();
    assert_eq!(store.done_to(deed), None);
}

#[test]
fn a_removed_accounts_deeds_go_with_it() {
    let mut store = store();
    let answer = come(&mut store, "answer", 20, &["notes"]);
    let deed = store.note_deed(answer, Action::Archive, at(30)).unwrap();
    store.take_changes();
    store.remove_account(WORK).unwrap();
    assert_eq!(store.take_changes().deeds_over().count(), 0);
    store.remove_account(HOME).unwrap();
    assert_eq!((store.deeds().count(), store.take_changes().deeds_over().collect::<Vec<_>>()), (0, vec![deed]));
}
