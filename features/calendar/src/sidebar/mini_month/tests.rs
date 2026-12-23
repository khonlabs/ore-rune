use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_calendar::store::EventPage;
use ore_ui::{Contrast, PaneStyle};
use rune::{Color, ElementInfo, Runtime};

use super::*;
use crate::Kind;
use crate::sidebar::calendar_key;
use crate::tests::{Host, TEAM, all_day, click, element, host, settle, shown, store, window};

/// What day `day`'s circle holds: its number, and a dot when it has events.
fn circle(rt: &Runtime<Host>, day: Date) -> (ElementInfo, Vec<ElementInfo>) {
    let elements = rt.elements();
    let key = format!("mini-month-{day}");
    let cell = elements.iter().position(|element| element.key.as_deref() == Some(key.as_str())).expect("shown");
    let circle = elements.iter().position(|element| element.parent == Some(cell)).expect("its circle");
    let inside = elements.iter().filter(|element| element.parent == Some(circle)).cloned().collect();
    (elements[circle].clone(), inside)
}

fn fill(rt: &Runtime<Host>, day: Date) -> Color {
    circle(rt, day).0.fill
}

fn has_dot(rt: &Runtime<Host>, day: Date) -> bool {
    circle(rt, day).1.len() > 1
}

fn title(rt: &Runtime<Host>) -> String {
    element(rt, "mini-month-title").text.unwrap_or_default()
}

fn busy_days(host: &Host, declined: bool) -> std::rc::Rc<crate::busyness::Counts> {
    host.half.busy.month(&host.store, host.half.browsing().month(), &host.half.zone, declined)
}

fn busy(host: &Host, declined: bool) -> Vec<i8> {
    busy_days(host, declined).keys().map(|day| day.day()).collect()
}

#[test]
fn the_month_shows_its_own_days_in_weeks_from_the_persons_first_day() {
    let rt = window(host(Kind::Week));
    assert_eq!(title(&rt), "December 2026");
    for day in 1..=31 {
        assert!(shown(&rt, &format!("mini-month-{}", date(2026, 12, day))), "{day}");
    }
    assert!(!shown(&rt, "mini-month-2026-11-30"), "the first week's Monday is November's");
    assert!(!shown(&rt, "mini-month-2027-01-01"));
    assert_eq!(element(&rt, "mini-month-2026-12-09").label.as_deref(), Some("Wed 9 Dec, today"));
}

#[test]
fn today_is_in_the_signal_colour_and_the_weeks_days_are_banded() {
    let rt = window(host(Kind::Week));
    let scheme = rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate);
    assert_eq!(fill(&rt, date(2026, 12, 9)), scheme.signal);
    for day in [7, 8, 10, 13] {
        assert_eq!(fill(&rt, date(2026, 12, day)), scheme.kit.c.hover, "{day} is on the page");
    }
    assert_eq!(fill(&rt, date(2026, 12, 14)).a, 0.0, "the next week isn't");

    let rt = window(host(Kind::Month));
    assert_eq!(fill(&rt, date(2026, 12, 8)).a, 0.0, "a month is a page of its own, not a band");
}

#[test]
fn the_pointer_on_a_day_shows_which_a_press_would_open() {
    let mut rt = window(host(Kind::Month));
    let hovered = |rt: &Runtime<Host>| circle(rt, date(2026, 12, 15)).0.effective_fill.is_some_and(|fill| fill.a > 0.0);
    assert!(!hovered(&rt));
    let [x, y, w, h] = element(&rt, "mini-month-2026-12-15").rect;
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    settle(&mut rt);
    assert!(hovered(&rt));
}

#[test]
fn days_with_events_carry_a_dot_but_today_says_enough() {
    let rt = window(host(Kind::Week));
    assert!(has_dot(&rt, date(2026, 12, 8)), "the standup");
    assert!(has_dot(&rt, date(2026, 12, 12)), "the late call runs past midnight");
    assert!(!has_dot(&rt, date(2026, 12, 7)), "where the person works is no event");
    assert!(!has_dot(&rt, date(2026, 12, 9)), "today");
    assert!(!has_dot(&rt, date(2026, 12, 20)));
}

#[test]
fn the_busy_days_are_the_shown_events_days_declined_ones_while_kept() {
    let host = host(Kind::Week);
    assert_eq!(busy(&host, true), [8, 9, 10, 11, 12]);
    assert_eq!(busy(&host, false), [8, 10, 11, 12], "the declined review leaves Wednesday free");
}

#[test]
fn an_event_longer_than_the_month_marks_only_the_months_days() {
    let mut host = host(Kind::Week);
    let term = all_day(TEAM, "Term", date(2026, 11, 20), date(2027, 1, 10));
    host.store.apply_events(EventPage { calendar: TEAM, events: vec![term], removed: Vec::new(), listing: None });
    let days = busy_days(&host, true);
    assert_eq!(days.len(), 31);
    let (first, last) = (days.keys().next().copied(), days.keys().next_back().copied());
    assert_eq!((first, last), (Some(date(2026, 12, 1)), Some(date(2026, 12, 31))));
}

#[test]
fn the_busy_days_follow_the_store_the_month_and_the_zone() {
    let mut host = host(Kind::Week);
    let before = busy_days(&host, true);
    assert!(std::rc::Rc::ptr_eq(&before, &busy_days(&host, true)), "kept while nothing changed");

    host.half.browsing_mut().browse_month(1);
    assert_eq!(busy(&host, true), [1], "New Year’s Day");

    host.store = store();
    let bangkok = ore_calendar::time::zone_named("Asia/Bangkok").unwrap();
    host.half.browsing_mut().browse_month(-1);
    host.half.keep_time(crate::tests::now(), bangkok);
    assert_eq!(busy(&host, true), [8, 9, 10, 11, 12], "the late call ends on Saturday morning in Bangkok too");
    host.half.keep_time(crate::tests::now(), TimeZone::UTC);
}

#[test]
fn the_arrows_browse_months_and_leave_the_page_where_it_is() {
    let mut rt = window(host(Kind::Week));
    click(&mut rt, "mini-month-next");
    assert_eq!(title(&rt), "January 2027");
    assert!(has_dot(&rt, date(2027, 1, 1)), "New Year’s Day");
    assert_eq!(rt.state.half.browsing().anchor(), date(2026, 12, 9));
    click(&mut rt, "mini-month-previous");
    click(&mut rt, "mini-month-previous");
    assert_eq!(title(&rt), "November 2026");
}

#[test]
fn the_calendars_listed_below_stay_in_place_from_month_to_month() {
    let mut rt = window(host(Kind::Month));
    let team = calendar_key(TEAM);
    let below = element(&rt, &team).rect;
    // From Monday, December 2026 has five weeks, February 2027 four and May 2027 six.
    for (on, month) in [(2, "February 2027"), (3, "May 2027")] {
        (0..on).for_each(|_| click(&mut rt, "mini-month-next"));
        assert_eq!(title(&rt), month);
        assert_eq!(element(&rt, &team).rect, below, "{month}");
    }
}

#[test]
fn a_press_on_a_day_goes_to_it_and_the_month_comes_along() {
    let mut rt = window(host(Kind::Week));
    click(&mut rt, "mini-month-next");
    click(&mut rt, "mini-month-2027-01-20");
    let browsing = rt.state.half.browsing();
    assert_eq!((browsing.kind(), browsing.anchor()), (Kind::Week, date(2027, 1, 20)));
    assert_eq!(title(&rt), "January 2027");
    assert_eq!(
        fill(&rt, date(2027, 1, 18)),
        rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).kit.c.hover,
        "its week is banded"
    );
}
