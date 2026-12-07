use ore_core::{Action, MailIntent, Scope};
use ore_feature_settings::Choice;

use super::said;
use crate::testing::{demo, rows};

#[test]
fn the_icon_counts_what_all_inboxes_counts_unread() {
    let mut app = demo();
    let unread = app.store.unread_count(Scope::AllInboxes);
    assert!(unread > 0, "the demo has unread mail in its inboxes");
    assert_eq!(app.unread_badge(), u32::try_from(unread).unwrap());

    let first = rows(&app)[0];
    let was_read = app.store.message(first).unwrap().is_read();
    app.perform(MailIntent::one(Action::MarkRead(!was_read), first));
    let now = app.store.unread_count(Scope::AllInboxes);
    assert_ne!(now, unread);
    assert_eq!(app.unread_badge(), u32::try_from(now).unwrap(), "it follows the mail as it is read");
}

#[test]
fn the_icon_counts_nothing_once_the_person_turns_it_off() {
    let mut app = demo();
    app.make_choice(Choice::UnreadBadge(false));
    assert_eq!(app.unread_badge(), 0);
    app.make_choice(Choice::UnreadBadge(true));
    assert!(app.unread_badge() > 0);
}

#[test]
fn a_screen_reader_says_how_many_are_unread() {
    assert_eq!(said(1), "1 unread message");
    assert_eq!(said(12), "12 unread messages");
}
