use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use ore_core::chat::ConversationView;
use ore_core::document::RemoteContent;
use ore_core::selection::Event;
use ore_core::{
    Account, AccountId, Action, Address, Body, MailIntent, Mailbox, MailboxId, MailboxRole, MessageId, NewMessage,
    Provider, Scope, fixture,
};
use ore_feature_message_list as message_list;
use ore_feature_reader as reader;
use ore_feature_settings::Removal;
use rune::prefs::Prefs;
use rune::{Env, Key, Mods, Runtime};

use super::*;
use crate::app::fake_web::FakeWeb;
use crate::shell;
use crate::testing::{
    click, command, demo, demo_window, press, reading, right_click, rows, settle, shows, texts, told, typing, window,
};

fn role(rt: &Runtime<App>, key: &str) -> Option<&'static str> {
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key)).map(|element| element.role)
}

#[test]
fn ore_opens_on_all_inboxes_with_nothing_selected() {
    let app = demo();
    assert_eq!((app.scope, &app.selection), (Scope::AllInboxes, &Selection::None));
}

#[test]
fn a_scene_that_asks_for_the_demo_account_opens_on_a_demo_that_has_it() {
    let mut app = demo();
    app.add_demo_account();
    let accounts = app.store.accounts().len();
    let (_, calendar) = SCENES.iter().find(|(name, _)| *name == "calendar-week").expect("a scene of the calendar");
    calendar(&mut app);
    assert_eq!(app.store.accounts().len(), accounts);
}

#[test]
fn opening_an_unread_message_marks_it_read() {
    let (app, first) = reading(Scope::AllInboxes);
    assert_eq!(app.selection.open(), Some(first));
    assert!(app.store.message(first).unwrap().is_read());
}

#[test]
fn archiving_the_open_message_opens_the_one_below_it() {
    let (mut app, first) = reading(Scope::AllInboxes);
    let below = rows(&app)[1];
    app.perform(MailIntent::new(Action::Archive, message_list::stood_for(&app, [first])));
    assert!(!rows(&app).contains(&first));
    assert_eq!(app.selection, Selection::One(below));
    assert!(app.store.message(below).unwrap().is_read());
}

#[test]
fn archiving_the_last_message_opens_the_one_above_it() {
    let mut app = demo();
    let ids = rows(&app);
    let (last, above) = (ids[ids.len() - 1], ids[ids.len() - 2]);
    app.open_message(last);
    app.perform(MailIntent::one(Action::Archive, last));
    assert_eq!(app.selection.open(), Some(above));
}

#[test]
fn a_change_that_keeps_the_message_listed_keeps_it_open() {
    let (mut app, first) = reading(Scope::Mailbox(fixture::DESIGN));
    // Archiving takes the Inbox label off; the message stays under Design.
    app.perform(MailIntent::one(Action::Archive, first));
    assert_eq!(app.selection.open(), Some(first));
}

#[test]
fn undo_brings_the_message_back_and_opens_it() {
    let (mut app, first) = reading(Scope::AllInboxes);
    app.perform(MailIntent::one(Action::Trash, first));
    assert!(!rows(&app).contains(&first));
    assert!(app.undo(0.0));
    assert_eq!(rows(&app)[0], first);
    assert_eq!(app.selection.open(), Some(first));
    assert!(!app.undo(0.0), "there is nothing left to take back");
}

#[test]
fn undo_takes_back_the_move_not_the_reading_that_followed() {
    let (mut app, first) = reading(Scope::AllInboxes);
    let below = rows(&app)[1];
    app.perform(MailIntent::new(Action::Archive, message_list::stood_for(&app, [first])));
    assert_eq!(app.selection.open(), Some(below));
    assert!(app.undo(0.0));
    assert!(rows(&app).contains(&first));
    assert_eq!(app.selection.open(), Some(first));
    assert!(app.store.message(below).unwrap().is_read(), "it was read, and stays read");
}

#[test]
fn several_chosen_are_not_read_and_leave_together_opening_nothing_in_their_place() {
    let mut app = demo();
    let ids = rows(&app);
    let unread: Vec<MessageId> = ids.iter().copied().filter(|id| !app.store.message(*id).unwrap().is_read()).collect();
    assert!(unread.len() >= 2, "the demo has unread mail in its inboxes");
    let is_read = |app: &App, id: MessageId| app.store.message(id).unwrap().is_read();
    app.choose(Event::Toggle(unread[0]));
    assert!(is_read(&app, unread[0]), "one alone opens, and is read");
    app.choose(Event::Toggle(unread[1]));
    assert_eq!(app.selection.len(), 2);
    assert!(!is_read(&app, unread[1]), "choosing another isn't reading it");

    let last = ids.iter().rposition(|id| unread[..2].contains(id)).unwrap();
    let below = ids.get(last + 1).copied().unwrap_or(ids[last - 1]);
    app.perform(MailIntent::new(Action::Archive, message_list::stood_for(&app, unread[..2].iter().copied())));
    assert_eq!(app.selection, Selection::Closed(below), "the list keeps its place at the row below them");

    assert!(app.undo(0.0));
    let mut chosen: Vec<MessageId> = app.selection.messages().collect();
    chosen.sort_unstable();
    let mut expected = unread[..2].to_vec();
    expected.sort_unstable();
    assert_eq!(chosen, expected, "undo chooses them again");
    assert!(!is_read(&app, unread[1]), "as they were");
}

/// The demo's inboxes searched for unread mail, the second of what that finds opened, and what it
/// found: read by being opened, the open one is no longer among the rows.
fn found_unread() -> (App, Vec<MessageId>) {
    let mut app = demo();
    message_list::search_for(&mut app, "is:unread");
    let found = rows(&app);
    assert!(found.len() >= 3, "the demo has unread mail in its inboxes");
    app.open_message(found[1]);
    assert!(!rows(&app).contains(&found[1]), "read, so it isn't found any more");
    (app, found)
}

#[test]
fn a_message_the_list_no_longer_shows_stays_open_as_the_person_marks_it() {
    let (mut app, found) = found_unread();
    for action in [Action::Flag(true), Action::MarkImportant(true), Action::Flag(false)] {
        app.perform_on_rows(MailIntent::one(action.clone(), found[1]));
        assert_eq!(app.selection, Selection::One(found[1]), "{action:?}");
    }
    // Another row's own button is about that row alone.
    app.perform_on_rows(MailIntent::one(Action::Archive, found[0]));
    assert_eq!(app.selection, Selection::One(found[1]));
    assert!(!app.store.message(found[2]).unwrap().is_read());
}

#[test]
fn the_arrows_and_filing_go_on_from_where_the_row_of_the_open_message_was() {
    /// What the person does with the message open.
    type Press = fn(&mut App, MessageId);
    let steps: [(&str, Press, usize); 3] = [
        ("↓", |app, _| assert!(message_list::step(app, 1)), 2),
        ("↑", |app, _| assert!(message_list::step(app, -1)), 0),
        ("e", |app, open| app.perform_on_rows(MailIntent::one(Action::Archive, open)), 2),
    ];
    for (key, press, expected) in steps {
        let (mut app, found) = found_unread();
        press(&mut app, found[1]);
        assert_eq!(app.selection, Selection::One(found[expected]), "{key}");
    }
}

#[test]
fn what_the_reader_asks_about_the_open_message_ends_when_another_opens() {
    let (mut app, first) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    app.perform(MailIntent::one(Action::Archive, first));
    assert!(reader::ask(&mut app, reader::Command::MoveTo));
    // ⌘Z, say, brings the archived message back and opens it.
    assert!(app.undo(0.0));
    assert_eq!(app.selection.open(), Some(first));
    assert!(!app.reader.is_asking(), "the menu was about the other message");
}

#[test]
fn a_failed_intent_says_why_until_the_person_closes_it_and_changes_nothing() {
    let (mut rt, woken) = demo_window(Arc::default());
    let revision = rt.state.store.revision();
    rt.update(|app, _| app.perform(MailIntent::one(Action::Flag(true), MessageId(404))));
    rt.frame(1.0 / 60.0);
    let [(id, why)] = &told(&rt)[..] else { panic!("one notice: {:?}", told(&rt)) };
    assert!(why.contains("404"), "{why}");
    assert_eq!(role(&rt, &format!("notice-{id}")), Some("alert"));
    assert_eq!(rt.state.store.revision(), revision);

    rt.frame(600.0);
    assert_eq!(told(&rt).len(), 1, "it waits for the person");
    click(&mut rt, &woken, &format!("notice-{id}-close"));
    assert!(told(&rt).is_empty());
    assert!(rt.find(&format!("notice-{id}")).is_none());
}

#[test]
fn clicking_a_row_opens_its_conversation_in_the_reader() {
    let (mut rt, woken) = demo_window(Arc::default());
    assert!(rt.find("reader-subject").is_none(), "nothing is open at launch");
    let first = rows(&rt.state)[0];
    click(&mut rt, &woken, &format!("message-{}", first.0));
    assert_eq!(rt.state.selection.open(), Some(first));
    assert!(rt.find("reader-subject").is_some());
    assert!(rt.find("reader-count").is_some(), "the newest inbox message answers two before it");
    assert!(rt.find("reader-archive").is_some(), "the toolbar offers the message's actions");
}

#[test]
fn choosing_a_mailbox_in_the_sidebar_lists_its_messages() {
    let (mut rt, woken) = demo_window(Arc::default());
    click(&mut rt, &woken, &format!("mailbox-{}", fixture::PERSONAL_SENT.0));
    assert_eq!(rt.state.scope, Scope::Mailbox(fixture::PERSONAL_SENT));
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
    let link = "https://design.ore.example/reader/round-2";
    // At the end of the message, below the fold: scrolled to first, as the person would, once the
    // reader has come in beside the list.
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let ([x, y, w, h], _) = rt.presented(&format!("reader-{}", newest.0)).unwrap();
    rt.wheel(x + w / 2.0, y + h / 2.0, -h);
    rt.frame(1.0);
    rt.click(link);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.take_url_requests(), ["https://design.ore.example/reader/round-2"]);
    assert!(told(&rt).is_empty());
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

#[test]
fn pictures_on_the_web_load_unasked_once_the_person_chooses_so_in_settings() {
    let logo = "https://news.example/logo.svg";
    let web = Arc::new(FakeWeb::with(logo, br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"/>"#));
    let (mut rt, woken) = demo_window(web.clone());
    rt.update(|app, _| app.make_choice(Choice::RemoteContent(RemoteContent::Load)));
    let newest = rows(&rt.state)[0];
    let page = format!(r#"<p>News</p><img src="{logo}" width="40" height="20" alt="News logo">"#);
    rt.state.store.set_body(newest, Body { html: Some(page), ..Body::default() }).unwrap();
    click(&mut rt, &woken, &format!("message-{}", newest.0));
    settle(&mut rt, &woken);
    assert_eq!(web.asked(), [logo]);
    assert!(rt.find(&format!("reader-load-images-{}", newest.0)).is_none(), "nothing to ask");
    assert_eq!(role(&rt, &format!("reader-picture-{}-0", newest.0)), Some("img"));
}

// Search.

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
    assert_eq!(rt.state.selection.open(), Some(found[0]));
    assert!(!typing(&mut rt));
    assert!(rt.find("reader-subject").is_some());

    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(rt.state.selection.open(), Some(found[1]));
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
    let (mut rt, woken) = window(App::on_file(path.to_owned(), Outside::memory(Arc::new(FakeWeb::default()), None)));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.mail, Mail::Open);
    (rt, woken)
}

/// An account with an inbox and one message in it, `Lunch`, with its body.
fn add_mail(app: &mut App) -> MessageId {
    let inbox = Mailbox::new(INBOX, HOME, MailboxRole::Inbox, "INBOX");
    app.store
        .add_account(
            Account::new(HOME, Provider::Imap(ore_core::fixture::servers()), "me@home.example", "Me"),
            vec![inbox],
        )
        .unwrap();
    let lunch = NewMessage {
        account: HOME,
        mailboxes: vec![INBOX],
        from: Address::new("Ploy", "ploy@example.com").into(),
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
        App::on_file(folder.path().join("Mail.sqlite"), Outside::memory(Arc::new(FakeWeb::default()), None)),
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
fn a_rows_context_menu_acts_on_it_without_choosing_or_reading_it() {
    let (app, open) = reading(Scope::AllInboxes);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let is_read = |rt: &Runtime<App>, id: MessageId| rt.state.store.message(id).unwrap().is_read();
    let unread = rows(&rt.state).into_iter().find(|id| !is_read(&rt, *id)).expect("the demo has unread mail");
    let row = format!("message-{}", unread.0);

    right_click(&mut rt, &woken, &row);
    assert!(rt.find("reader-menu-menu").is_some());
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.find("reader-menu-menu").is_none());
    assert!(!is_read(&rt, unread), "its menu doesn't read it");
    assert_eq!(rt.state.selection, Selection::One(open), "or choose it");
    assert!(!typing(&mut rt), "the keys are the window's again, not the search field's");

    let filed = |rt: &Runtime<App>| rt.state.store.message(unread).unwrap().mailboxes.clone();
    let inbox = filed(&rt);
    right_click(&mut rt, &woken, &row);
    click(&mut rt, &woken, "reader-menu-archive");
    assert_ne!(filed(&rt), inbox, "archived");
    assert_eq!(rt.state.selection, Selection::One(open));
    press(&mut rt, Key::Command('z'), command());
    assert_eq!(filed(&rt), inbox, "⌘Z takes it back");
}

#[test]
fn a_mailto_link_that_launched_ore_is_written_once_its_mail_has_opened() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut rt, _) = on_file(&path);
    add_mail(&mut rt.state);
    rt.update(|app, tx| app.close(tx));

    // The system hands Ore the link before its mail has opened.
    let mut app = App::on_file(path, Outside::memory(Arc::new(FakeWeb::default()), None));
    assert!(app.write_to("mailto:ploy@example.com?subject=Lunch%20plans"));
    assert!(matches!(app.mail, Mail::Opening(_)));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_some());
    assert!(shows(&rt, "Lunch plans"));
}

#[test]
fn a_mailto_link_with_no_account_to_write_from_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = App::on_file(folder.path().join("Mail.sqlite"), Outside::memory(Arc::new(FakeWeb::default()), None));
    assert!(app.write_to("mailto:ploy@example.com"));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_none());
    assert!(shows(&rt, "Add an account first, then open the email link again."));
}

#[test]
fn a_mailto_link_while_the_mail_cant_be_opened_says_so() {
    let (mut rt, woken) = window(App::demo(Arc::new(FakeWeb::default()), None));
    rt.update(|app, _| {
        app.mail =
            Mail::Unopened(Unopened { path: PathBuf::from("/home/me/Ore/Mail.sqlite"), why: "Damaged.".to_owned() });
        app.settings.open();
    });
    rt.update(|app, tx| app.open_url("mailto:ploy@example.com", tx));
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_none());
    assert!(!rt.state.settings.is_open(), "what it says doesn't sit behind Settings");
    assert!(shows(&rt, "Ore can’t open its mail right now, so the email link couldn’t be opened."));
}

#[test]
fn how_the_sidebar_was_arranged_is_there_when_ore_opens_again() {
    let folder = tempfile::tempdir().unwrap();
    let (mail, prefs) = (folder.path().join("Mail.sqlite"), folder.path().join("prefs.json"));
    let open = || {
        App::on_file(
            mail.clone(),
            Outside { prefs: Prefs::at(&prefs), ..Outside::memory(Arc::new(FakeWeb::default()), None) },
        )
    };
    let (mut rt, woken) = window(open());
    settle(&mut rt, &woken);
    rt.update(|app, _| {
        add_mail(app);
    });
    settle(&mut rt, &woken);
    let inbox = ore_feature_sidebar::row_key(Scope::Mailbox(INBOX));
    assert!(rt.find(&inbox).is_some());

    // The account's header closes it.
    let header = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("section-header") && e.label.as_deref() == Some("me@home.example"));
    let [x, y, w, h] = header.expect("the account's header").rect;
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    settle(&mut rt, &woken);
    assert!(rt.find(&inbox).is_none());
    rt.update(|app, tx| app.close(tx));

    let (mut next, woken) = window(open());
    settle(&mut next, &woken);
    assert!(next.state.arrangement.is_closed(HOME));
    assert!(next.find(&inbox).is_none(), "it opens closed");
}

#[test]
fn the_choices_made_in_settings_and_the_text_size_are_there_when_ore_opens_again() {
    let folder = tempfile::tempdir().unwrap();
    let (mail, prefs) = (folder.path().join("Mail.sqlite"), folder.path().join("prefs.json"));
    let open = || {
        App::on_file(
            mail.clone(),
            Outside { prefs: Prefs::at(&prefs), ..Outside::memory(Arc::new(FakeWeb::default()), None) },
        )
    };
    let (mut rt, woken) = window(open());
    settle(&mut rt, &woken);
    assert_eq!(rt.state.choices, Choices::DEFAULT);
    rt.update(|app, _| {
        app.make_choice(Choice::Appearance(Appearance::Dark));
        app.make_choice(Choice::UndoSend(Duration::ZERO));
        assert!(app.scale_text(TextScale::nearest(175)));
    });
    rt.update(|app, tx| app.close(tx));

    let (mut next, woken) = window(open());
    settle(&mut next, &woken);
    let expected = Choices { appearance: Appearance::Dark, undo_send: Duration::ZERO, ..Choices::DEFAULT };
    assert_eq!(next.state.choices, expected);
    assert_eq!(next.state.text_scale.percent(), 175);
}

#[test]
fn the_chat_chosen_over_a_conversation_is_how_ore_reads_after_it_opens_again() {
    let folder = tempfile::tempdir().unwrap();
    let (mail, prefs) = (folder.path().join("Mail.sqlite"), folder.path().join("prefs.json"));
    let open = || {
        App::on_file(
            mail.clone(),
            Outside { prefs: Prefs::at(&prefs), ..Outside::memory(Arc::new(FakeWeb::default()), None) },
        )
    };
    let (mut rt, woken) = window(open());
    settle(&mut rt, &woken);
    rt.update(|app, _| ore_feature_reader::ReaderHost::choose_conversation_view(app, ConversationView::Chat));
    assert_eq!(rt.state.choices.conversation_view, ConversationView::Chat);
    rt.update(|app, tx| app.close(tx));

    let (mut next, woken) = window(open());
    settle(&mut next, &woken);
    assert_eq!(next.state.choices.conversation_view, ConversationView::Chat);
}

#[test]
fn copy_as_markdown_puts_the_whole_conversation_on_the_clipboard_once_its_bodies_are_read() {
    let (mut rt, woken) = demo_window(Arc::default());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let first = rows(&rt.state)[0];
    click(&mut rt, &woken, &format!("message-{}", first.0));
    click(&mut rt, &woken, "reader-more");
    click(&mut rt, &woken, "reader-copy-markdown");
    for _ in 0..20 {
        if clipboard.text().is_some() {
            break;
        }
        settle(&mut rt, &woken);
    }
    let copied = clipboard.text().expect("the transcript is copied").to_string();
    let conversation = rt.state.store.conversation(first);
    assert!(conversation.len() > 1);
    for id in conversation {
        let name = rt.state.store.message(id).unwrap().from.display_name().to_owned();
        assert!(copied.contains(&format!("**{name}**")), "{name} in {copied}");
    }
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

    let kept = rt.state.store.message(message).cloned();
    // Cut off before it closes, which would write what is left: the next run finds them.
    drop(rt);
    let (mut again, woken_again) = on_file(&path);
    assert_eq!(again.state.store.message(message), kept.as_ref());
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
fn an_account_removed_is_gone_when_ore_opens_again() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut rt, woken) = on_file(&path);
    let message = add_mail(&mut rt.state);
    settle(&mut rt, &woken);
    rt.update(|app, tx| app.remove_account(HOME, Removal::Here, tx.clock()));
    rt.update(|app, tx| app.close(tx));

    let (next, _) = on_file(&path);
    assert!(next.state.store.accounts().is_empty());
    assert!(next.state.store.message(message).is_none());
}

#[test]
fn mail_that_cant_be_opened_says_why_and_is_left_alone() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    std::fs::write(&path, b"Not a database: someone's notes.").unwrap();
    let (mut rt, woken) = window(App::on_file(path.clone(), Outside::memory(Arc::new(FakeWeb::default()), None)));
    settle(&mut rt, &woken);

    let Mail::Unopened(unopened) = &rt.state.mail else { panic!("the file can't be opened") };
    assert_eq!(unopened.path, path);
    assert!(unopened.why.contains("Mail.sqlite") && unopened.why.ends_with("Ore left the file as it was."));
    assert_eq!(role(&rt, "mail-failed"), Some("alert"));
    assert!(texts(&rt).iter().any(|text| text == "Your mail couldn’t be opened"));
    assert_eq!(std::fs::read(&path).unwrap(), b"Not a database: someone's notes.");
}

#[test]
fn a_second_ore_on_the_same_mail_says_so_and_opens_it_once_the_first_is_closed() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut first, _woken) = on_file(&path);
    let message = add_mail(&mut first.state);

    let (mut second, woken) = window(App::on_file(path.clone(), Outside::memory(Arc::new(FakeWeb::default()), None)));
    settle(&mut second, &woken);
    assert_eq!(second.state.mail, Mail::InUse(path));
    assert!(texts(&second).iter().any(|text| text == "Ore is already open"));
    assert_eq!(role(&second, "mail-start-over"), None, "nothing is wrong with the file");

    first.update(|app, tx| app.close(tx));
    click(&mut second, &woken, "mail-try-again");
    assert_eq!(second.state.mail, Mail::Open);
    assert!(second.state.store.message(message).is_some(), "with what the first saved as it closed");
}

/// Ore on a file at `path` that isn't a database, showing why it can't be opened.
fn on_unreadable_file(path: &Path) -> (Runtime<App>, mpsc::Receiver<()>) {
    std::fs::write(path, b"Not a database: someone's notes.").unwrap();
    let (mut rt, woken) = window(App::on_file(path.to_owned(), Outside::memory(Arc::new(FakeWeb::default()), None)));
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

#[test]
fn a_rows_own_buttons_file_and_mark_it_alone_and_its_face_checks_it() {
    let (app, open) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let listed = rows(&rt.state);
    let other = *listed.iter().find(|id| **id != open).unwrap();
    let key = |part: &str| format!("message-{}-{part}", other.0);
    let message = |rt: &Runtime<App>| rt.state.store.message(other).unwrap().clone();

    let flagged = message(&rt).is_flagged();
    click(&mut rt, &woken, &key("flag"));
    assert_eq!(message(&rt).is_flagged(), !flagged);
    let read = message(&rt).is_read();
    click(&mut rt, &woken, &key("read"));
    assert_eq!(message(&rt).is_read(), !read);
    assert_eq!(rt.state.selection.open(), Some(open), "the open message stays open");

    click(&mut rt, &woken, &key("archive"));
    assert!(message(&rt).is_filed_in(fixture::PERSONAL_ARCHIVE));
    assert!(!rows(&rt.state).contains(&other), "it leaves the Inbox");
    assert_eq!(rt.state.selection.open(), Some(open));

    let next = *rows(&rt.state).iter().find(|id| **id != open).unwrap();
    click(&mut rt, &woken, &format!("message-{}-check", next.0));
    assert_eq!(rt.state.selection.messages().collect::<Vec<_>>(), [next]);
    assert_eq!(rt.state.selection.open(), None, "checking a row opens nothing");
}

#[test]
fn the_list_is_by_conversation_until_the_person_turns_it_off() {
    let mut app = demo();
    app.open_scope(Scope::AllMail);
    let grouped = rows(&app);
    let row = *grouped.iter().find(|row| message_list::stood_for(&app, [**row]).len() > 1).expect("a conversation");
    let members = message_list::stood_for(&app, [row]);

    app.make_choice(ore_feature_settings::Choice::GroupConversations(false));
    let apart = rows(&app);
    assert!(members.iter().all(|m| apart.contains(m)), "each message has a row of its own");
    assert!(apart.len() > grouped.len());
    assert_eq!(message_list::stood_for(&app, [row]), [row]);
}

#[test]
fn opening_a_conversation_reads_every_message_of_it() {
    let mut app = demo();
    app.open_scope(Scope::AllMail);
    let row = *rows(&app)
        .iter()
        .find(|row| {
            let members = message_list::stood_for(&app, [**row]);
            members.len() > 1 && members.iter().filter(|m| !app.store.message(**m).unwrap().is_read()).count() > 0
        })
        .expect("a conversation with unread mail");
    let members = message_list::stood_for(&app, [row]);
    // Every message of it unread first.
    app.store.apply(&MailIntent::new(Action::MarkRead(false), members.iter().copied()), format::now()).unwrap();
    app.open_message(row);
    assert!(members.iter().all(|m| app.store.message(*m).unwrap().is_read()));
}

#[test]
fn a_message_of_the_conversation_opened_from_elsewhere_stays_open_on_its_row() {
    let mut app = demo();
    app.open_scope(Scope::AllMail);
    let row = *rows(&app).iter().find(|row| message_list::stood_for(&app, [**row]).len() > 1).unwrap();
    let older = message_list::stood_for(&app, [row])[0];
    assert_ne!(older, row);
    app.open_message(older);
    assert_eq!(app.selection.open(), Some(older));
    // Something else changes the store: what is open stays, and its row reads as chosen.
    app.follow_change(app.stood(), Cause::Elsewhere);
    assert_eq!(app.selection.open(), Some(older));
    assert!(message_list::chosen_rows(&app).contains(&older));
}
