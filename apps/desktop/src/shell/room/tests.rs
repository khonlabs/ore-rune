use std::sync::mpsc;

use ore_core::{Scope, fixture};
use rune::{Key, Runtime};

use super::Room;
use crate::App;
use crate::shell::keys::{self, Action};
use crate::testing::{click, press, reading, settle, shift_command, window_sized};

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
    assert_eq!(Room::of(832.0, 184.0), Room::Over);
    assert_eq!(Room::of(833.0, 184.0), Room::Docked(184.0));
    assert_eq!(Room::of(1200.0, 184.0), Room::Docked(551.0));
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
