use jiff::civil::{Date, Weekday, date};
use ore_calendar::calendar::CalendarId;
use ore_calendar::event::EventId;

use super::*;

const SUNDAY_WEEKS: Weeks = Weeks { first: Weekday::Sunday, weekends: true };
const WORK_WEEKS: Weeks = Weeks { first: Weekday::Sunday, weekends: false };

/// Wednesday 9 December 2026.
fn today() -> Date {
    date(2026, 12, 9)
}

fn standup() -> EventId {
    EventId { calendar: CalendarId(1), event: "standup".into(), instance: None }
}

fn browsing(kind: Kind) -> Browsing {
    Browsing::new(kind, today(), SUNDAY_WEEKS)
}

#[test]
fn the_calendar_opens_on_today_with_nothing_picked() {
    let browsing = browsing(Kind::Week);
    assert_eq!((browsing.kind(), browsing.anchor(), browsing.today()), (Kind::Week, today(), today()));
    assert_eq!(browsing.picked(), None);
    assert_eq!(browsing.aside(), &Aside::Nothing);
    assert_eq!(browsing.page(), &Page::new(Kind::Week, today(), SUNDAY_WEEKS));
}

#[test]
fn a_step_moves_the_page_and_lets_go_of_what_was_picked_on_it() {
    let mut browsing = browsing(Kind::Week);
    browsing.pick(Some(standup()));
    browsing.step(1);
    assert_eq!(browsing.anchor(), date(2026, 12, 16));
    assert_eq!(browsing.picked(), None);

    browsing.pick(Some(standup()));
    browsing.step(0);
    assert_eq!(browsing.picked(), Some(&standup()), "no step, no new page");
    browsing.go_to(today());
    assert_eq!((browsing.anchor(), browsing.picked()), (today(), None));
}

#[test]
fn going_to_a_day_on_the_page_keeps_the_pick_and_one_off_it_lets_it_go() {
    let mut browsing = browsing(Kind::Week);
    browsing.pick(Some(standup()));
    browsing.go_to(date(2026, 12, 11));
    assert_eq!(browsing.picked(), Some(&standup()));
    assert_eq!(browsing.anchor(), date(2026, 12, 11));
    browsing.go_to(date(2026, 12, 25));
    assert_eq!(browsing.picked(), None);

    // December's page ends on Saturday 2 January, the first days of the month after.
    let mut month = self::browsing(Kind::Month);
    month.pick(Some(standup()));
    month.go_to(date(2026, 12, 20));
    assert_eq!(month.picked(), Some(&standup()), "the same page");
    month.go_to(date(2027, 1, 2));
    assert_eq!(month.page(), &Page::new(Kind::Month, date(2027, 1, 2), SUNDAY_WEEKS), "January's page");
    assert_eq!(month.picked(), None, "a day on December's page, but January's is another");
}

#[test]
fn another_view_is_said_once_and_starts_with_nothing_picked_or_listed() {
    let mut browsing = browsing(Kind::Month);
    browsing.pick(Some(standup()));
    browsing.list_day(date(2026, 12, 11));
    assert_eq!(browsing.aside(), &Aside::Day(date(2026, 12, 11)));
    assert!(!browsing.show(Kind::Month), "the same view is no change to keep");
    assert!(browsing.show(Kind::Day));
    assert_eq!(browsing.kind(), Kind::Day);
    assert_eq!(browsing.anchor(), today(), "around the same day");
    assert_eq!((browsing.picked(), browsing.aside()), (None, &Aside::Nothing));
}

#[test]
fn only_the_month_and_the_year_list_a_day_beside_them() {
    let mut week = browsing(Kind::Week);
    week.list_day(today());
    assert_eq!(week.aside(), &Aside::Nothing);

    let mut year = browsing(Kind::Year);
    year.list_day(today());
    assert_eq!(year.aside(), &Aside::Day(today()));
    year.close_aside();
    assert_eq!(year.aside(), &Aside::Nothing);
    year.list_day(today());
    year.go_to(date(2026, 3, 1));
    assert_eq!(year.aside(), &Aside::Nothing, "going elsewhere closes the list");
}

#[test]
fn scrolling_keeps_what_is_picked_and_the_day_listed_and_the_sidebar_follows() {
    let mut month = browsing(Kind::Month);
    month.pick(Some(standup()));
    month.list_day(today());
    month.scroll_to(date(2027, 1, 10), date(2027, 1, 31));
    assert_eq!((month.anchor(), month.month()), (date(2027, 1, 9), date(2027, 1, 1)));
    assert_eq!((month.picked(), month.aside()), (Some(&standup()), &Aside::Day(today())));
    assert_eq!(month.page().first(), date(2027, 1, 10));
}

#[test]
fn revealing_an_event_shows_its_day_in_a_view_that_draws_it() {
    let saturday = date(2026, 12, 12);
    let mut month = browsing(Kind::Month);
    month.reveal(standup(), saturday);
    assert_eq!((month.kind(), month.anchor(), month.picked()), (Kind::Day, saturday, Some(&standup())));
    assert_eq!(month.details(), Some(&standup()), "its details open");

    let mut work_week = Browsing::new(Kind::Week, today(), WORK_WEEKS);
    work_week.reveal(standup(), saturday);
    assert_eq!(work_week.kind(), Kind::Day, "a week without its weekends doesn't draw Saturday");
    let mut work_day = Browsing::new(Kind::Week, today(), WORK_WEEKS);
    work_day.reveal(standup(), date(2026, 12, 17));
    assert_eq!((work_day.kind(), work_day.picked()), (Kind::Week, Some(&standup())));

    let mut schedule = browsing(Kind::Schedule);
    schedule.reveal(standup(), date(2027, 2, 3));
    assert_eq!((schedule.kind(), schedule.anchor()), (Kind::Schedule, date(2027, 2, 3)));
}

#[test]
fn an_event_opened_shows_its_details_until_they_close_or_another_is_picked() {
    let mut browsing = browsing(Kind::Week);
    browsing.pick(Some(standup()));
    assert_eq!((browsing.picked(), browsing.details()), (Some(&standup()), None), "a pick alone opens nothing");
    browsing.open(standup());
    assert_eq!((browsing.picked(), browsing.details()), (Some(&standup()), Some(&standup())));
    assert!(browsing.close_details());
    assert_eq!((browsing.picked(), browsing.details()), (Some(&standup()), None), "closing keeps the pick");
    assert!(!browsing.close_details(), "nothing more to close");
    browsing.open(standup());
    browsing.pick(None);
    assert_eq!((browsing.picked(), browsing.details()), (None, None));
    browsing.open(standup());
    browsing.step(1);
    assert_eq!(browsing.details(), None, "another page closes them");
}

#[test]
fn a_new_day_moves_today_but_not_the_page() {
    let mut browsing = browsing(Kind::Day);
    assert!(!browsing.set_today(today()));
    assert!(browsing.set_today(date(2026, 12, 10)));
    assert_eq!((browsing.today(), browsing.anchor()), (date(2026, 12, 10), today()));
}

#[test]
fn new_weeks_make_a_page_of_other_days_again_and_leave_one_of_the_same_as_it_is() {
    let mut week = browsing(Kind::Week);
    week.pick(Some(standup()));
    week.set_weeks(SUNDAY_WEEKS);
    assert_eq!(week.picked(), Some(&standup()), "the same weeks change nothing");
    week.set_weeks(WORK_WEEKS);
    assert_eq!(week.picked(), None);
    assert_eq!(week.page().days().len(), 5);

    for kind in [Kind::Day, Kind::Month, Kind::Year] {
        let mut whole = browsing(kind);
        whole.open(standup());
        whole.set_weeks(WORK_WEEKS);
        assert_eq!(whole.details(), Some(&standup()), "the {kind:?} shows weekends all the same");
    }
}

#[test]
fn the_sidebar_browses_months_on_its_own_and_a_new_page_brings_it_back() {
    let mut browsing = browsing(Kind::Week);
    assert_eq!(browsing.month(), date(2026, 12, 1));
    browsing.browse_month(1);
    browsing.browse_month(1);
    assert_eq!(browsing.month(), date(2027, 2, 1));
    assert_eq!(browsing.anchor(), today(), "the page stays");
    browsing.browse_month(-3);
    assert_eq!(browsing.month(), date(2026, 11, 1));

    browsing.step(1);
    assert_eq!(browsing.month(), date(2026, 12, 1), "the page's month again");
    browsing.browse_month(1);
    browsing.go_to(date(2027, 3, 20));
    assert_eq!(browsing.month(), date(2027, 3, 1));
}
