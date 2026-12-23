use ore_core::{AccountId, Provider, ServerError};
use rune::Runtime;

use super::*;
use crate::Kind;
use crate::tests::{
    ACCOUNT, ARCHIVE, HOLIDAYS, Host, OWN, TEAM, click, element, host, now, settle, shown, shows, window,
};

fn selected(rt: &Runtime<Host>, id: CalendarId) -> bool {
    rt.state.store.calendar(id).expect("the store has it").selected
}

/// Opens the context menu of calendar `id`, as a right-click on its row does.
fn right_click(rt: &mut Runtime<Host>, id: CalendarId) {
    rt.update(|host, _| {
        host.half.calendar_menu = Some(CalendarMenu { calendar: id, at: PointerPress { x: 120.0, y: 300.0 } })
    });
    settle(rt);
}

/// The window with `account` too, its calendars none and their status `status`.
fn with_account(status: Option<Status>) -> Runtime<Host> {
    let mut host = host(Kind::Week);
    let other = Account::new(AccountId(2), Provider::Gmail, "ploy@ore.example", "Ploy");
    if let Some(status) = status {
        host.statuses.insert(other.id, status);
    }
    host.accounts.push(other);
    window(host)
}

fn status_label(status: Status) -> Option<String> {
    let mut host = host(Kind::Week);
    host.statuses.insert(ACCOUNT, status);
    let rt = window(host);
    let key = "calendar-account-1-status";
    shown(&rt, key).then(|| element(&rt, key).label.or(element(&rt, key).help).unwrap_or_default())
}

#[test]
fn an_account_lists_its_calendars_under_its_address_and_the_hidden_ones_apart() {
    let rt = window(host(Kind::Week));
    assert!(shown(&rt, "calendar-account-1") && shows(&rt, "nok@ore.example"));
    for id in [OWN, TEAM, HOLIDAYS] {
        assert!(shown(&rt, &calendar_key(id)), "{id:?}");
    }
    assert!(shown(&rt, "calendars-hidden") && shows(&rt, "Hidden") && shows(&rt, "Old project"));
    assert!(shown(&rt, "calendar-4-show"), "the hidden calendar is put back from there");
    assert!(!shown(&rt, "calendars-not-connected"));
}

#[test]
fn a_calendar_the_person_can_only_read_carries_a_lock() {
    let rt = window(host(Kind::Week));
    assert!(shown(&rt, "calendar-3-read-only"));
    assert!(!shown(&rt, "calendar-1-read-only") && !shown(&rt, "calendar-2-read-only"));
}

#[test]
fn a_calendar_that_couldnt_be_read_says_why() {
    let mut host = host(Kind::Week);
    host.unread.insert(TEAM, ServerError::Garbled("The calendar sent something Ore couldn’t read.".to_owned()));
    let rt = window(host);
    let warned = rt
        .elements()
        .into_iter()
        .filter_map(|element| element.label)
        .any(|label| label == "Couldn’t be read: The calendar sent something Ore couldn’t read.");
    assert!(warned);
}

#[test]
fn a_press_on_a_calendar_hides_its_events_and_another_shows_them_again() {
    let mut rt = window(host(Kind::Week));
    let offsite = "event-2-Offsite-on-2026-12-10";
    assert!(shown(&rt, offsite));
    click(&mut rt, &calendar_key(TEAM));
    assert!(!selected(&rt, TEAM));
    assert!(!shown(&rt, offsite), "the team's events are hidden");
    assert!(shown(&rt, &calendar_key(TEAM)), "the calendar stays in the list");
    click(&mut rt, &calendar_key(TEAM));
    assert!(selected(&rt, TEAM));
    assert!(shown(&rt, offsite));
}

#[test]
fn a_read_only_calendar_is_shown_or_hidden_all_the_same() {
    let mut rt = window(host(Kind::Week));
    click(&mut rt, &calendar_key(HOLIDAYS));
    assert!(!selected(&rt, HOLIDAYS));
}

#[test]
fn a_hidden_calendar_is_put_back_in_the_list() {
    let mut rt = window(host(Kind::Week));
    click(&mut rt, "calendar-4-show");
    assert!(!rt.state.store.calendar(ARCHIVE).unwrap().hidden);
    assert!(!shown(&rt, "calendars-hidden"), "nothing is hidden any more");
    assert!(shown(&rt, &calendar_key(ARCHIVE)));
}

#[test]
fn the_menu_shows_one_calendar_alone_then_every_one_again() {
    let mut rt = window(host(Kind::Week));
    right_click(&mut rt, TEAM);
    click(&mut rt, "calendar-menu-only");
    assert_eq!(rt.state.half.calendar_menu, None, "the menu closes");
    assert!(selected(&rt, TEAM) && !selected(&rt, OWN) && !selected(&rt, HOLIDAYS));
    assert!(!selected(&rt, ARCHIVE), "a calendar hidden from the list is left alone");

    right_click(&mut rt, OWN);
    click(&mut rt, "calendar-menu-all");
    assert!(selected(&rt, TEAM) && selected(&rt, OWN) && selected(&rt, HOLIDAYS));
    assert!(!selected(&rt, ARCHIVE));
}

#[test]
fn the_menu_hides_a_calendar_from_the_list_but_never_the_accounts_own() {
    let mut rt = window(host(Kind::Week));
    right_click(&mut rt, OWN);
    assert!(shown(&rt, "calendar-menu-only"));
    assert!(!shown(&rt, "calendar-menu-hide"), "the account's own calendar stays in its list");
    rt.update(|host, _| host.half.dismiss());
    settle(&mut rt);
    assert!(!shown(&rt, "calendar-menu-only"), "dismissed with the calendar");

    right_click(&mut rt, TEAM);
    click(&mut rt, "calendar-menu-hide");
    assert!(rt.state.store.calendar(TEAM).unwrap().hidden);
    assert!(shown(&rt, "calendar-2-show"), "now among the hidden");
}

#[test]
fn a_calendars_menu_goes_once_the_calendar_leaves_the_list() {
    let mut rt = window(host(Kind::Week));
    right_click(&mut rt, TEAM);
    assert!(rt.state.half.is_asking());
    rt.update(|host, _| {
        let removed = vec!["team".to_owned()];
        let list = ore_calendar::store::CalendarList { calendars: Vec::new(), removed, complete: false, token: None };
        host.store.apply_calendar_list(ACCOUNT, list);
        crate::follow(host);
    });
    settle(&mut rt);
    assert_eq!(rt.state.half.calendar_menu, None);
    assert!(!rt.state.half.is_asking(), "nothing waits on a menu that can't show");
}

#[test]
fn an_account_in_step_shows_no_mark_and_one_held_back_says_why() {
    assert_eq!(status_label(Status::Updated(Some(now()))), None);
    assert_eq!(status_label(Status::Checking), Some("Reading calendars…".to_owned()));
    let failed = status_label(Status::Failed(ServerError::Refused("The calendar list is gone.".to_owned())));
    assert_eq!(failed.as_deref(), Some("The calendar list is gone."));
    let offline = Status::Paused { why: ServerError::Unavailable("No connection.".to_owned()), until: now() };
    assert_eq!(status_label(offline).as_deref(), Some("No connection. Ore tries again at 10:30."));
}

#[test]
fn an_account_waiting_for_sign_in_offers_the_way_to() {
    let mut host = host(Kind::Week);
    host.statuses.insert(ACCOUNT, Status::SignedOut);
    let mut rt = window(host);
    assert_eq!(element(&rt, "calendar-account-1-status").label.as_deref(), Some("Reconnect…"));
    click(&mut rt, "calendar-account-1-status");
    assert_eq!(rt.state.signing_in, [ACCOUNT]);
}

#[test]
fn an_account_without_calendars_is_listed_only_while_it_waits_for_sign_in() {
    let mut rt = with_account(Some(Status::SignedOut));
    assert!(shown(&rt, "calendars-not-connected") && shows(&rt, "Not Connected") && shows(&rt, "ploy@ore.example"));
    click(&mut rt, "calendar-account-2-sign-in");
    assert_eq!(rt.state.signing_in, [AccountId(2)]);

    for status in [None, Some(Status::Updated(None)), Some(Status::Checking)] {
        let rt = with_account(status.clone());
        assert!(!shown(&rt, "calendars-not-connected"), "{status:?}");
        assert!(!shows(&rt, "ploy@ore.example"), "{status:?}");
    }
}

#[test]
fn a_calendars_tick_stands_out_from_its_colour_however_pale() {
    let theme = ore_ui::Theme::ore();
    let k = &theme.scheme(true, ore_ui::Contrast::Standard, ore_ui::PaneStyle::Separate).kit;
    for grey in (0..=20).map(|step| step as f32 / 20.0) {
        let tint = rune::Color { r: grey, g: grey, b: grey, a: 1.0 };
        let (box_light, tick_light) = (tint.luminance() + 0.05, tick(tint, k).luminance() + 0.05);
        let contrast = box_light.max(tick_light) / box_light.min(tick_light);
        assert!(contrast > 2.99, "{contrast}:1 on {grey}");
    }
}
