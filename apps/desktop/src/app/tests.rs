use ore_core::{MailIntent, MessageId, fixture};
use rune::{Env, Runtime};

use super::*;
use crate::shell;

fn runtime() -> Runtime<App> {
    let mut rt = Runtime::new(App::new(), shell::view, crate::SIZE, Env { system_dark: false, scale: 2.0 });
    rt.frame(0.0);
    rt
}

#[test]
fn ore_opens_on_the_inbox_with_nothing_selected() {
    let app = App::new();
    assert_eq!(app.selection, Selection { mailbox: Some(fixture::INBOX), message: None });
}

#[test]
fn opening_an_unread_message_marks_it_read() {
    let mut app = App::new();
    app.open_message(MessageId(1));
    assert_eq!(app.selection.message, Some(MessageId(1)));
    assert!(app.store.message(MessageId(1)).unwrap().read);
}

#[test]
fn archiving_the_open_message_opens_the_one_below_it() {
    let mut app = App::new();
    app.open_message(MessageId(1));
    app.perform(MailIntent::Archive { message: MessageId(1) });
    assert_eq!(app.store.message(MessageId(1)).unwrap().mailbox, fixture::ARCHIVE);
    assert_eq!(app.selection, Selection { mailbox: Some(fixture::INBOX), message: Some(MessageId(2)) });
    assert!(app.store.message(MessageId(2)).unwrap().read);
}

#[test]
fn archiving_the_last_message_opens_the_one_above_it() {
    let mut app = App::new();
    let last = *app.store.messages_in(fixture::INBOX).last().unwrap();
    app.open_message(last);
    app.perform(MailIntent::Archive { message: last });
    let new_last = *app.store.messages_in(fixture::INBOX).last().unwrap();
    assert_eq!(app.selection.message, Some(new_last));
}

#[test]
fn archiving_inside_the_archive_keeps_the_message_open() {
    let mut app = App::new();
    app.open_message(MessageId(9));
    app.perform(MailIntent::Archive { message: MessageId(9) });
    assert_eq!(app.selection, Selection { mailbox: Some(fixture::ARCHIVE), message: Some(MessageId(9)) });
    assert_eq!(app.notice, None);
}

#[test]
fn a_failed_intent_leaves_a_notice_instead_of_changing_anything() {
    let mut app = App::new();
    app.perform(MailIntent::SetFlagged { message: MessageId(404), flagged: true });
    assert!(app.notice.as_deref().is_some_and(|n| n.contains("404")));
    app.dismiss_notice();
    assert_eq!(app.notice, None);
}

#[test]
fn clicking_a_row_opens_that_message_in_the_reader() {
    let mut rt = runtime();
    assert!(rt.find("reader-subject").is_none(), "nothing is open at launch");
    rt.click("message-2");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.selection.message, Some(MessageId(2)));
    assert!(rt.find("reader-subject").is_some());
    assert!(rt.find("reader-archive").is_some(), "the toolbar offers the message's actions");
}

#[test]
fn choosing_a_mailbox_in_the_sidebar_lists_its_messages() {
    let mut rt = runtime();
    rt.click(&format!("mailbox-{}", fixture::SENT.0));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.selection.mailbox, Some(fixture::SENT));
    assert!(rt.find("message-8").is_some());
    assert!(rt.find("message-1").is_none());
}
