use std::sync::mpsc;

use ore_core::{Scope, fixture};
use ore_feature_workspace::{Fit, Shows};
use ore_ui::keys::Keys;
use ore_ui::panes::GAP;
use ore_ui::{Contrast, PaneStyle, space};
use rune::{Key, Runtime};

use super::Room;
use crate::App;
use crate::shell::keys::{self, Action};
use crate::testing::{click, command, press, reading, scene, settle, shift_command, window_sized};

/// Ore's narrowest window, as tall as the reading scenes' snapshots.
const NARROWEST: (f32, f32) = (720.0, 760.0);
/// One with room for the sidebar beside the list and the page, but not beside the assistant too.
const NARROW: (f32, f32) = (1024.0, 760.0);
const WIDE: (f32, f32) = (1200.0, 760.0);

/// How wide the sidebar first opens, and the least of each pane's content: a point short of the
/// pane's own least on each side, for the pane's edge.
const SIDEBAR: f32 = 240.0;
const LIST: f32 = 278.0;
const PAGE: f32 = 358.0;
const CHAT: f32 = 318.0;

/// The work inbox's first conversation open in a window `size` points wide and tall.
fn reading_in(size: (f32, f32)) -> (Runtime<App>, mpsc::Receiver<()>) {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window_sized(app, size);
    settle(&mut rt, &woken);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    (rt, woken)
}

/// The same, the assistant set up and open beside the conversation.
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
fn the_sidebar_docks_where_the_panes_keep_their_least_widths_beside_it() {
    let (least, panes) = (184.0, 648.0);
    assert_eq!(Room::of(839.0, least, panes, PaneStyle::Separate), Room::Over);
    assert_eq!(Room::of(840.0, least, panes, PaneStyle::Separate), Room::Docked(184.0));
    assert_eq!(Room::of(1200.0, least, panes, PaneStyle::Separate), Room::Docked(544.0));
}

#[test]
fn a_narrow_window_folds_the_sidebar_away_and_keeps_the_list_and_the_reader_at_their_least() {
    for width in [720.0, 800.0, 839.0] {
        let (rt, _woken) = reading_in((width, 760.0));
        assert_eq!(rect(&rt, "sidebar-pane")[2], 0.0, "at {width}, the sidebar takes no room");
        assert!(!sidebar_on_screen(&rt), "at {width}");
        assert!(rect(&rt, "message-list")[2] >= LIST, "at {width}");
        assert!(rect(&rt, "reader")[2] >= PAGE, "at {width}");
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
    let panes = Fit::wants(rt.state.workspace.tab(), GAP);
    assert_eq!(rect(&rt, "sidebar-pane")[2], 860.0 - panes - space::SM);
    assert!(rect(&rt, "message-list")[2] >= LIST && rect(&rt, "reader")[2] >= PAGE);
    assert_eq!(rt.state.sidebar.width(), SIDEBAR, "the width the person left it at is kept");

    let (rt, _woken) = reading_in(WIDE);
    assert_eq!(rect(&rt, "sidebar-pane")[2], SIDEBAR);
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
    assert_eq!(rect(&rt, "sidebar-pane")[2], SIDEBAR);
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
fn the_assistant_opened_beside_the_mail_takes_its_room_from_the_sidebar_before_any_pane() {
    let (mut rt, woken) = reading_in(NARROW);
    assert_eq!(rect(&rt, "sidebar-pane")[2], SIDEBAR);

    rt.update(|s, _| {
        s.workspace.open(Shows::Chat);
    });
    settle(&mut rt, &woken);
    rest(&mut rt);
    assert_eq!(rect(&rt, "sidebar-pane")[2], 0.0, "the sidebar gives its room up");
    let (list, page, chat) = (rect(&rt, "message-list"), rect(&rt, "reader"), rect(&rt, "assistant"));
    assert!(list[2] >= LIST && page[2] >= PAGE && chat[2] >= CHAT, "{list:?} {page:?} {chat:?}");
    assert!(list[0] + list[2] <= page[0] && page[0] + page[2] <= chat[0], "side by side");
    assert!(rt.state.sidebar.is_open(), "as the person left it, for when the assistant closes");

    rt.update(|s, _| s.close_pane(Shows::Chat));
    settle(&mut rt, &woken);
    rest(&mut rt);
    assert!(rt.presented("assistant").is_none());
    assert_eq!(rect(&rt, "sidebar-pane")[2], SIDEBAR);
}

#[test]
fn the_sidebar_docks_beside_the_assistant_once_the_page_reads_well_there() {
    for (width, sidebar) in [(WIDE.0, 0.0), (1287.0, 0.0), (1288.0, 184.0), (1400.0, SIDEBAR)] {
        let (rt, _woken) = asking_in((width, 760.0));
        assert_eq!(rect(&rt, "sidebar-pane")[2], sidebar, "at {width}");
    }
}

#[test]
fn panes_without_room_wait_in_the_top_bar_and_come_back_as_they_are_called() {
    let (mut rt, woken) = asking_in(NARROWEST);
    assert!(rt.presented("assistant").is_some() && rt.presented("reader").is_some());
    assert!(rt.presented("message-list").is_none(), "the list, used longest ago, is away");

    let list = rt.state.workspace.tab().pane_showing(Shows::List).expect("it is there yet");
    click(&mut rt, &woken, &list.key("pill"));
    rest(&mut rt);
    assert!(rt.presented("message-list").is_some());

    resize(&mut rt, &woken, (1440.0, 760.0));
    for shown in ["message-list", "reader", "assistant"] {
        assert!(rt.presented(shown).is_some(), "{shown}, with room for them all");
    }
}

#[test]
fn the_assistant_stays_with_its_tab() {
    let (mut rt, woken) = asking_in(WIDE);
    rt.update(|s, tx| {
        keys::run(s, Action::ShowCalendar, tx);
    });
    settle(&mut rt, &woken);
    rest(&mut rt);
    assert!(rt.presented("assistant").is_none(), "the calendar is in a tab of its own");
    rt.update(|s, tx| {
        keys::run(s, Action::ShowMail, tx);
    });
    settle(&mut rt, &woken);
    rest(&mut rt);
    assert!(rt.presented("assistant").is_some(), "there again with the mail");
}

#[test]
fn the_assistants_key_opens_and_closes_it_and_is_the_composers_while_a_message_is_written() {
    let (mut rt, woken) = asking_in(WIDE);
    assert_eq!(keys::offer(&rt.state, Action::Assistant).title, "Hide Assistant");
    press(&mut rt, Key::Command('j'), command());
    settle(&mut rt, &woken);
    assert!(!rt.state.shows_pane(Shows::Chat));
    let shown = keys::offer(&rt.state, Action::Assistant);
    assert_eq!((shown.title, shown.keys), ("Show Assistant", keys::ASSISTANT.keys));
    press(&mut rt, Key::Command('j'), command());
    settle(&mut rt, &woken);
    assert!(rt.state.shows_pane(Shows::Chat));

    // While a message is being written the key is Write with AI…'s, wherever the keyboard is.
    rt.update(|s, _| {
        s.close_pane(Shows::Chat);
        s.new_message();
    });
    settle(&mut rt, &woken);
    assert_eq!(keys::offer(&rt.state, Action::Assistant).keys, Keys::chords(&[]), "the menu bar shows it there");
    press(&mut rt, Key::Command('j'), command());
    settle(&mut rt, &woken);
    assert!(!rt.state.shows_pane(Shows::Chat), "the panel stays closed");
    assert!(rt.find("composer-1-assist-bar").is_some(), "the composer's assistant opens");
}

#[test]
fn a_sidebar_over_the_panes_stands_off_them_however_wide_the_window_is() {
    for size in [NARROWEST, WIDE] {
        let (mut rt, woken) = reading_in(size);
        rt.update(|app, _| {
            app.sidebar.set_open(false);
            match Room::now(app) {
                Room::Docked(_) => app.sidebar.peek(),
                Room::Over => app.floating_sidebar.peek(),
            }
        });
        settle(&mut rt, &woken);
        rest(&mut rt);
        let surface = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("pane-surface")).unwrap();
        let kit = &rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).kit;
        assert_eq!((surface.opacity, surface.fill), (1.0, kit.c.layer_01), "{size:?}: a step off the panes");
    }
}
