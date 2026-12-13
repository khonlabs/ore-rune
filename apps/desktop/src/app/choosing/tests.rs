//! The reader following the list: each message it opens comes in from the side the list holds it
//! on, beside the one it showed before.

use std::sync::mpsc::Receiver;

use ore_core::{MessageId, Scope, fixture};
use rune::{ElementInfo, Key, Mods, Runtime};

use crate::app::App;
use crate::testing::{command, press, press_tab, reading, rows, settle, tap_tab, type_key, window};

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
