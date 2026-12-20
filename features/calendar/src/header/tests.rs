use ore_core::sync::Status;
use ore_ui::{Contrast, PaneStyle};
use rune::{Cx, Env, Runtime};

use super::*;
use crate::tests::{ACCOUNT, Host, host};

/// What the title needs, and how wide the tabs stand, in the tests below.
const TITLE: f32 = 120.0;
const TABS: f32 = 300.0;

#[test]
fn the_views_stand_as_tabs_until_the_header_is_first_laid_out() {
    assert_eq!(Views::fitting(None, TITLE, TABS), Views::Tabs);
}

#[test]
fn the_views_stand_as_tabs_while_the_title_has_room_beside_them_to_read_whole() {
    assert_eq!(Views::fitting(Some(TITLE + TABS + 40.0), TITLE, TABS), Views::Tabs);
    assert_eq!(Views::fitting(Some(TITLE + TABS), TITLE, TABS), Views::Tabs, "just room");
    assert_eq!(Views::fitting(Some(TITLE + TABS - 0.25), TITLE, TABS), Views::Tabs, "as layout rounds");
}

#[test]
fn the_views_fold_into_a_menu_before_the_title_is_cut_short() {
    assert_eq!(Views::fitting(Some(TITLE + TABS - 1.0), TITLE, TABS), Views::Menu);
    assert_eq!(Views::fitting(Some(TABS), TITLE, TABS), Views::Menu);
}

/// Refresh Calendars on its own, as the toolbar holds it.
fn refresh(host: &Host, cx: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(host.dark, Contrast::of(cx), PaneStyle::Separate);
    row().child(refresh_button(host, scheme))
}

fn toolbar(host: Host) -> Runtime<Host> {
    let mut rt = Runtime::new(host, refresh, (200.0, 100.0), Env::default());
    rt.frame(0.0);
    rt
}

/// Whether Refresh Calendars can be pressed: a button that is off takes no focus.
fn on(rt: &Runtime<Host>) -> bool {
    let button = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(REFRESH_BUTTON));
    button.expect("Refresh Calendars is drawn").focusable
}

#[test]
fn refresh_calendars_asks_every_calendar_service_what_changed() {
    let mut rt = toolbar(host(Kind::Week));
    assert!(on(&rt));
    rt.click(REFRESH_BUTTON);
    assert_eq!(rt.state.refreshed, 1);
}

#[test]
fn refresh_calendars_is_off_while_ore_keeps_no_accounts_calendars_in_step() {
    let mut host = host(Kind::Week);
    host.statuses.clear();
    assert!(!on(&toolbar(host)));
}

#[test]
fn refresh_calendars_turns_into_a_loader_while_an_accounts_calendars_are_read_a_while() {
    let mut rt = toolbar(host(Kind::Week));
    let loader = format!("{REFRESH_BUTTON}/loader");
    rt.update(|host, _| {
        host.statuses.insert(ACCOUNT, Status::Checking);
    });
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
    let (_, opacity) = rt.presented(&loader).expect("the loader in the glyph's place");
    assert!(opacity > 0.99, "{opacity}");

    rt.update(|host, _| {
        host.statuses.insert(ACCOUNT, Status::Updated(None));
    });
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(rt.presented(&loader).is_none(), "gone once they are read");
}
