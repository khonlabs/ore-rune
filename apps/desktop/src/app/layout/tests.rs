use std::sync::Arc;

use ore_core::{Account, AccountId, Provider};
use ore_feature_workspace::{Pane, Shows};
use rune::prefs::Prefs;
use rune::{Runtime, WindowPlacement};

use super::*;
use crate::app::Outside;
use crate::app::fake_web::FakeWeb;
use crate::testing::{settle, window};

/// A screen 1440 by 900 pixels at twice the points, its top 50 under the menu bar, and the frame
/// a window there was left at.
const SCREEN: ((i32, i32), (u32, u32)) = ((0, 0), (1440, 900));
const WORK_AREA: ((i32, i32), (u32, u32)) = ((0, 50), (1440, 850));

fn placement(position: (i32, i32), size: (u32, u32)) -> WindowPlacement {
    WindowPlacement {
        position,
        content_position: position,
        content_size: size,
        scale: 2.0,
        display: Some(SCREEN),
        work_area: Some(WORK_AREA),
        ..WindowPlacement::default()
    }
}

fn reopened(placement: WindowPlacement) -> WindowPlacement {
    Frame::from(placement).placement()
}

#[test]
fn a_window_on_its_screen_opens_where_it_was() {
    let left = placement((100, 120), (1200, 700));
    assert_eq!(reopened(left), left);
}

#[test]
fn a_window_left_larger_than_its_screen_opens_fitted_onto_it() {
    let opened = reopened(placement((-200, 20), (2000, 1000)));
    assert_eq!(opened.content_size, (1440, 850));
    assert_eq!(opened.position, (0, 50));
    assert_eq!(opened.content_position, (0, 50));
}

#[test]
fn a_window_hanging_off_an_edge_moves_onto_its_screen_at_its_size() {
    let opened = reopened(placement((900, 600), (800, 500)));
    assert_eq!(opened.content_size, (800, 500));
    assert_eq!(opened.position, (640, 400), "its far edges meet the screen's");
}

#[test]
fn a_title_bar_above_the_content_counts_in_the_room_it_takes() {
    // A frame whose title bar is 30 pixels and whose borders are 8: its content is that much
    // smaller than the room it is given, and that much in from the frame.
    let left = WindowPlacement { content_position: (8, 30), ..placement((0, 0), (1600, 1000)) };
    let opened = reopened(left);
    assert_eq!(opened.content_size, (1432, 820));
    assert_eq!(opened.position, (0, 50));
    assert_eq!(opened.content_position, (8, 80));
}

#[test]
fn a_window_that_filled_its_screen_is_the_systems_to_fit() {
    let maximized = WindowPlacement { maximized: true, ..placement((0, 0), (2880, 1800)) };
    assert_eq!(reopened(maximized), maximized);
    let full_screen = WindowPlacement { full_screen: true, ..placement((0, 0), (2880, 1800)) };
    assert_eq!(reopened(full_screen), full_screen);
}

#[test]
fn a_window_whose_screen_said_nothing_of_its_room_opens_where_it_was() {
    let left = WindowPlacement { work_area: None, ..placement((-500, -500), (4000, 3000)) };
    assert_eq!(reopened(left), left);
}

#[test]
fn a_window_kept_in_the_dock_opens_shown() {
    let minimized = WindowPlacement { minimized: true, ..placement((100, 120), (1200, 700)) };
    assert!(!reopened(minimized).minimized);
}

#[test]
fn what_can_t_be_read_back_is_laid_out_as_ore_first_opens() {
    let standard = Layout::default();
    assert_eq!(Layout::kept(None, None, None), standard);
    let unreadable = Layout::kept(None, Some(f32::NAN), None);
    assert_eq!(unreadable, standard);
    assert!(standard.sidebar().is_open());
    assert_eq!(standard.sidebar().width(), SIDEBAR_WIDTH);
}

#[test]
fn the_sidebar_opens_at_its_width_within_its_range_and_hidden_if_it_was() {
    let wide = Layout { sidebar_width: 900.0, sidebar_shown: false, ..Layout::default() };
    let sidebar = wide.sidebar();
    assert_eq!(sidebar.width(), SIDEBAR_MAX);
    assert!(!sidebar.is_open());
    assert_eq!(sidebar.default_width(), SIDEBAR_WIDTH, "double-clicking its edge still returns it there");
}

#[test]
fn the_window_opens_laid_out_as_it_was_left() {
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
    assert_eq!(rt.state.opening_placement(), None, "a first launch opens where the system puts it");
    // With an account, the list shows, and the calendar beside it.
    rt.update(|app, _| {
        let account = Account::new(AccountId(1), Provider::Demo, "me@home.example", "Me");
        app.store.add_account(account, Vec::new()).unwrap();
        app.open_pane(Shows::Calendar);
    });
    settle(&mut rt, &woken);
    let left = placement((100, 80), (1200, 700));
    let before = list_width(&rt);
    rt.update(|app, tx| {
        app.placed(left, tx);
        let [list, calendar] = [Shows::List, Shows::Calendar].map(|shows| pane(app, shows).id);
        app.workspace.share(&[(list, 0.3), (calendar, 0.7)]);
        app.sidebar.set_width(300.0);
    });
    rt.update(|app, tx| app.close(tx));

    let (mut next, woken) = window(open());
    settle(&mut next, &woken);
    assert_eq!(next.state.opening_placement(), Some(left));
    let [list, calendar] =
        [Shows::List, Shows::Calendar].map(|shows| next.state.workspace.tab().span(&pane(&next.state, shows)));
    assert!((list / (list + calendar) - 0.3).abs() < 0.001);
    assert_eq!(next.state.sidebar.width(), 300.0);
    assert!(list_width(&next) < before, "the list takes its narrower share");
}

/// The pane of `shows` in the tab that shows.
fn pane(app: &App, shows: Shows) -> Pane {
    app.workspace.tab().panes().find(|pane| pane.shows == shows).expect("it has one").clone()
}

/// How wide the message list is laid out.
fn list_width(rt: &Runtime<App>) -> f32 {
    let list = rt.elements().into_iter().find(|element| element.key.as_deref() == Some("message-list"));
    list.expect("the message list").rect[2]
}
