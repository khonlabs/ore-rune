use std::sync::mpsc;
use std::time::Duration;

use ore_core::{Action, Body, MailIntent, MessageId, Scope, fixture};
use ore_feature_message_list as message_list;
use rune::{Env, Runtime};

use super::*;
use crate::app::fake_web::FakeWeb;
use crate::shell;

/// The window as Ore runs it, its pictures on the web coming from `web`; woken through the
/// channel it returns.
fn window(web: Arc<FakeWeb>) -> (Runtime<App>, mpsc::Receiver<()>) {
    let mut rt = Runtime::new(App::with_web(web), shell::view, crate::SIZE, Env { system_dark: false, scale: 2.0 });
    rt.poll = Some(App::poll);
    let (wake, woken) = mpsc::channel();
    // Once a test is over, nobody listens.
    rt.state.setup(Arc::new(move || wake.send(()).unwrap_or(())));
    rt.frame(0.0);
    (rt, woken)
}

fn runtime() -> Runtime<App> {
    window(Arc::default()).0
}

/// Runs frames until everything the window asked for has come and is drawn.
fn settle(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>) {
    loop {
        rt.frame(1.0 / 60.0);
        if rt.state.is_settled() {
            rt.frame(1.0 / 60.0);
            return;
        }
        woken.recv_timeout(Duration::from_secs(10)).expect("finished work wakes the window");
    }
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter(|element| !element.exiting).filter_map(|element| element.text).collect()
}

fn role(rt: &Runtime<App>, key: &str) -> Option<&'static str> {
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key)).map(|element| element.role)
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

#[test]
fn an_opened_message_shows_its_page_and_the_picture_it_carries() {
    let (mut rt, woken) = window(Arc::default());
    let newest = rows(&rt.state)[0];
    rt.click(&format!("message-{}", newest.0));
    rt.frame(1.0 / 60.0);
    assert!(rt.find(&format!("reader-body-{}", newest.0)).is_some(), "read on the frame it opened");
    assert!(texts(&rt).iter().any(|text| text == "Composer"), "its table");

    let picture = format!("reader-picture-{}-0", newest.0);
    settle(&mut rt, &woken);
    assert_eq!(role(&rt, &picture), Some("img"));
    let (rect, _) = rt.presented(&picture).unwrap();
    assert_eq!((rect[2], rect[3]), (480.0, 200.0), "at the size its page gave it");
}

#[test]
fn a_link_in_a_message_opens_in_the_browser() {
    let mut rt = runtime();
    let newest = rows(&rt.state)[0];
    rt.click(&format!("message-{}", newest.0));
    rt.frame(1.0 / 60.0);
    rt.click("https://design.ore.example/reader/round-2");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.take_url_requests(), ["https://design.ore.example/reader/round-2"]);
    assert_eq!(rt.state.notice, None);
}

#[test]
fn pictures_on_the_web_load_once_the_person_allows_them() {
    let logo = "https://news.example/logo.svg";
    let web = Arc::new(FakeWeb::with(logo, br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"/>"#));
    let (mut rt, woken) = window(web.clone());
    let newest = rows(&rt.state)[0];
    let page = format!(r#"<p>News</p><img src="{logo}" width="40" height="20" alt="News logo">"#);
    rt.state.store.set_body(newest, Body { html: Some(page), ..Body::default() }).unwrap();
    rt.click(&format!("message-{}", newest.0));
    settle(&mut rt, &woken);
    assert!(texts(&rt).iter().any(|text| text == "News logo"), "its words stand in");
    assert!(web.asked().is_empty(), "nothing goes to the web before the person allows it");

    rt.click(&format!("reader-load-images-{}", newest.0));
    settle(&mut rt, &woken);
    assert_eq!(web.asked(), [logo]);
    assert_eq!(role(&rt, &format!("reader-picture-{}-0", newest.0)), Some("img"));
}
