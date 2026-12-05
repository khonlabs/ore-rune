use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use ore_core::{
    Account, AccountId, Action, Address, Body, MailIntent, Mailbox, MailboxId, MailboxRole, MessageId, NewMessage,
    Provider, Scope, fixture,
};
use ore_feature_message_list as message_list;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::app::fake_web::FakeWeb;
use crate::shell;

/// Ore on the demo, its pictures on the web coming from nowhere.
fn demo() -> App {
    App::demo(Arc::new(FakeWeb::default()))
}

/// `app` in a window; woken through the channel it returns.
fn window(app: App) -> (Runtime<App>, mpsc::Receiver<()>) {
    let mut rt = Runtime::new(app, shell::view, crate::SIZE, Env { system_dark: false, scale: 2.0 });
    rt.poll = Some(App::poll);
    rt.on_key = Some(shell::on_key);
    let (wake, woken) = mpsc::channel();
    // Once a test is over, nobody listens.
    rt.state.setup(Arc::new(move || wake.send(()).unwrap_or(())));
    rt.frame(0.0);
    (rt, woken)
}

/// The demo in a window, its pictures on the web coming from `web`.
fn demo_window(web: Arc<FakeWeb>) -> (Runtime<App>, mpsc::Receiver<()>) {
    window(App::demo(web))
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

/// Clicks `key` and lets what that asked for come in.
fn click(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, key: &str) {
    rt.click(key);
    settle(rt, woken);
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
    let mut app = demo();
    app.open_scope(scope);
    let first = rows(&app)[0];
    app.open_message(first);
    (app, first)
}

#[test]
fn ore_opens_on_all_inboxes_with_nothing_selected() {
    let app = demo();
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
    let mut app = demo();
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
    let mut app = demo();
    let revision = app.store.revision();
    app.perform(MailIntent::one(Action::Flag(true), MessageId(404)));
    assert!(app.notice.as_deref().is_some_and(|n| n.contains("404")));
    assert_eq!(app.store.revision(), revision);
    app.dismiss_notice();
    assert_eq!(app.notice, None);
}

#[test]
fn clicking_a_row_opens_its_conversation_in_the_reader() {
    let (mut rt, woken) = demo_window(Arc::default());
    assert!(rt.find("reader-subject").is_none(), "nothing is open at launch");
    let first = rows(&rt.state)[0];
    click(&mut rt, &woken, &format!("message-{}", first.0));
    assert_eq!(rt.state.selection.message, Some(first));
    assert!(rt.find("reader-subject").is_some());
    assert!(rt.find("reader-count").is_some(), "the newest inbox message answers two before it");
    assert!(rt.find("reader-archive").is_some(), "the toolbar offers the message's actions");
}

#[test]
fn choosing_a_mailbox_in_the_sidebar_lists_its_messages() {
    let (mut rt, woken) = demo_window(Arc::default());
    click(&mut rt, &woken, &format!("mailbox-{}", fixture::PERSONAL_SENT.0));
    assert_eq!(rt.state.selection.scope, Scope::Mailbox(fixture::PERSONAL_SENT));
    let sent = rows(&rt.state);
    assert_eq!(sent.len(), 1);
    assert!(rt.find(&format!("message-{}", sent[0].0)).is_some());
}

#[test]
fn mail_in_trash_offers_to_come_back() {
    let (mut rt, woken) = demo_window(Arc::default());
    click(&mut rt, &woken, &format!("mailbox-{}", fixture::PERSONAL_TRASH.0));
    let trashed = rows(&rt.state)[0];
    click(&mut rt, &woken, &format!("message-{}", trashed.0));
    assert!(rt.find("reader-archive").is_none());
    click(&mut rt, &woken, "reader-inbox");
    assert!(rt.state.store.message(trashed).unwrap().is_filed_in(fixture::PERSONAL_INBOX));
}

#[test]
fn an_opened_message_shows_its_page_and_the_picture_it_carries() {
    let (mut rt, woken) = demo_window(Arc::default());
    let newest = rows(&rt.state)[0];
    click(&mut rt, &woken, &format!("message-{}", newest.0));
    assert!(rt.find(&format!("reader-body-{}", newest.0)).is_some(), "read from the disk");
    assert!(texts(&rt).iter().any(|text| text == "Composer"), "its table");

    let picture = format!("reader-picture-{}-0", newest.0);
    assert_eq!(role(&rt, &picture), Some("img"));
    let (rect, _) = rt.presented(&picture).unwrap();
    assert_eq!((rect[2], rect[3]), (480.0, 200.0), "at the size its page gave it");
}

#[test]
fn a_link_in_a_message_opens_in_the_browser() {
    let (mut rt, woken) = demo_window(Arc::default());
    let newest = rows(&rt.state)[0];
    click(&mut rt, &woken, &format!("message-{}", newest.0));
    rt.click("https://design.ore.example/reader/round-2");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.take_url_requests(), ["https://design.ore.example/reader/round-2"]);
    assert_eq!(rt.state.notice, None);
}

#[test]
fn pictures_on_the_web_load_once_the_person_allows_them() {
    let logo = "https://news.example/logo.svg";
    let web = Arc::new(FakeWeb::with(logo, br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"/>"#));
    let (mut rt, woken) = demo_window(web.clone());
    let newest = rows(&rt.state)[0];
    let page = format!(r#"<p>News</p><img src="{logo}" width="40" height="20" alt="News logo">"#);
    rt.state.store.set_body(newest, Body { html: Some(page), ..Body::default() }).unwrap();
    click(&mut rt, &woken, &format!("message-{}", newest.0));
    assert!(texts(&rt).iter().any(|text| text == "News logo"), "its words stand in");
    assert!(web.asked().is_empty(), "nothing goes to the web before the person allows it");

    rt.click(&format!("reader-load-images-{}", newest.0));
    settle(&mut rt, &woken);
    assert_eq!(web.asked(), [logo]);
    assert_eq!(role(&rt, &format!("reader-picture-{}-0", newest.0)), Some("img"));
}

// Search.

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
}

/// ⌘ on a Mac, Ctrl elsewhere.
fn command() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

/// Whether what is typed goes into a text field.
fn typing(rt: &mut Runtime<App>) -> bool {
    let mut focused = false;
    rt.update(|_, tx| focused = tx.text_focused());
    focused
}

fn titled(app: &App, subject: &str) -> MessageId {
    let all = app.store.messages_in(Scope::AllMail);
    all.iter().copied().find(|m| app.store.message(*m).is_some_and(|m| m.subject == subject)).expect(subject)
}

/// Searches for `words` as the person does, ⌘F and typing them, and lets the results come in.
fn search(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, words: &str) {
    press(rt, Key::Command('f'), command());
    press(rt, Key::Text(words.to_owned()), Mods::default());
    settle(rt, woken);
}

#[test]
fn command_f_finds_the_words_in_the_text_of_the_mail_on_disk() {
    let (mut rt, woken) = demo_window(Arc::default());
    settle(&mut rt, &woken);
    press(&mut rt, Key::Command('f'), command());
    assert!(typing(&mut rt), "⌘F puts the cursor in the search field");
    press(&mut rt, Key::Text("providers".to_owned()), Mods::default());
    settle(&mut rt, &woken);

    assert_eq!(message_list::title(&rt.state), "Search");
    let found = rows(&rt.state);
    assert!(found.contains(&titled(&rt.state, "Notes from the sync")), "found in its body alone");
    assert!(found.contains(&titled(&rt.state, "Rune migration plan")), "in all the mail, sent too");
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t.starts_with('…') && t.contains("Providers return raw")), "{shown:?}");
}

#[test]
fn return_goes_to_the_results_and_the_arrows_move_through_them() {
    let (mut rt, woken) = demo_window(Arc::default());
    search(&mut rt, &woken, "providers");
    let found = rows(&rt.state);
    press(&mut rt, Key::Enter, Mods::default());
    settle(&mut rt, &woken);
    assert_eq!(rt.state.selection.message, Some(found[0]));
    assert!(!typing(&mut rt));
    assert!(rt.find("reader-subject").is_some());

    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(rt.state.selection.message, Some(found[1]));
}

#[test]
fn choosing_a_mailbox_in_the_sidebar_ends_the_search() {
    let (mut rt, woken) = demo_window(Arc::default());
    search(&mut rt, &woken, "providers");
    assert!(texts(&rt).iter().any(|t| t == "providers"), "the field holds the words");
    click(&mut rt, &woken, &format!("mailbox-{}", fixture::PERSONAL_SENT.0));
    let sent = Scope::Mailbox(fixture::PERSONAL_SENT);
    assert_eq!(message_list::title(&rt.state), rt.state.store.title(sent));
    assert_eq!(rows(&rt.state), *rt.state.store.messages_in(sent));
    assert!(!texts(&rt).iter().any(|t| t == "providers"), "the field is empty");
}

#[test]
fn every_scene_settles() {
    for (_, scene) in SCENES {
        let mut app = demo();
        scene(&mut app);
        let (mut rt, woken) = window(app);
        settle(&mut rt, &woken);
    }
}

// The mail on disk.

const HOME: AccountId = AccountId(1);
const INBOX: MailboxId = MailboxId(1);

/// Ore on the file at `path`, in a window, once its mail is open.
fn on_file(path: &Path) -> (Runtime<App>, mpsc::Receiver<()>) {
    let (mut rt, woken) = window(App::on_file(path.to_owned(), Arc::new(FakeWeb::default())));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.mail, Mail::Open);
    (rt, woken)
}

/// An account with an inbox and one message in it, `Lunch`, with its body.
fn add_mail(app: &mut App) -> MessageId {
    let inbox = Mailbox::new(INBOX, HOME, MailboxRole::Inbox, "INBOX");
    app.store.add_account(Account::new(HOME, Provider::Imap, "me@home.example", "Me"), vec![inbox]).unwrap();
    let lunch = NewMessage {
        account: HOME,
        mailboxes: vec![INBOX],
        from: Address::new("Ploy", "ploy@example.com"),
        subject: "Lunch".to_owned(),
        ..NewMessage::default()
    };
    let message = app.store.ingest(lunch).unwrap();
    app.store.set_body(message, Body::text("Noon?")).unwrap();
    message
}

#[test]
fn while_the_mail_opens_nothing_says_the_mailboxes_are_empty() {
    let folder = tempfile::tempdir().unwrap();
    // No polling: the window stays as it is until the mail has opened.
    let mut rt = Runtime::new(
        App::on_file(folder.path().join("Mail.sqlite"), Arc::new(FakeWeb::default())),
        shell::view,
        crate::SIZE,
        Env { system_dark: false, scale: 2.0 },
    );
    rt.frame(0.0);
    assert!(rt.find("mail-opening").is_some());
    assert!(rt.find("list-reader").is_none());
    assert!(!rt.state.is_settled());
}

#[test]
fn changes_are_written_while_ore_runs() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut rt, woken) = on_file(&path);
    let message = add_mail(&mut rt.state);
    // The disk does its jobs in order: once the body asked for after the save shows, the save
    // is written.
    click(&mut rt, &woken, &format!("message-{}", message.0));
    assert!(texts(&rt).iter().any(|text| text == "Noon?"));

    // Another connection to the same file sees them, with Ore still running.
    let (mut again, woken_again) = on_file(&path);
    assert_eq!(again.state.store.message(message), rt.state.store.message(message));
    click(&mut again, &woken_again, &format!("message-{}", message.0));
    assert!(texts(&again).iter().any(|text| text == "Noon?"), "its body too");
}

#[test]
fn closing_writes_what_is_left_and_the_next_run_finds_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut rt, _) = on_file(&path);
    let message = add_mail(&mut rt.state);
    rt.state.perform(MailIntent::one(Action::Flag(true), message));
    // Changed and closed within one frame: closing writes it.
    rt.update(|app, tx| app.close(tx));

    let (next, _) = on_file(&path);
    assert!(next.state.store.message(message).is_some_and(|m| m.is_flagged()));
    assert_eq!(rows(&next.state), [message]);
}

#[test]
fn mail_that_cant_be_opened_says_why_and_is_left_alone() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    std::fs::write(&path, b"Not a database: someone's notes.").unwrap();
    let (mut rt, woken) = window(App::on_file(path.clone(), Arc::new(FakeWeb::default())));
    settle(&mut rt, &woken);

    let Mail::Unopened(unopened) = &rt.state.mail else { panic!("the file can't be opened") };
    assert_eq!(unopened.path, path);
    assert!(unopened.why.contains("Mail.sqlite") && unopened.why.ends_with("Ore left the file as it was."));
    assert_eq!(role(&rt, "mail-failed"), Some("alert"));
    assert!(texts(&rt).iter().any(|text| text == "Your mail couldn’t be opened"));
    assert_eq!(std::fs::read(&path).unwrap(), b"Not a database: someone's notes.");
}

/// Ore on a file at `path` that isn't a database, showing why it can't be opened.
fn on_unreadable_file(path: &Path) -> (Runtime<App>, mpsc::Receiver<()>) {
    std::fs::write(path, b"Not a database: someone's notes.").unwrap();
    let (mut rt, woken) = window(App::on_file(path.to_owned(), Arc::new(FakeWeb::default())));
    settle(&mut rt, &woken);
    assert!(matches!(rt.state.mail, Mail::Unopened(_)));
    (rt, woken)
}

#[test]
fn the_file_that_cant_be_opened_is_shown_in_the_file_manager() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut rt, woken) = on_unreadable_file(&path);

    click(&mut rt, &woken, "mail-show-file");
    assert_eq!(rt.take_path_requests(), [rune::PathRequest { path, action: rune::PathAction::Reveal }]);
}

#[test]
fn trying_again_opens_the_file_once_it_can_be() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut rt, woken) = on_unreadable_file(&path);

    // Whatever was wrong with it is put right, here by the demo's mail in its place.
    std::fs::remove_file(&path).unwrap();
    let mut demo = fixture::demo();
    ore_store::Database::open(&path).unwrap().save(&demo.take_changes()).unwrap();

    click(&mut rt, &woken, "mail-try-again");
    assert_eq!(rt.state.mail, Mail::Open);
    assert_eq!(rt.state.store.accounts(), demo.accounts());
}

#[test]
fn starting_over_sets_the_file_aside_only_once_the_person_confirms() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut rt, woken) = on_unreadable_file(&path);

    click(&mut rt, &woken, "mail-start-over");
    assert!(matches!(rt.state.mail, Mail::ConfirmingStartOver(_)));
    assert!(texts(&rt).iter().any(|text| text == "Set your mail aside and start over?"));
    click(&mut rt, &woken, "mail-start-over-cancel");
    assert!(matches!(rt.state.mail, Mail::Unopened(_)), "kept");
    assert_eq!(std::fs::read(&path).unwrap(), b"Not a database: someone's notes.");

    click(&mut rt, &woken, "mail-start-over");
    click(&mut rt, &woken, "mail-start-over-confirm");
    assert_eq!(rt.state.mail, Mail::Open);
    assert!(rt.state.store.accounts().is_empty(), "a new file, with no mail");

    let backups: Vec<_> =
        std::fs::read_dir(folder.path().join("Backups")).unwrap().map(|e| e.unwrap().path()).collect();
    let [backup] = backups.as_slice() else { panic!("one backup: {backups:?}") };
    assert!(backup.file_name().unwrap().to_string_lossy().starts_with("Mail "), "{backup:?}");
    assert_eq!(std::fs::read(backup.join("Mail.sqlite")).unwrap(), b"Not a database: someone's notes.");
}
