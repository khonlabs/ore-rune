//! The reader following the list: each message it opens comes in from the side the list holds it
//! on, beside the one it showed before. And the open conversation following what comes into it.

use std::sync::mpsc::Receiver;

use ore_core::{Action, Category, MailIntent, MessageId, NewMessage, Scope, fixture};
use ore_feature_message_list as message_list;
use ore_feature_reader as reader;
use ore_feature_settings::Choice;
use ore_feature_workspace::Shows;
use ore_ui::format;
use rune::{ElementInfo, Key, Mods, Runtime};

use crate::app::App;
use crate::app::workspace::KeptWorkspace;
use crate::testing::{command, demo, press, press_tab, reading, rows, settle, tap_tab, type_key, window};

/// The Inbox in a window, its newest message open, and everything resting.
fn reading_inbox() -> (Runtime<App>, Receiver<()>, MessageId) {
    let (app, open) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    rest(&mut rt);
    (rt, woken, open)
}

/// Lands what moves, and has a frame take that in.
fn rest(rt: &mut Runtime<App>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// The page of `message`'s conversation, as the reader shows it.
fn page(rt: &Runtime<App>, message: MessageId) -> ElementInfo {
    let key = format!("reader-{}", message.0);
    let shown = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(&key) && !element.exiting);
    shown.unwrap_or_else(|| panic!("the reader shows {key}"))
}

/// How far below where it rests `message`'s page is drawn; above it, when that is negative.
fn below(rt: &Runtime<App>, message: MessageId) -> f32 {
    let page = page(rt, message);
    page.rect[1] - page.target[1]
}

/// Whether anything of `message`'s page is drawn, on its way out or not.
fn drawn(rt: &Runtime<App>, message: MessageId) -> bool {
    let key = format!("reader-{}", message.0);
    rt.elements().into_iter().any(|element| element.key.as_deref() == Some(&key))
}

#[test]
fn a_message_further_down_comes_up_from_below_and_one_further_up_down_from_above() {
    let (mut rt, _woken, first) = reading_inbox();
    let second = rows(&rt.state)[1];
    let actions = rt.presented("reader-actions").expect("the toolbar has the reader's actions").0;

    press(&mut rt, Key::Down, Mods::default());
    assert!(below(&rt, second) > 0.0, "it comes up from below");
    assert!(page(&rt, second).opacity < 1.0, "fading in");
    assert!(!drawn(&rt, first), "the message before goes at once");
    assert_eq!(rt.presented("reader-actions").map(|(rect, _)| rect), Some(actions), "the actions stay put");
    rest(&mut rt);
    assert_eq!((below(&rt, second), page(&rt, second).opacity), (0.0, 1.0));

    press(&mut rt, Key::Up, Mods::default());
    assert!(below(&rt, first) < 0.0, "it comes down from above");
    let reader = rt.presented("reader").expect("the reader shows").0;
    assert_eq!(page(&rt, first).visible[1], reader[1], "within the reader, never over the toolbar");
}

/// The list goes along with the keyboard, and the header of a period held at its top covers no row the
/// person comes to.
#[test]
fn a_row_the_keyboard_comes_to_shows_whole_under_the_header_held_at_the_top() {
    let (app, _) = reading(Scope::AllMail);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let drawn = |rt: &Runtime<App>, key: &str| rt.presented(key).unwrap_or_else(|| panic!("{key} shows")).0;
    let list = drawn(&rt, "message-list");
    let mut scrolled = false;
    let steps = rows(&rt.state).len() - 1;
    for key in [Key::Down, Key::Up].into_iter().flat_map(|key| std::iter::repeat_n(key, steps)) {
        press(&mut rt, key, Mods::default());
        rest(&mut rt);
        let row = drawn(&rt, &format!("message-{}", rt.state.selection.open().unwrap().0));
        let held = drawn(&rt, "message-period-held");
        assert!(row[1] >= held[1] + held[3] - 0.5, "the header at {held:?} covers the row at {row:?}");
        assert!(row[1] + row[3] <= list[1] + list[3] + 0.5, "{row:?} goes past the foot of {list:?}");
        scrolled |= drawn(&rt, "message-rows")[1] < held[1];
    }
    assert!(scrolled, "the list is longer than the window");
}

#[test]
fn a_message_opening_where_one_was_filed_away_shows_at_once_and_coming_back_it_comes_from_above() {
    let (mut rt, _woken, first) = reading_inbox();

    type_key(&mut rt, 'e');
    let next = rt.state.selection.open().expect("the next message opens");
    assert_ne!(next, first);
    assert_eq!((below(&rt, next), page(&rt, next).opacity), (0.0, 1.0), "where it rests, at once");
    rest(&mut rt);

    press(&mut rt, Key::Command('z'), command());
    assert_eq!(rt.state.selection.open(), Some(first), "the one filed away opens again where it was");
    assert!(below(&rt, first) < 0.0, "above the one shown");
}

#[test]
fn under_reduce_motion_the_next_message_only_fades_in() {
    let (mut rt, _woken, _) = reading_inbox();
    let second = rows(&rt.state)[1];
    rt.set_system_reduced_motion(true);

    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(below(&rt, second), 0.0, "it doesn't move");
    assert!(page(&rt, second).opacity < 1.0, "it fades in");
}

#[test]
fn back_from_the_calendar_the_message_shows_where_it_rests() {
    let (mut rt, woken, _) = reading_inbox();
    let second = rows(&rt.state)[1];
    press(&mut rt, Key::Down, Mods::default());
    rest(&mut rt);

    press_tab(&mut rt, &woken, "Calendar");
    tap_tab(&mut rt, "Mail");
    assert_eq!(below(&rt, second), 0.0, "it doesn't come in from below again");
}

#[test]
fn going_to_an_older_message_of_a_conversation_the_list_shows_keeps_the_list() {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    assert!(rt.state.choices.group_conversations, "the list is by conversation");
    let shown = ore_feature_message_list::rows(&rt.state);
    let older = shown
        .iter()
        .flat_map(|row| ore_feature_message_list::stood_for(&rt.state, [*row]))
        .find(|id| !shown.contains(id))
        .expect("a conversation of the Inbox holds more than its row");
    // From no conversation open: one open beside it would keep the list anyway.
    rt.update(|app, _| app.choose(ore_core::selection::Event::Clear));
    rt.update(|app, _| app.go_to(older));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.scope, Scope::Mailbox(fixture::WORK_INBOX), "the list stays where it was");
    assert_eq!(rt.state.selection.open(), Some(older));
}

/// The demo in a window, every Inbox in its list, and everything resting.
fn listing_inboxes() -> (Runtime<App>, Receiver<()>) {
    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);
    (rt, woken)
}

/// Goes to `message` as its notification does, and says what the list then shows.
fn go_to_mail(rt: &mut Runtime<App>, woken: &Receiver<()>, message: MessageId) -> Scope {
    rt.update(|app, _| app.go_to(message));
    settle(rt, woken);
    assert_eq!(rt.state.selection.open(), Some(message));
    assert!(message_list::lists(&rt.state, message), "the list beside it has it");
    rt.state.scope
}

/// Files the first message of the personal account's Inbox away, and gives it.
fn archived(rt: &mut Runtime<App>, woken: &Receiver<()>) -> MessageId {
    let message = rt.state.store.messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX))[0];
    let intent = MailIntent::new(Action::Archive, rt.state.store.conversation(message));
    rt.update(|app, _| drop(app.store.apply(&intent, fixture::DAY0).unwrap()));
    settle(rt, woken);
    message
}

#[test]
fn an_answered_conversations_earlier_mail_filed_away_is_gone_to_under_its_row() {
    let (mut rt, woken) = listing_inboxes();
    let earlier = rt.state.store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    let conversation = rt.state.store.conversation(earlier);
    // All of it filed away, then an answer that comes under another tab than its own.
    let answer = NewMessage {
        account: fixture::WORK,
        mailboxes: vec![fixture::WORK_INBOX],
        received: fixture::DAY0,
        thread_hint: Some("gm-reader".into()),
        category: Category::Updates,
        ..NewMessage::default()
    };
    rt.update(|app, _| drop(app.store.apply(&MailIntent::new(Action::Archive, conversation), fixture::DAY0).unwrap()));
    let answer = rt.state.store.ingest(answer).unwrap();
    assert!(rt.state.store.conversation(answer).contains(&earlier));
    rt.update(|app, _| message_list::choose_tab(app, Some(Category::Promotions)));
    settle(&mut rt, &woken);

    assert_eq!(go_to_mail(&mut rt, &woken, earlier), Scope::AllInboxes, "the list its row is in");
    assert!(rows(&rt.state).contains(&answer), "under the tab its row is in");

    // Thrown away it is with the rest no more, only in Trash.
    rt.update(|app, _| drop(app.store.apply(&MailIntent::new(Action::Trash, [earlier]), fixture::DAY0).unwrap()));
    settle(&mut rt, &woken);
    assert!(!message_list::lists(&rt.state, earlier));
}

#[test]
fn the_open_message_chosen_again_brings_its_page_back_into_sight() {
    let (mut rt, woken, open) = reading_inbox();
    let page = |rt: &Runtime<App>| rt.state.workspace.tab().pane_showing(Shows::Page).expect("a page");
    for again in [App::go_to, App::open_message] {
        let id = page(&rt);
        rt.update(|app, _| app.workspace.minimize(id));
        settle(&mut rt, &woken);
        assert!(!rt.state.workspace.tab().has_open(Shows::Page));
        rt.update(|app, _| again(app, open));
        settle(&mut rt, &woken);
        assert!(rt.state.workspace.tab().has_open(Shows::Page));
        assert_eq!(rt.state.selection.open(), Some(open));
    }
}

#[test]
fn mail_under_another_tab_of_the_inbox_gone_to_shows_under_its_own() {
    let (mut rt, woken) = listing_inboxes();
    rt.update(|app, _| message_list::choose_tab(app, Some(Category::Primary)));
    let inbox = rt.state.store.messages_in(Scope::AllInboxes);
    let elsewhere = |id: &MessageId| rt.state.store.message(*id).unwrap().category == Category::Promotions;
    let offer = inbox.into_iter().find(elsewhere).expect("an offer in the inbox");
    rt.update(|app, _| app.show_scope(Scope::Flagged));
    settle(&mut rt, &woken);

    assert_eq!(go_to_mail(&mut rt, &woken, offer), Scope::AllInboxes);
    assert!(rows(&rt.state).contains(&offer), "its row shows, not Primary's alone");
}

#[test]
fn mail_a_search_found_and_the_mailbox_searched_doesnt_hold_is_gone_to_where_it_is() {
    let (mut rt, woken) = listing_inboxes();
    let archived = archived(&mut rt, &woken);
    let subject = rt.state.store.message(archived).unwrap().subject.clone();
    rt.update(|app, _| message_list::search_for(app, &subject));
    settle(&mut rt, &woken);
    assert!(rows(&rt.state).contains(&archived), "it is among what was found");
    assert_eq!(go_to_mail(&mut rt, &woken, archived), Scope::Mailbox(fixture::PERSONAL_ARCHIVE));
}

/// The design conversation of the work account open in a window, its earlier messages and the open
/// one, its newest, all read. Ore is behind other windows.
fn reading_design() -> (Runtime<App>, Receiver<()>, MessageId) {
    let mut app = demo();
    app.open_scope(Scope::Mailbox(fixture::WORK_INBOX));
    let open = rows(&app)[0];
    assert_eq!(app.store.conversation(open).len(), 3);
    app.open_message(open);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken, open)
}

/// Ore comes to the front, or goes behind another window.
fn focus(rt: &mut Runtime<App>, woken: &Receiver<()>, focused: bool) {
    rt.update(|app, tx| app.focus(focused, tx));
    settle(rt, woken);
}

/// An answer to the design conversation that comes now, unread.
fn answered(rt: &mut Runtime<App>, woken: &Receiver<()>) -> MessageId {
    let answer = NewMessage {
        account: fixture::WORK,
        mailboxes: vec![fixture::WORK_INBOX],
        received: format::now(),
        thread_hint: Some("gm-reader".into()),
        ..NewMessage::default()
    };
    let mut came = None;
    rt.update(|app, _| came = Some(app.store.ingest(answer).unwrap()));
    settle(rt, woken);
    came.expect("it came")
}

fn is_read(rt: &Runtime<App>, message: MessageId) -> bool {
    rt.state.store.message(message).expect("it is in the store").is_read()
}

/// Whether the reader shows `message` opened up.
fn opened_up(rt: &Runtime<App>, message: MessageId) -> bool {
    reader::shown(&rt.state).contains(&message)
}

#[test]
fn an_answer_that_comes_into_the_open_conversation_is_read_as_the_person_sees_it_and_shows_opened_up() {
    let (mut rt, woken, open) = reading_design();
    focus(&mut rt, &woken, true);
    let answer = answered(&mut rt, &woken);
    assert_eq!(rt.state.selection.open(), Some(open), "the message they read stays open");
    assert!(is_read(&rt, answer) && opened_up(&rt, answer));

    // The person means to come back to it: nothing reads it under them, nor folds or opens any up.
    let shown = reader::shown(&rt.state);
    rt.update(|app, _| app.perform_on_rows(MailIntent::one(Action::MarkRead(false), open)));
    settle(&mut rt, &woken);
    focus(&mut rt, &woken, false);
    focus(&mut rt, &woken, true);
    assert!(!is_read(&rt, answer) && is_read(&rt, open), "what came last says it for the conversation");
    assert_eq!(reader::shown(&rt.state), shown);

    rt.update(|app, _| app.open_message(open));
    settle(&mut rt, &woken);
    assert!(is_read(&rt, answer) && is_read(&rt, open), "chosen again, it is read as any they open");
}

#[test]
fn an_answer_that_comes_while_the_person_is_elsewhere_waits_unread_until_they_are_back() {
    let (mut rt, woken, _) = reading_design();
    let answer = answered(&mut rt, &woken);
    assert!(!is_read(&rt, answer), "Ore is behind other windows");
    assert!(opened_up(&rt, answer));

    rt.update(|app, _| app.settings.open());
    focus(&mut rt, &woken, true);
    assert!(!is_read(&rt, answer), "Settings covers it");
    let page = rt.state.workspace.tab().pane_showing(Shows::Page).expect("a page");
    rt.update(|app, _| {
        app.close_settings();
        app.workspace.minimize(page);
    });
    settle(&mut rt, &woken);
    assert!(!is_read(&rt, answer), "its page is put away");
    rt.update(|app, _| app.open_pane(Shows::Page));
    settle(&mut rt, &woken);
    assert!(is_read(&rt, answer) && opened_up(&rt, answer));
}

#[test]
fn a_conversation_come_back_to_in_its_tab_or_in_another_run_is_as_the_person_left_it_but_for_what_came() {
    let (mut rt, woken, open) = reading_design();
    focus(&mut rt, &woken, true);
    let seen = answered(&mut rt, &woken);
    rt.update(|app, _| app.perform_on_rows(MailIntent::one(Action::MarkRead(false), open)));
    let mut left = rt.state.workspace.tab().id;
    rt.update(|app, _| assert!(app.new_tab()));
    settle(&mut rt, &woken);
    let came = answered(&mut rt, &woken);
    assert!(!is_read(&rt, came), "another tab shows");

    rt.update(|app, _| app.show_tab(left));
    settle(&mut rt, &woken);
    assert!(is_read(&rt, came) && opened_up(&rt, came));
    assert!(!is_read(&rt, seen) && opened_up(&rt, seen), "marked unread, it stays so");

    // Ore closes and opens again, an answer come meanwhile.
    let kept = KeptWorkspace::of(&rt.state.workspace, &rt.state.place());
    focus(&mut rt, &woken, false);
    let later = answered(&mut rt, &woken);
    rt.update(|app, _| {
        app.workspace = kept.restored();
        app.arrive(app.workspace.tab().left().clone());
        left = app.workspace.tab().id;
    });
    focus(&mut rt, &woken, true);
    assert_eq!((rt.state.workspace.tab().id, rt.state.selection.open()), (left, Some(open)));
    assert!(is_read(&rt, later) && [seen, came, later].into_iter().all(|message| opened_up(&rt, message)));
    assert!(!is_read(&rt, seen));
}

#[test]
fn in_a_list_of_messages_what_comes_into_the_open_ones_conversation_has_a_row_of_its_own_to_be_read_by() {
    let (mut rt, woken, _) = reading_design();
    rt.update(|app, _| app.make_choice(Choice::GroupConversations(false)));
    focus(&mut rt, &woken, true);
    let answer = answered(&mut rt, &woken);
    assert!(!is_read(&rt, answer) && opened_up(&rt, answer));
}
