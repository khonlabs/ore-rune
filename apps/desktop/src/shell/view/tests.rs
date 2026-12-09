use ore_core::selection::Event;
use ore_core::sync::Status;
use ore_core::{Account, Scope, Timestamp, fixture};
use ore_feature_calendar::Kind;
use rune::{Key, Mods, Pick, Runtime};

use crate::App;
use crate::app::Half;
use crate::testing::{click, demo, press, reading, rows, settle, tap_tab, window};

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn")).0
}

#[test]
fn the_wash_lies_along_the_top_of_the_surface_from_behind_the_toolbar() {
    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);

    let [x, y, w, h] = rect(&rt, "wash");
    let [toolbar_x, toolbar_y, toolbar_w, _] = rect(&rt, "toolbar");
    assert_eq!([x, y, w], [toolbar_x, toolbar_y, toolbar_w]);
    assert_eq!(h, ore_ui::wash::DEPTH);

    // The toolbar's controls draw over it.
    let [x, y, w, h] = rect(&rt, "halves");
    let drawn = rt.element_at(x + w / 2.0, y + h / 2.0).expect("something is drawn there");
    assert!(drawn.path().contains("halves"), "{drawn:?}");
}

#[test]
fn what_lies_over_the_wash_still_takes_presses() {
    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);

    let [x, y, w, h] = rect(&rt, "message-search");
    let field =
        rt.element_at_with(x + w / 2.0, y + h / 2.0, Pick::new().interactive(true)).expect("the field is there");
    assert!(field.path().contains("message-search"), "{field:?}");

    tap_tab(&mut rt, "Calendar");
    assert_eq!(rt.state.half, Half::Calendar);
}

#[test]
fn the_sidebars_toggle_stays_past_the_traffic_lights_whether_the_sidebar_is_open_or_closed() {
    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);
    let open = rect(&rt, "sidebar-toggle");

    click(&mut rt, &woken, "sidebar-toggle");
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.sidebar.is_open());
    // Under the pointer still, to open the sidebar again where it closed it.
    assert_eq!(rect(&rt, "sidebar-toggle"), open);

    click(&mut rt, &woken, "sidebar-toggle");
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(rt.state.sidebar.is_open());
    assert_eq!(rect(&rt, "sidebar-toggle"), open);
}

/// The window made `width` points wide, its height kept, and drawn so.
fn resize(rt: &mut Runtime<App>, width: f32) {
    rt.set_viewport((width, crate::SIZE.1), 2.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

#[test]
fn the_calendar_header_folds_its_views_into_a_menu_before_it_cuts_the_title_short() {
    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);
    tap_tab(&mut rt, "Calendar");
    settle(&mut rt, &woken);
    assert!(rt.presented("calendar-views/segment0").is_some(), "the views as tabs, the window as wide as it opens");
    let whole = rect(&rt, "calendar-title")[2];

    resize(&mut rt, 900.0);
    assert!(rt.presented("calendar-views/segment0").is_none());
    assert!(rt.presented("calendar-view-button").is_some(), "the views folded into one menu");
    assert_eq!(rect(&rt, "calendar-title")[2], whole, "the title whole still");
    let [x, _, w, _] = rect(&rt, "calendar-heading");
    assert!(x + w <= rect(&rt, "calendar-navigation")[0], "the heading clear of the arrows");

    click(&mut rt, &woken, "calendar-view-button");
    assert!(rt.state.calendar.half.is_asking(), "the menu open");
    click(&mut rt, &woken, "calendar-view-month");
    assert_eq!(rt.state.calendar.half.browsing().kind(), Kind::Month);
    assert!(!rt.state.calendar.half.is_asking(), "the menu closed");

    resize(&mut rt, crate::SIZE.0);
    assert!(rt.presented("calendar-views/segment2").is_some(), "the tabs again, Month among them");
    assert!(rt.presented("calendar-view-button").is_none());

    resize(&mut rt, 900.0);
    click(&mut rt, &woken, "calendar-view-button");
    resize(&mut rt, crate::SIZE.0);
    assert!(rt.presented("calendar-view-week").is_some(), "the menu open stays, the window grown wide");
    click(&mut rt, &woken, "calendar-view-week");
    assert!(!rt.state.calendar.half.is_asking(), "closed, the keys move the calendar again");
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("calendar-views/segment1").is_some(), "then the tabs");
}

#[test]
fn with_nothing_chosen_the_list_takes_the_whole_width_and_a_row_chosen_stays_where_it_was() {
    let mut app = demo();
    app.open_scope(Scope::AllMail);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    assert!(rt.state.selection.is_empty());
    assert!(rt.presented("reader").is_none(), "no reader while nothing is chosen");
    assert_eq!(rect(&rt, "message-list")[2], rect(&rt, "list-reader")[2], "the list as wide as the mail's half");

    // Scrolled down, as the person reads further down the list.
    let [x, y, w, h] = rect(&rt, "message-list");
    rt.wheel(x + w / 2.0, y + h / 2.0, -h / 2.0);
    rt.settle_all();
    rt.frame(1.0);
    let row = rows(&rt.state)
        .into_iter()
        .map(|id| format!("message-{}", id.0))
        .find(|key| rt.presented(key).is_some_and(|(row, _)| row[1] > y + h / 3.0 && row[1] + row[3] < y + h));
    let row = row.expect("a row down the list, whole on screen");
    let before = rect(&rt, &row);

    click(&mut rt, &woken, &row);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("reader").is_some(), "the reader beside the list");
    let list = rect(&rt, "message-list")[2];
    assert!(list < rect(&rt, "list-reader")[2] / 2.0, "the list at its share beside the reader: {list}");
    assert_eq!(rect(&rt, &row)[1], before[1], "the row chosen where it was, under the pointer");

    // ⌘-click on it takes it out of what is chosen, leaving nothing.
    let open = rt.state.selection.open().expect("the row clicked is open");
    rt.update(|app, _| app.choose(Event::Toggle(open)));
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(rt.state.selection.is_empty());
    assert!(rt.presented("reader").is_none());
    assert_eq!(rect(&rt, "message-list")[2], rect(&rt, "list-reader")[2], "the whole width again");
    assert_eq!(rect(&rt, &row)[1], before[1], "the list where it was");
}

#[test]
fn escape_slides_the_open_message_out_whole_and_leaves_the_list_where_it_was() {
    let (app, open) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let reader = rect(&rt, "reader");
    let row = format!("message-{}", open.0);
    let before = rect(&rt, &row);

    press(&mut rt, Key::Escape, Mods::default());
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
    let (leaving, opacity) = rt.presented("reader").expect("still drawn, on its way out");
    assert!(leaving[0] > reader[0] + 1.0, "carried out on the edge: {leaving:?} {reader:?}");
    assert_eq!(leaving[2], reader[2], "as wide as it was");
    assert_eq!(opacity, 1.0, "whole, never fading over the list");

    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("reader").is_none(), "gone once the edge has carried it out");
    assert_eq!(rect(&rt, "message-list")[2], rect(&rt, "list-reader")[2], "the list as wide as the mail's half");
    assert_eq!(rect(&rt, &row)[1], before[1], "the row it was where it was");
}

/// Whether the toolbar's `key` can be pressed: a button that is off takes no focus.
fn on(rt: &Runtime<App>, key: &str) -> bool {
    let button = rt.elements().into_iter().find(|element| !element.exiting && element.key.as_deref() == Some(key));
    button.unwrap_or_else(|| panic!("{key} is in the toolbar")).focusable
}

#[test]
fn get_mail_in_the_toolbar_checks_every_server_now() {
    let mut app = demo();
    app.add_demo_account();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    assert!(on(&rt, "get-mail"));
    assert!(!rt.state.is_checking_mail(), "in step since the first check");

    let first = updated(&rt);
    assert_eq!(first.len(), 1, "the demo account alone has a server");
    rt.click("get-mail");
    settle(&mut rt, &woken);
    assert!(!rt.state.is_checking_mail(), "in step again");
    let again = updated(&rt);
    assert!(again[0] > first[0], "the press checked the server, after the check Ore opened with");

    // A server in memory can answer a whole check within the frame after the press: what the
    // toolbar shows is read as the check is asked for, before any frame takes in its answers.
    rt.update(|app, _| {
        assert!(app.get_mail());
        assert!(app.is_checking_mail(), "checking from the moment it is asked");
    });
    settle(&mut rt, &woken);
    assert!(!rt.state.is_checking_mail());
}

/// When each account kept in step with a server was last in step with it.
fn updated(rt: &Runtime<App>) -> Vec<Timestamp> {
    let accounts = rt.state.store.accounts().iter();
    let at = |account: &Account| match rt.state.account_status(account.id) {
        Some(Status::Updated(at)) => at,
        _ => None,
    };
    accounts.filter_map(at).collect()
}

#[test]
fn get_mail_is_off_while_no_account_has_a_server_ore_reaches() {
    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);
    assert!(!rt.state.can_get_mail(), "the fixture's accounts are kept here alone");
    assert!(!on(&rt, "get-mail"));
}

#[test]
fn get_mail_and_refresh_calendars_stand_in_one_place_whichever_half_shows() {
    let mut app = demo();
    app.add_demo_account();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let get_mail = rect(&rt, "get-mail");

    tap_tab(&mut rt, "Calendar");
    settle(&mut rt, &woken);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("get-mail").is_none(), "the mail's button goes with the mail");
    assert_eq!(rect(&rt, "calendar-refresh"), get_mail, "the calendar's own where it stood");
    assert!(on(&rt, "calendar-refresh"));
}
