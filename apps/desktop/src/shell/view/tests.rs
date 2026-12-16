use ore_core::selection::Event;
use ore_core::sync::Status;
use ore_core::{Account, Scope, Timestamp, fixture};
use ore_feature_calendar::Kind;
use ore_feature_overview as overview;
use ore_feature_workspace::{Adds, Shows};
use ore_ui::panes::GAP;
use ore_ui::space;
use rune::{Key, Mods, Runtime};

use crate::App;
use crate::app::Half;
use crate::testing::{click, demo, go_to, press, reading, rows, scene, settle, window};

/// Lets what moves come to rest, and draws it.
fn rest(rt: &mut Runtime<App>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn")).0
}

#[test]
fn panes_side_by_side_stand_off_the_windows_edges_and_one_alone_lies_on_the_window() {
    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);
    let stage = rect(&rt, "stage");
    let panes = rt.state.workspace.tab().panes();
    let [list, page] = panes else { panic!("a list and a page: {panes:?}") };
    let (list, page) = (list.id.key("pane"), page.id.key("pane"));
    let (left, right) = (rect(&rt, &list), rect(&rt, &page));
    assert_eq!(left[0], stage[0], "the sidebar's own edge is beside the first");
    assert_eq!(left[0] + left[2] + GAP, right[0]);
    assert_eq!(right[0] + right[2] + space::SM, stage[0] + stage[2], "the window shows past the last");
    assert_eq!(right[1] + right[3] + space::SM, stage[1] + stage[3], "and under them");

    go_to(&mut rt, &woken, Half::Calendar);
    rest(&mut rt);
    let calendar = rt.state.workspace.tab().focused().expect("the calendar's").id.key("pane");
    assert_eq!(rect(&rt, &calendar), rect(&rt, "stage"));
}

#[test]
fn the_welcome_offers_the_calendar_and_nothing_there_is_no_mail_for() {
    let (mut rt, woken) = window(scene("welcome"));
    settle(&mut rt, &woken);
    assert!(rt.state.welcomes());

    for key in ["get-mail", "add", "new-tab", "home"] {
        assert!(rt.presented(key).is_none(), "no {key} before there is mail");
    }
    assert!(rt.presented("space-calendar").is_some(), "the calendar is a press away");
}

#[test]
fn while_nothing_is_chosen_the_page_is_home_and_a_message_opened_takes_its_place() {
    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);
    assert!(rt.state.selection.is_empty());
    assert!(rt.presented("reader").is_none(), "no reader while nothing is chosen");
    let home = rect(&rt, "home");

    let first = rows(&rt.state)[0];
    click(&mut rt, &woken, &format!("message-{}", first.0));
    rest(&mut rt);
    assert_eq!(rt.state.selection.open(), Some(first));
    assert_eq!(rect(&rt, "reader"), home, "the reader where home was");
    assert!(rt.presented("home").is_none());
}

#[test]
fn at_a_glance_opens_beside_the_mail_and_a_press_on_it_opens_its_message() {
    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);
    rt.update(|app, _| app.add(Adds::Pane(Shows::Glance)));
    settle(&mut rt, &woken);
    rest(&mut rt);

    let waits = overview::glance(&rt.state).writers[0].newest;
    click(&mut rt, &woken, &format!("overview-person-{}", waits.0));
    rest(&mut rt);
    assert_eq!(rt.state.selection.open(), Some(waits), "open, as a press on its row opens it");
    assert!(rt.state.store.message(waits).is_some_and(|message| message.is_read()), "and read by being opened");
    assert!(rt.presented("reader").is_some() && rt.presented("overview").is_some(), "side by side");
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
    go_to(&mut rt, &woken, Half::Calendar);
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
fn the_list_keeps_its_width_and_its_place_as_the_page_turns_from_home_to_the_reader_and_back() {
    let mut app = demo();
    app.open_scope(Scope::AllMail);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    assert!(rt.state.selection.is_empty());
    assert!(rt.presented("home").is_some() && rt.presented("reader").is_none());
    let list = rect(&rt, "message-list");
    assert!(list[2] < rect(&rt, "home")[2], "the list at its share beside the page: {list:?}");

    // Scrolled down, as the person reads further down the list.
    let [x, y, w, h] = list;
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
    assert!(rt.presented("reader").is_some() && rt.presented("home").is_none(), "the reader in its place");
    assert_eq!(rect(&rt, "message-list"), list, "the list as it was");
    assert_eq!(rect(&rt, &row)[1], before[1], "the row chosen where it was, under the pointer");

    // ⌘-click on it takes it out of what is chosen, leaving nothing.
    let open = rt.state.selection.open().expect("the row clicked is open");
    rt.update(|app, _| app.choose(Event::Toggle(open)));
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(rt.state.selection.is_empty());
    assert!(rt.presented("home").is_some() && rt.presented("reader").is_none(), "home again");
    assert_eq!(rect(&rt, "message-list"), list);
    assert_eq!(rect(&rt, &row)[1], before[1], "the list where it was");
}

#[test]
fn escape_closes_the_open_message_at_once_and_home_fades_up_in_its_place() {
    let (app, open) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let reader = rect(&rt, "reader");
    let list = rect(&rt, "message-list");
    let row = format!("message-{}", open.0);
    let before = rect(&rt, &row);

    press(&mut rt, Key::Escape, Mods::default());
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("reader").is_none(), "gone at once, never lying over what comes");
    let (coming, opacity) = rt.presented("home").expect("home in its place");
    assert_eq!(coming, reader, "where the reader stood");
    assert!(opacity < 1.0, "fading up: {opacity}");

    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented("home").map(|(_, opacity)| opacity), Some(1.0));
    assert_eq!(rect(&rt, "message-list"), list, "the list as it was");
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

    go_to(&mut rt, &woken, Half::Calendar);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("get-mail").is_none(), "the mail's button goes with the mail");
    assert_eq!(rect(&rt, "calendar-refresh"), get_mail, "the calendar's own where it stood");
    assert!(on(&rt, "calendar-refresh"));
}

#[test]
fn the_bar_over_the_reader_says_the_subject_once_it_has_scrolled_out_of_sight() {
    let (app, open) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let subject = app.store.message(open).unwrap().display_subject().to_owned();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let [x, y, w, h] = rect(&rt, "reader");
    let scroll = |rt: &mut Runtime<App>, by: f32| {
        rt.wheel(x + w / 2.0, y + h / 2.0, by);
        // The frame that scrolls it out of sight, then the one whose bar says it.
        rest(rt);
        rest(rt);
    };
    // The bar is between the panes' top and the page's.
    let bar = rect(&rt, "stage")[1]..y;
    let said = |rt: &Runtime<App>| {
        rt.elements().iter().any(|e| !e.exiting && bar.contains(&e.rect[1]) && e.text.as_deref() == Some(&*subject))
    };
    assert!(!said(&rt), "the page says it, larger");
    scroll(&mut rt, -h);
    assert!(said(&rt));
    scroll(&mut rt, 4.0 * h);
    assert!(!said(&rt), "back in sight");
}
