use std::sync::mpsc;

use ore_core::sync::Status;
use ore_core::{Account, Scope, Timestamp, fixture};
use ore_feature_calendar::Kind;
use ore_feature_overview as overview;
use ore_feature_sidebar as sidebar;
use ore_ui::surface::WELL_INSET;
use rune::{Key, Mods, Pick, Runtime};

use crate::App;
use crate::app::Half;
use crate::testing::{click, demo, go_to, press, reading, rows, scene, settle, window};

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn")).0
}

/// Lets what moves come to rest, and draws it.
fn rest(rt: &mut Runtime<App>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// `app` in a window as Ore opens it, come to rest.
fn opened(app: App) -> (Runtime<App>, mpsc::Receiver<()>) {
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    rest(&mut rt);
    (rt, woken)
}

/// Whether `outer` holds all of `inner`.
fn holds(outer: [f32; 4], inner: [f32; 4]) -> bool {
    let fits = |from: f32, len: f32, within: f32, room: f32| from >= within - 0.5 && from + len <= within + room + 0.5;
    fits(inner[0], inner[2], outer[0], outer[2]) && fits(inner[1], inner[3], outer[1], outer[3])
}

/// The key of `message`'s card on the board, or its row in the queue.
fn message(rt: &Runtime<App>, at: usize) -> String {
    format!("message-{}", rows(&rt.state)[at].0)
}

#[test]
fn the_rail_stands_beside_the_page_its_dock_in_the_middle_and_the_quiet_buttons_at_its_foot() {
    let (rt, _woken) = opened(demo());
    let rail = rect(&rt, "rail");
    assert_eq!([rail[0], rail[1], rail[2], rail[3]], [0.0, 0.0, 72.0, crate::SIZE.1], "down the window's edge");
    let page = rect(&rt, "main-pane");
    assert!(page[0] >= rail[2], "the page past it: {page:?}");

    let dock = rect(&rt, "dock");
    assert!(holds(rail, dock), "{dock:?}");
    assert_eq!(dock[0] + dock[2] / 2.0, rail[2] / 2.0, "in the rail's middle");
    // Every view across the accounts, the mailboxes, the calendar: top to bottom on the dock.
    let views = [Scope::AllInboxes, Scope::Flagged, Scope::AllSent, Scope::AllMail].map(sidebar::place_key);
    let places = views.iter().map(String::as_str).chain(["place-mailboxes", "place-calendar"]);
    let mut under = dock[1];
    for place in places {
        let at = rect(&rt, place);
        assert!(holds(dock, at) && at[1] >= under, "{place} on the dock, under the one before: {at:?}");
        under = at[1] + at[3];
    }

    let foot = rect(&rt, "rail-foot");
    assert!(foot[1] >= dock[1] + dock[3], "the foot under the dock");
    for quiet in ["add-account-button", "settings-button"] {
        assert!(holds(foot, rect(&rt, quiet)), "{quiet} at the rail's foot");
    }
}

/// Whether the dock's place `key` is in ink: the one the window is at.
fn in_ink(rt: &Runtime<App>, key: &str) -> bool {
    let place = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
    place.unwrap_or_else(|| panic!("{key} is on the dock")).fill.a > 0.5
}

#[test]
fn the_dock_goes_about_the_window_and_the_place_it_is_at_goes_back_to_its_board() {
    let (app, open) = reading(Scope::AllInboxes);
    let (mut rt, woken) = opened(app);
    let (inboxes, flagged) = (sidebar::place_key(Scope::AllInboxes), sidebar::place_key(Scope::Flagged));
    assert!(in_ink(&rt, &inboxes) && !in_ink(&rt, &flagged) && !in_ink(&rt, "place-calendar"));

    // Another place: its board.
    click(&mut rt, &woken, &flagged);
    rest(&mut rt);
    assert_eq!(rt.state.scope, Scope::Flagged);
    assert!(in_ink(&rt, &flagged) && !in_ink(&rt, &inboxes));
    assert!(rt.presented("reader").is_none() && rt.presented("overview").is_some(), "its board, nothing read");

    // The place the window is at, while a message of it is read: back to its board.
    let first = message(&rt, 0);
    click(&mut rt, &woken, &first);
    rest(&mut rt);
    assert!(rt.presented("reader").is_some());
    click(&mut rt, &woken, &flagged);
    rest(&mut rt);
    assert_eq!(rt.state.scope, Scope::Flagged);
    assert!(rt.presented("reader").is_none() && rt.presented("overview").is_some(), "the board again");

    // The calendar, and from it a place of the mail, which shows as it was left.
    click(&mut rt, &woken, &inboxes);
    click(&mut rt, &woken, &format!("message-{}", open.0));
    go_to(&mut rt, &woken, Half::Calendar);
    assert_eq!(rt.state.half, Half::Calendar);
    assert!(in_ink(&rt, "place-calendar") && !in_ink(&rt, &inboxes), "the calendar's place alone in ink");
    click(&mut rt, &woken, &inboxes);
    rest(&mut rt);
    assert_eq!((rt.state.half, rt.state.scope), (Half::Mail, Scope::AllInboxes));
    assert_eq!(rt.state.selection.open(), Some(open), "the message still open");
}

#[test]
fn while_nothing_is_read_the_page_is_the_board_every_message_a_card_under_what_heads_it() {
    let (rt, _woken) = opened(demo());
    assert!(rt.state.selection.is_empty());
    for gone in ["reader", "well", "aside", "back"] {
        assert!(rt.presented(gone).is_none(), "no {gone} while nothing is read");
    }
    let page = rect(&rt, "main-pane");
    let board = rect(&rt, "message-list");
    assert_eq!((board[0], board[2]), (page[0], page[2]), "the board across the page");

    let (lead, heading) = (rect(&rt, "overview"), rect(&rt, "message-list-heading"));
    let (first, second) = (rect(&rt, &message(&rt, 0)), rect(&rt, &message(&rt, 1)));
    assert!(lead[1] + lead[3] <= heading[1], "the scope at a glance, then its heading");
    assert!(heading[1] + heading[3] <= first[1], "then its mail");
    assert!(second[1] == first[1] && second[0] >= first[0] + first[2], "card beside card: {first:?}, {second:?}");
    assert_eq!((first[2], first[3]), (second[2], second[3]), "each as large as the other");
}

#[test]
fn a_press_on_who_waits_opens_their_message_on_the_stage_who_it_is_with_and_the_queue_beside_it() {
    let (mut rt, woken) = opened(demo());
    // What lies on the board takes presses.
    let waits = overview::glance(&rt.state).writers[0].newest;
    let face = format!("overview-person-{}", waits.0);
    let [x, y, w, h] = rect(&rt, &face);
    let pressed = rt.element_at_with(x + w / 2.0, y + h / 2.0, Pick::new().interactive(true)).expect("a face");
    assert!(pressed.path().contains(&face), "{pressed:?}");

    click(&mut rt, &woken, &face);
    rest(&mut rt);
    assert_eq!(rt.state.selection.open(), Some(waits), "open, as a press on its card opens it");
    assert!(rt.state.store.message(waits).is_some_and(|message| message.is_read()), "and read by being opened");
    assert!(rt.presented("overview").is_none(), "the board has made way");

    // The stage: a well sunk into the page, the reader on it.
    let page = rect(&rt, "main-pane");
    let (well, aside) = (rect(&rt, "well"), rect(&rt, "aside"));
    assert_eq!(well[0], page[0] + WELL_INSET, "the page shows beside the well");
    assert_eq!(well[1] + well[3], page[1] + page[3] - WELL_INSET, "and under it");
    assert_eq!(rect(&rt, "reader"), well, "the reader fills it");

    // Beside it, past the stage: who the message is with, over the list as a queue.
    assert!(well[0] + well[2] <= aside[0] && holds(page, aside), "{aside:?} past {well:?}");
    assert!(well[2] > aside[2], "the stage has the most of the page");
    let (profile, queue) = (rect(&rt, "reader-profile"), rect(&rt, "message-list"));
    assert!(holds(aside, profile) && holds(aside, queue));
    assert!(profile[1] + profile[3] <= queue[1], "the profile over the queue");
    assert!(holds(queue, rect(&rt, &format!("message-{}", waits.0))), "the open message's row in the queue");
}

#[test]
fn the_way_back_heads_the_toolbar_while_a_message_is_read_and_the_board_is_where_it_was_left() {
    let mut app = demo();
    app.open_scope(Scope::AllMail);
    let (mut rt, woken) = opened(app);
    assert!(rt.presented("back").is_none(), "nowhere to go back to from the board");

    // Scrolled down, as the person looks further down the board.
    let [x, y, w, h] = rect(&rt, "message-list");
    rt.wheel(x + w / 2.0, y + h / 2.0, -h / 2.0);
    rt.frame(1.0);
    rest(&mut rt);
    let card = rows(&rt.state)
        .into_iter()
        .map(|id| format!("message-{}", id.0))
        .find(|key| rt.presented(key).is_some_and(|(card, _)| card[1] > y + h / 3.0 && card[1] + card[3] < y + h));
    let card = card.expect("a card down the board, whole on screen");
    let before = rect(&rt, &card);

    click(&mut rt, &woken, &card);
    rest(&mut rt);
    assert!(rt.presented("reader").is_some());
    let back = rect(&rt, "back");
    assert!(back[0] + back[2] <= rect(&rt, "message-search")[0], "first in the toolbar, before the search");
    let named = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("back"));
    assert_eq!(named.and_then(|back| back.label).as_deref(), Some("Back to All Mail"));

    click(&mut rt, &woken, "back");
    rest(&mut rt);
    assert!(rt.state.selection.open().is_none(), "the message closed");
    assert!(rt.presented("reader").is_none() && rt.presented("back").is_none());
    assert_eq!(rect(&rt, &card), before, "the board where it was, the card under the pointer");
}

#[test]
fn escape_closes_the_open_message_at_once_and_the_board_fades_up_in_its_place() {
    let (app, _) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let (mut rt, _woken) = opened(app);
    let page = rect(&rt, "main-pane");

    press(&mut rt, Key::Escape, Mods::default());
    rt.frame(1.0 / 60.0);
    for gone in ["reader", "aside"] {
        assert!(rt.presented(gone).is_none(), "the {gone} gone at once, never lying over what comes");
    }
    let (coming, opacity) = rt.presented("message-list").expect("the board in their place");
    assert_eq!((coming[0], coming[2]), (page[0], page[2]), "across the page");
    assert!(opacity < 1.0, "fading up: {opacity}");

    rest(&mut rt);
    assert_eq!(rt.presented("message-list").map(|(_, opacity)| opacity), Some(1.0));
    assert!(rt.presented("overview").is_some());
}

#[test]
fn the_calendars_sidebar_toggle_stays_where_it_is_whether_the_sidebar_is_open_or_closed() {
    let (mut rt, woken) = opened(demo());
    assert!(rt.presented("sidebar-toggle").is_none(), "the mail's sidebar is called up from the dock");

    go_to(&mut rt, &woken, Half::Calendar);
    let open = rect(&rt, "sidebar-toggle");
    assert!(open[0] >= rect(&rt, "rail")[2], "on the page, past the rail");

    click(&mut rt, &woken, "sidebar-toggle");
    rest(&mut rt);
    assert!(!rt.state.sidebar.is_open());
    // Under the pointer still, to open the sidebar again where it closed it.
    assert_eq!(rect(&rt, "sidebar-toggle"), open);

    click(&mut rt, &woken, "sidebar-toggle");
    rest(&mut rt);
    assert!(rt.state.sidebar.is_open());
    assert_eq!(rect(&rt, "sidebar-toggle"), open);
}

/// The window made `width` points wide, its height kept, and drawn so.
fn resize(rt: &mut Runtime<App>, width: f32) {
    rt.set_viewport((width, crate::SIZE.1), 2.0);
    rest(rt);
}

/// A window the calendar's header has no room in for its views as tabs.
const TIGHT: f32 = 760.0;

#[test]
fn the_calendar_header_folds_its_views_into_a_menu_before_it_cuts_the_title_short() {
    let (mut rt, woken) = opened(demo());
    go_to(&mut rt, &woken, Half::Calendar);
    assert!(rt.presented("calendar-views/segment0").is_some(), "the views as tabs, the window as wide as it opens");
    let whole = rect(&rt, "calendar-title")[2];

    resize(&mut rt, TIGHT);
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

    resize(&mut rt, TIGHT);
    click(&mut rt, &woken, "calendar-view-button");
    resize(&mut rt, crate::SIZE.0);
    assert!(rt.presented("calendar-view-week").is_some(), "the menu open stays, the window grown wide");
    click(&mut rt, &woken, "calendar-view-week");
    assert!(!rt.state.calendar.half.is_asking(), "closed, the keys move the calendar again");
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("calendar-views/segment1").is_some(), "then the tabs");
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
fn the_welcome_has_the_page_to_itself_under_a_toolbar_without_the_mails_commands() {
    let (mut rt, woken) = window(scene("welcome"));
    settle(&mut rt, &woken);
    rest(&mut rt);
    assert!(holds(rect(&rt, "main-pane"), rect(&rt, "welcome")));
    for gone in ["back", "message-search", "get-mail", "new-message"] {
        assert!(rt.presented(gone).is_none(), "{gone} has no mail to act on");
    }
    assert!(rt.presented("dock").is_some(), "the way about stays");
}

#[test]
fn the_mails_commands_and_the_calendars_start_the_toolbar_each_in_its_half() {
    let mut app = demo();
    app.add_demo_account();
    let (mut rt, woken) = opened(app);
    let search = rect(&rt, "message-search");
    assert!(search[0] + search[2] <= rect(&rt, "get-mail")[0], "the search, then Get Mail");
    assert!(on(&rt, "get-mail"));

    go_to(&mut rt, &woken, Half::Calendar);
    for gone in ["message-search", "get-mail", "new-message"] {
        assert!(rt.presented(gone).is_none(), "{gone} goes with the mail");
    }
    assert!(on(&rt, "calendar-refresh"), "the calendar's own in their place");
}
