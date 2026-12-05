use ore_core::{Action, MailIntent, MailStore, Scope, fixture};

use super::*;

/// What takes back `action` on the newest message of the demo's personal Inbox.
fn undo_of(store: &mut MailStore, action: Action) -> Undo {
    let newest = store.messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX))[0];
    store.apply(&MailIntent::one(action, newest)).unwrap()
}

#[test]
fn command_z_takes_back_the_newest_and_a_notice_its_own() {
    let mut store = fixture::demo();
    let (flag, read) = (undo_of(&mut store, Action::Flag(true)), undo_of(&mut store, Action::MarkRead(false)));
    let archive = undo_of(&mut store, Action::Archive);
    let mut history = History::default();
    let flagged = history.record(flag.clone());
    let unread = history.record(read.clone());
    let archived = history.record(archive);
    assert_eq!(history.latest(), Some(archived));

    assert_eq!(history.take(unread), Some(read));
    assert_eq!(history.take(unread), None, "taken back once");
    assert_eq!(history.latest(), Some(archived), "the newest is still the newest");
    assert!(history.take_latest().is_some_and(|(id, _)| id == archived));
    assert_eq!(history.take_latest(), Some((flagged, flag)));
    assert_eq!(history.take_latest(), None);
}

#[test]
fn the_oldest_change_is_let_go_past_the_hundredth() {
    let mut history = History::default();
    let first = history.record(Undo::default());
    let second = history.record(Undo::default());
    for _ in 2..History::KEPT {
        history.record(Undo::default());
    }
    assert!(history.take(first).is_some(), "a hundred are kept");
    history.record(Undo::default());
    history.record(Undo::default());
    assert_eq!(history.take(second), None);
}

#[test]
fn an_id_names_one_change_even_after_the_history_is_emptied() {
    let mut history = History::default();
    let before = history.record(Undo::default());
    history.clear();
    assert_eq!(history.latest(), None);
    let after = history.record(Undo::default());
    assert_ne!(before, after);
    assert_eq!(history.take(before), None);
}
