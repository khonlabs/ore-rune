use ore_core::{Action, MailIntent, MessageId, Scope, fixture};
use ore_feature_message_list as message_list;
use rune::{Env, Runtime};

use super::*;
use crate::shell;

fn runtime() -> Runtime<App> {
    let mut rt = Runtime::new(App::new(), shell::view, crate::SIZE, Env { system_dark: false, scale: 2.0 });
    rt.frame(0.0);
    rt
}

fn rows(app: &App) -> Vec<MessageId> {
    message_list::rows(app).to_vec()
}

/// An app with `scope` open and its first message read.
fn reading(scope: Scope) -> (App, MessageId) {
    let mut app = App::new();
    app.open_scope(scope);
    let first = rows(&app)[0];
    app.open_message(first);
    (app, first)
}

#[test]
fn ore_opens_on_all_inboxes_with_nothing_selected() {
    let app = App::new();
    assert_eq!(app.selection, Selection { scope: Scope::AllInboxes, message: None });
}

#[test]
fn opening_an_unread_message_marks_it_read() {
    let (app, first) = reading(Scope::AllInboxes);
    assert_eq!(app.selection.message, Some(first));
    assert!(app.store.message(first).unwrap().is_read());
}

#[test]
fn archiving_the_open_message_opens_the_one_below_it() {
    let (mut app, first) = reading(Scope::AllInboxes);
    let below = rows(&app)[1];
    app.perform(MailIntent::one(Action::Archive, first));
    assert!(!rows(&app).contains(&first));
    assert_eq!(app.selection, Selection { scope: Scope::AllInboxes, message: Some(below) });
    assert!(app.store.message(below).unwrap().is_read());
}

#[test]
fn archiving_the_last_message_opens_the_one_above_it() {
    let mut app = App::new();
    let ids = rows(&app);
    let (last, above) = (ids[ids.len() - 1], ids[ids.len() - 2]);
    app.open_message(last);
    app.perform(MailIntent::one(Action::Archive, last));
    assert_eq!(app.selection.message, Some(above));
}

#[test]
fn a_change_that_keeps_the_message_listed_keeps_it_open() {
    let (mut app, first) = reading(Scope::Mailbox(fixture::DESIGN));
    // Archiving takes the Inbox label off; the message stays under Design.
    app.perform(MailIntent::one(Action::Archive, first));
    assert_eq!(app.selection.message, Some(first));
    assert_eq!(app.notice, None);
}

#[test]
fn undo_brings_the_message_back_and_opens_it() {
    let (mut app, first) = reading(Scope::AllInboxes);
    app.perform(MailIntent::one(Action::Trash, first));
    assert!(!rows(&app).contains(&first));
    assert!(app.undo());
    assert_eq!(rows(&app)[0], first);
    assert_eq!(app.selection.message, Some(first));
    assert!(!app.undo(), "there is nothing left to take back");
}

#[test]
fn undo_takes_back_the_move_not_the_reading_that_followed() {
    let (mut app, first) = reading(Scope::AllInboxes);
    let below = rows(&app)[1];
    app.perform(MailIntent::one(Action::Archive, first));
    assert_eq!(app.selection.message, Some(below));
    assert!(app.undo());
    assert!(rows(&app).contains(&first));
    assert_eq!(app.selection.message, Some(first));
    assert!(app.store.message(below).unwrap().is_read(), "it was read, and stays read");
}

#[test]
fn a_failed_intent_leaves_a_notice_instead_of_changing_anything() {
    let mut app = App::new();
    let revision = app.store.revision();
    app.perform(MailIntent::one(Action::Flag(true), MessageId(404)));
    assert!(app.notice.as_deref().is_some_and(|n| n.contains("404")));
    assert_eq!(app.store.revision(), revision);
    app.dismiss_notice();
    assert_eq!(app.notice, None);
}

#[test]
fn clicking_a_row_opens_its_conversation_in_the_reader() {
    let mut rt = runtime();
    assert!(rt.find("reader-subject").is_none(), "nothing is open at launch");
    let first = rows(&rt.state)[0];
    rt.click(&format!("message-{}", first.0));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.selection.message, Some(first));
    assert!(rt.find("reader-subject").is_some());
    assert!(rt.find("reader-count").is_some(), "the newest inbox message answers two before it");
    assert!(rt.find("reader-archive").is_some(), "the toolbar offers the message's actions");
}

#[test]
fn choosing_a_mailbox_in_the_sidebar_lists_its_messages() {
    let mut rt = runtime();
    rt.click(&format!("mailbox-{}", fixture::PERSONAL_SENT.0));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.selection.scope, Scope::Mailbox(fixture::PERSONAL_SENT));
    let sent = rows(&rt.state);
    assert_eq!(sent.len(), 1);
    assert!(rt.find(&format!("message-{}", sent[0].0)).is_some());
}

#[test]
fn mail_in_trash_offers_to_come_back() {
    let mut rt = runtime();
    rt.click(&format!("mailbox-{}", fixture::PERSONAL_TRASH.0));
    rt.frame(1.0 / 60.0);
    let trashed = rows(&rt.state)[0];
    rt.click(&format!("message-{}", trashed.0));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("reader-archive").is_none());
    rt.click("reader-inbox");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.store.message(trashed).unwrap().is_filed_in(fixture::PERSONAL_INBOX));
}
