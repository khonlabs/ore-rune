use std::sync::mpsc;

use ore_core::{Scope, fixture};
use ore_ui::keys::Keys;
use rune::{Key, Runtime};

use super::{Beside, Room, has_aside, has_profile};
use crate::App;
use crate::app::Half;
use crate::shell::keys::{self, Action};
use crate::testing::{click, command, demo, go_to, press, reading, scene, settle, shift_command, window_sized};

/// Ore's narrowest window, as tall as the reading scenes' snapshots.
const NARROWEST: (f32, f32) = (720.0, 760.0);
const WIDE: (f32, f32) = (1200.0, 760.0);

/// The work inbox's first conversation open in a window `size` points wide and tall.
fn reading_in(size: (f32, f32)) -> (Runtime<App>, mpsc::Receiver<()>) {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window_sized(app, size);
    settle(&mut rt, &woken);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    (rt, woken)
}

/// The same, the assistant set up and its panel open on a chat about the conversation.
fn asking_in(size: (f32, f32)) -> (Runtime<App>, mpsc::Receiver<()>) {
    let (mut rt, woken) = window_sized(scene("assistant"), size);
    settle(&mut rt, &woken);
    rest(&mut rt);
    (rt, woken)
}

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn")).0
}

/// Whether the sidebar's mailboxes are on screen, docked or over the content.
fn sidebar_on_screen(rt: &Runtime<App>) -> bool {
    let [x, _, w, _] = rect(rt, "sidebar-scroll");
    x >= 0.0 && x + w > 0.0
}

/// Lets what moves come to rest, and draws it.
fn rest(rt: &mut Runtime<App>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// Resizes the window to `size` and lets what that moves come to rest.
fn resize(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, size: (f32, f32)) {
    rt.set_viewport(size, 2.0);
    settle(rt, woken);
    rest(rt);
}

/// The calendar in a window `size` points wide and tall, gone to by the dock.
fn calendar_in(size: (f32, f32)) -> (Runtime<App>, mpsc::Receiver<()>) {
    let (mut rt, woken) = window_sized(demo(), size);
    settle(&mut rt, &woken);
    go_to(&mut rt, &woken, Half::Calendar);
    rest(&mut rt);
    (rt, woken)
}

/// The least a window is wide for the calendar's sidebar, 184 points at its least, to dock: 72
/// for the rail, 648 for the calendar's page, the frame's inset.
const DOCKS_FROM: f32 = 72.0 + 648.0 + 8.0 + 184.0;
/// The least the mail's page keeps: 432 for the stage, 280 for the queue.
const PAGE: f32 = 712.0;
/// The least a window is wide for the queue beside the stage: the rail, the page, the frame's
/// inset on either side.
const QUEUE_FROM: f32 = 72.0 + PAGE + 16.0;

#[test]
fn the_calendars_sidebar_docks_where_the_page_keeps_its_least_beside_it_and_the_mails_never_does() {
    assert_eq!(Room::of(Half::Calendar, DOCKS_FROM - 1.0, 184.0), Room::Over);
    assert_eq!(Room::of(Half::Calendar, DOCKS_FROM, 184.0), Room::Docked(184.0));
    assert_eq!(Room::of(Half::Calendar, 1200.0, 184.0), Room::Docked(1200.0 - DOCKS_FROM + 184.0));
    for width in [720.0, DOCKS_FROM, 1200.0, 2400.0] {
        assert_eq!(Room::of(Half::Mail, width, 184.0), Room::Over, "at {width}");
    }
}

#[test]
fn the_mails_sidebar_takes_no_room_and_the_stage_and_the_queue_keep_their_least_beside_the_rail() {
    for width in [QUEUE_FROM, 840.0, 1200.0] {
        let (rt, _woken) = reading_in((width, 760.0));
        assert_eq!(rect(&rt, "sidebar-pane")[2], 0.0, "at {width}, the sidebar takes no room");
        assert!(!sidebar_on_screen(&rt), "at {width}");
        assert!(rect(&rt, "message-list")[2] >= 280.0 - 16.0, "at {width}: the queue, less the aside's margins");
        assert!(rect(&rt, "reader")[2] >= 424.0, "at {width}: {:?}", rect(&rt, "reader"));
        assert_eq!(rect(&rt, "rail")[2], 72.0, "the rail stands at {width}");
        for element in rt.elements().into_iter().filter(|e| !e.exiting && e.rect[2] > 0.0) {
            let [x, _, w, _] = element.rect;
            assert!(x + w <= width + 0.5, "at {width}, {:?} goes past the window: {:?}", element.key, element.rect);
        }
    }
}

#[test]
fn a_window_without_room_for_the_queue_beside_the_stage_keeps_the_stage_alone() {
    assert!(!has_aside(QUEUE_FROM - 1.0) && has_aside(QUEUE_FROM));

    let (mut rt, woken) = reading_in(NARROWEST);
    let open = rt.state.selection.open();
    assert!(rt.presented("aside").is_none() && rt.presented("message-list").is_none());
    let [x, _, w, _] = rect(&rt, "reader");
    assert!(x >= 72.0 + 8.0 && x + w <= NARROWEST.0 - 16.0, "the stage across the page: {x}, {w}");
    assert!(w >= NARROWEST.0 - 72.0 - 16.0 - 16.0 - 0.5, "all of it but the well's margins: {w}");
    assert!(rt.presented("back").is_some(), "the way back to the board stays");

    // The window widened, the queue comes beside the message, which stays open.
    resize(&mut rt, &woken, (QUEUE_FROM, 760.0));
    assert!(rt.presented("aside").is_some() && rt.presented("message-list").is_some());
    assert_eq!(rt.state.selection.open(), open);
}

#[test]
fn a_window_too_short_for_the_profile_over_the_queue_keeps_the_queue() {
    assert!(!has_profile(639.0) && has_profile(640.0));

    let (mut rt, woken) = reading_in((WIDE.0, 600.0));
    assert!(rt.presented("reader-profile").is_none());
    assert_eq!(rect(&rt, "message-list")[1], rect(&rt, "aside")[1], "the queue from the aside's top");

    resize(&mut rt, &woken, WIDE);
    let (profile, queue) = (rect(&rt, "reader-profile"), rect(&rt, "message-list"));
    assert!(profile[1] + profile[3] <= queue[1], "back over the queue in a window with the room");
}

#[test]
fn the_docks_mailboxes_call_the_sidebar_up_over_the_page_and_move_none_of_it() {
    let (mut rt, woken) = reading_in(WIDE);
    let (list, reader) = (rect(&rt, "message-list"), rect(&rt, "reader"));

    click(&mut rt, &woken, "place-mailboxes");
    rest(&mut rt);
    assert!(rt.state.floating_sidebar.is_peeking());
    assert!(sidebar_on_screen(&rt));
    assert_eq!(rect(&rt, "sidebar-pane")[2], 0.0);
    assert_eq!((rect(&rt, "message-list"), rect(&rt, "reader")), (list, reader));
    assert!(rect(&rt, "sidebar-scroll")[0] >= rect(&rt, "rail")[2], "beside the rail, never over it");

    click(&mut rt, &woken, "place-mailboxes");
    rest(&mut rt);
    assert!(!sidebar_on_screen(&rt), "and send it away again");
}

#[test]
fn the_keys_show_and_hide_the_mails_sidebar_and_the_menu_bar_says_which_they_do() {
    let (mut rt, woken) = reading_in(WIDE);
    assert_eq!(keys::offer(&rt.state, Action::Sidebar).title, "Show Sidebar");

    press(&mut rt, Key::Command('b'), shift_command());
    settle(&mut rt, &woken);
    rest(&mut rt);
    assert!(sidebar_on_screen(&rt));
    assert_eq!(rect(&rt, "sidebar-pane")[2], 0.0);
    assert_eq!(keys::offer(&rt.state, Action::Sidebar).title, "Hide Sidebar");

    press(&mut rt, Key::Command('b'), shift_command());
    settle(&mut rt, &woken);
    rest(&mut rt);
    assert!(!sidebar_on_screen(&rt));
    assert_eq!(keys::offer(&rt.state, Action::Sidebar).title, "Show Sidebar");
    assert!(rt.state.sidebar.is_open(), "the calendar's docked sidebar is as the person left it");
}

#[test]
fn a_narrow_window_folds_the_calendars_sidebar_away_and_a_wide_one_docks_it() {
    let (rt, _woken) = calendar_in(NARROWEST);
    assert_eq!(rect(&rt, "sidebar-pane")[2], 0.0);
    assert!(!sidebar_on_screen(&rt));
    assert!(rt.state.sidebar.is_open(), "as the person left it, for a window wide enough");

    let (rt, _woken) = calendar_in(WIDE);
    assert_eq!(rect(&rt, "sidebar-pane")[2], 240.0);
    assert!(sidebar_on_screen(&rt));
    assert!(rect(&rt, "sidebar-pane")[0] >= rect(&rt, "rail")[2], "beside the rail");
}

#[test]
fn a_window_with_less_room_than_the_calendars_sidebar_is_wide_docks_it_narrower() {
    let (rt, _woken) = calendar_in((DOCKS_FROM + 20.0, 760.0));
    assert_eq!(rect(&rt, "sidebar-pane")[2], 204.0);
    assert_eq!(rt.state.sidebar.width(), 240.0, "the width the person left it at is kept");
}

#[test]
fn the_toggle_shows_the_calendars_folded_sidebar_over_the_page() {
    let (mut rt, woken) = calendar_in(NARROWEST);

    click(&mut rt, &woken, "sidebar-toggle");
    rest(&mut rt);
    assert!(rt.state.floating_sidebar.is_peeking(), "it floats where rune-kit's toggle would dock it");
    assert!(sidebar_on_screen(&rt));
    assert_eq!(rect(&rt, "sidebar-pane")[2], 0.0);
    assert!(rt.state.sidebar.is_open(), "the docked sidebar is as the person left it");
}

#[test]
fn a_window_widened_again_docks_the_calendars_sidebar_as_the_person_left_it() {
    let (mut rt, woken) = calendar_in(NARROWEST);
    press(&mut rt, Key::Command('b'), shift_command());
    settle(&mut rt, &woken);

    resize(&mut rt, &woken, WIDE);
    assert_eq!(rect(&rt, "sidebar-pane")[2], 240.0);
    assert!(!rt.state.floating_sidebar.is_peeking(), "nothing floats over the docked sidebar");

    // Narrow again, it folds away, called up by nothing.
    resize(&mut rt, &woken, NARROWEST);
    assert_eq!(rect(&rt, "sidebar-pane")[2], 0.0);
    assert!(!sidebar_on_screen(&rt));

    // One the person hid stays hidden, wide.
    resize(&mut rt, &woken, WIDE);
    click(&mut rt, &woken, "sidebar-toggle");
    resize(&mut rt, &woken, NARROWEST);
    resize(&mut rt, &woken, WIDE);
    assert!(!rt.state.sidebar.is_open());
    assert_eq!(rect(&rt, "sidebar-pane")[2], 0.0);
}

#[test]
fn from_the_calendar_the_docks_mailboxes_go_back_to_the_mail_with_its_sidebar_called_up() {
    let (mut rt, woken) = reading_in(WIDE);
    let open = rt.state.selection.open();
    go_to(&mut rt, &woken, Half::Calendar);
    rest(&mut rt);
    assert_eq!(rt.state.half, Half::Calendar);

    click(&mut rt, &woken, "place-mailboxes");
    rest(&mut rt);

    assert_eq!(rt.state.half, Half::Mail);
    assert_eq!(rt.state.selection.open(), open, "the mail as it was left");
    assert!(rt.state.floating_sidebar.is_peeking() && sidebar_on_screen(&rt));
}

#[test]
fn the_assistant_docks_beside_the_mail_which_keeps_what_it_needs() {
    let (mut rt, woken) = asking_in(WIDE);
    assert_eq!(Beside::of(&rt.state, WIDE.0), Beside::Docked);
    let [x, _, w, _] = rect(&rt, "assistant");
    assert_eq!((x, w), (WIDE.0 - 8.0 - 360.0, 360.0), "against the window's far side");
    let (reader, list) = (rect(&rt, "reader"), rect(&rt, "message-list"));
    assert!(reader[2] >= 424.0, "the reader keeps its least beside it: {reader:?}");
    assert!(list[0] + list[2] <= x, "and none of the mail lies under the panel");

    // Closed, the panel gives the room back to the mail.
    click(&mut rt, &woken, "assistant-close");
    rest(&mut rt);
    assert!(rt.presented("assistant").is_none());
    assert!(rect(&rt, "reader")[2] > reader[2]);
}

#[test]
fn a_window_without_room_for_the_assistant_shows_it_over_the_mail() {
    let (reading, _woken) = reading_in(NARROWEST);
    let reader = rect(&reading, "reader");

    let (mut rt, woken) = asking_in(NARROWEST);
    assert_eq!(Beside::of(&rt.state, NARROWEST.0), Beside::Over);
    assert_eq!(rect(&rt, "reader"), reader, "it moves none of the mail");
    let [x, _, w, _] = rect(&rt, "assistant");
    assert_eq!(w, 360.0);
    assert!(x >= reader[0] && x + w <= NARROWEST.0, "over the mail, inside the window: {x}");

    // The rail, the page at its least, the panel and its line, the frame's inset on either side.
    let docks_from = 72.0 + PAGE + 361.0 + 16.0;
    resize(&mut rt, &woken, (docks_from - 1.0, 760.0));
    assert_eq!(Beside::of(&rt.state, docks_from - 1.0), Beside::Over);
    resize(&mut rt, &woken, (docks_from, 760.0));
    assert_eq!(Beside::of(&rt.state, docks_from), Beside::Docked);
    assert!(rect(&rt, "reader")[2] >= 424.0);
    let list = rect(&rt, "message-list");
    assert!(list[0] + list[2] <= rect(&rt, "assistant")[0]);
}

#[test]
fn the_assistant_shows_only_beside_mail() {
    let (mut rt, woken) = asking_in(WIDE);
    rt.update(|s, tx| {
        keys::run(s, Action::ShowCalendar, tx);
    });
    settle(&mut rt, &woken);
    rest(&mut rt);
    assert_eq!(Beside::of(&rt.state, WIDE.0), Beside::Hidden, "the calendar has no mail to ask about");
    assert!(rt.presented("assistant").is_none());
    assert!(rt.state.assistant_panel.is_open(), "it is there again with the mail");
}

#[test]
fn the_assistants_key_opens_and_closes_it_and_is_the_composers_while_a_message_is_written() {
    let (mut rt, woken) = asking_in(WIDE);
    assert_eq!(keys::offer(&rt.state, Action::Assistant).title, "Hide Assistant");
    press(&mut rt, Key::Command('j'), command());
    settle(&mut rt, &woken);
    assert!(!rt.state.assistant_panel.is_open());
    let shown = keys::offer(&rt.state, Action::Assistant);
    assert_eq!((shown.title, shown.keys), ("Show Assistant", keys::ASSISTANT));
    press(&mut rt, Key::Command('j'), command());
    settle(&mut rt, &woken);
    assert!(rt.state.assistant_panel.is_open());

    // While a message is being written the key is Write with AI…'s, wherever the keyboard is.
    click(&mut rt, &woken, "assistant-close");
    rt.update(|s, _| {
        s.new_message();
    });
    settle(&mut rt, &woken);
    assert_eq!(keys::offer(&rt.state, Action::Assistant).keys, Keys::chords(&[]), "the menu bar shows it there");
    press(&mut rt, Key::Command('j'), command());
    settle(&mut rt, &woken);
    assert!(!rt.state.assistant_panel.is_open(), "the panel stays closed");
    assert!(rt.find("composer-1-assist-bar").is_some(), "the composer's assistant opens");
}
