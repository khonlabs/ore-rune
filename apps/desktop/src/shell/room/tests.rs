use std::sync::mpsc;

use ore_core::{Scope, fixture};
use ore_ui::keys::Keys;
use rune::{Key, Runtime};

use super::{Beside, Room};
use crate::App;
use crate::shell::keys::{self, Action};
use crate::testing::{click, command, press, reading, scene, settle, shift_command, window_sized};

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

#[test]
fn the_sidebar_docks_where_the_list_and_the_reader_keep_their_least_widths_beside_it() {
    // 280 for the list, its line, 360 for the reader, the frame's inset: 649 beside the sidebar.
    assert_eq!(Room::of(832.0, 184.0, Beside::Hidden), Room::Over);
    assert_eq!(Room::of(833.0, 184.0, Beside::Hidden), Room::Docked(184.0));
    assert_eq!(Room::of(1200.0, 184.0, Beside::Hidden), Room::Docked(551.0));
}

#[test]
fn a_narrow_window_folds_the_sidebar_away_and_keeps_the_list_and_the_reader_at_their_least() {
    for width in [720.0, 800.0, 832.0] {
        let (rt, _woken) = reading_in((width, 760.0));
        assert_eq!(rect(&rt, "sidebar-pane")[2], 0.0, "at {width}, the sidebar takes no room");
        assert!(!sidebar_on_screen(&rt), "at {width}");
        assert!(rect(&rt, "message-list")[2] >= 280.0, "at {width}");
        assert!(rect(&rt, "reader")[2] >= 360.0, "at {width}");
        for element in rt.elements().into_iter().filter(|e| !e.exiting && e.rect[2] > 0.0) {
            let [x, _, w, _] = element.rect;
            assert!(x + w <= width + 0.5, "at {width}, {:?} goes past the window: {:?}", element.key, element.rect);
        }
        // As the person left it, for a window wide enough.
        assert!(rt.state.sidebar.is_open());
    }
}

#[test]
fn a_window_with_less_room_than_the_sidebars_width_docks_it_narrower() {
    let (rt, _woken) = reading_in((860.0, 760.0));
    assert_eq!(rect(&rt, "sidebar-pane")[2], 860.0 - 649.0);
    assert!(rect(&rt, "message-list")[2] >= 280.0);
    assert!(rect(&rt, "reader")[2] >= 360.0);
    assert_eq!(rt.state.sidebar.width(), 240.0, "the width the person left it at is kept");

    let (rt, _woken) = reading_in(WIDE);
    assert_eq!(rect(&rt, "sidebar-pane")[2], 240.0);
}

#[test]
fn the_toggle_shows_the_folded_sidebar_over_the_content_and_moves_none_of_it() {
    let (mut rt, woken) = reading_in(NARROWEST);
    let (list, reader) = (rect(&rt, "message-list"), rect(&rt, "reader"));

    click(&mut rt, &woken, "sidebar-toggle");
    rest(&mut rt);
    assert!(rt.state.floating_sidebar.is_peeking(), "it floats where rune-kit's toggle would dock it");
    assert!(sidebar_on_screen(&rt));
    assert_eq!(rect(&rt, "sidebar-pane")[2], 0.0);
    assert_eq!((rect(&rt, "message-list"), rect(&rt, "reader")), (list, reader));
    assert!(rt.state.sidebar.is_open(), "the docked sidebar is as the person left it");
}

#[test]
fn the_keys_show_and_hide_the_folded_sidebar_and_the_menu_bar_says_which_they_do() {
    let (mut rt, woken) = reading_in(NARROWEST);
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
    assert!(rt.state.sidebar.is_open());
}

#[test]
fn a_window_widened_again_docks_the_sidebar_as_the_person_left_it() {
    let (mut rt, woken) = reading_in(NARROWEST);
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
fn the_sidebar_docks_beside_the_assistant_once_the_reader_keeps_what_reads_well() {
    // 361 for the panel and its line, and 120 more for the reader than its least: 1130 beside
    // the sidebar.
    assert_eq!(Room::of(1313.0, 184.0, Beside::Docked), Room::Over);
    assert_eq!(Room::of(1314.0, 184.0, Beside::Docked), Room::Docked(184.0));
    // Over the reader, the panel takes no room from anything.
    assert_eq!(Room::of(833.0, 184.0, Beside::Over), Room::Docked(184.0));
}

#[test]
fn the_assistant_docks_beside_the_reader_and_the_sidebar_folds_away_for_it() {
    let (mut rt, woken) = asking_in(WIDE);
    assert_eq!(Beside::of(&rt.state, WIDE.0), Beside::Docked);
    let [x, _, w, _] = rect(&rt, "assistant");
    assert_eq!((x, w), (WIDE.0 - 8.0 - 360.0, 360.0), "against the window's far side");
    assert_eq!(rect(&rt, "sidebar-pane")[2], 0.0, "the sidebar gives its room up");
    let reader = rect(&rt, "reader");
    assert!(reader[2] >= 480.0, "the reader reads well beside it: {reader:?}");
    assert!(reader[0] + reader[2] <= x, "and none of it lies under the panel");
    assert!(rt.state.sidebar.is_open(), "as the person left it, for when the panel closes");

    // Closed, the panel gives the room back.
    click(&mut rt, &woken, "assistant-close");
    rest(&mut rt);
    assert!(rt.presented("assistant").is_none());
    assert_eq!(rect(&rt, "sidebar-pane")[2], 240.0);

    // A window with room for them all docks the sidebar beside the panel.
    resize(&mut rt, &woken, (1440.0, 760.0));
    click(&mut rt, &woken, "assistant-button");
    rest(&mut rt);
    assert_eq!(rect(&rt, "assistant")[2], 360.0);
    assert_eq!(rect(&rt, "sidebar-pane")[2], 240.0);
    assert!(rect(&rt, "reader")[2] >= 480.0);
}

#[test]
fn a_window_without_room_for_the_assistant_shows_it_over_the_reader() {
    let (reading, _woken) = reading_in(NARROWEST);
    let (list, reader) = (rect(&reading, "message-list"), rect(&reading, "reader"));

    let (mut rt, woken) = asking_in(NARROWEST);
    assert_eq!(Beside::of(&rt.state, NARROWEST.0), Beside::Over);
    assert_eq!((rect(&rt, "message-list"), rect(&rt, "reader")), (list, reader), "it moves none of the mail");
    let [x, _, w, _] = rect(&rt, "assistant");
    assert_eq!(w, 360.0);
    assert!(x >= reader[0] && x + w <= NARROWEST.0, "over the reader, inside the window: {x}");

    // 1018 points have room for it beside the list and the reader at their least, the frame's
    // inset on either side.
    resize(&mut rt, &woken, (1017.0, 760.0));
    assert_eq!(Beside::of(&rt.state, 1017.0), Beside::Over);
    resize(&mut rt, &woken, (1018.0, 760.0));
    assert_eq!(Beside::of(&rt.state, 1018.0), Beside::Docked);
    assert!(rect(&rt, "message-list")[2] >= 280.0);
    assert!(rect(&rt, "reader")[2] >= 360.0);
    assert!(rect(&rt, "reader")[0] + rect(&rt, "reader")[2] <= rect(&rt, "assistant")[0]);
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

#[test]
fn the_toolbars_title_stays_between_its_buttons_or_goes() {
    for width in [720.0, 860.0, 960.0, 1200.0] {
        let (rt, _woken) = reading_in((width, 760.0));
        let Some((title, _)) = rt.presented("toolbar/center/title") else {
            assert_eq!(width, 860.0, "at {width}, the title has room");
            continue;
        };
        let leading = rect(&rt, "toolbar/leading");
        let trailing = rect(&rt, "toolbar/trailing");
        assert!(title[0] >= leading[0] + leading[2], "at {width}, {title:?} reaches {leading:?}");
        assert!(title[0] + title[2] <= trailing[0], "at {width}, {title:?} reaches {trailing:?}");
    }
}
