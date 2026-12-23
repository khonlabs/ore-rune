use jiff::civil::{Date, Weekday, date};
use jiff::tz::TimeZone;
use ore_calendar::time::start_of;

use super::*;

const SUNDAY_WEEKS: Weeks = Weeks { first: Weekday::Sunday, weekends: true };
const MONDAY_WEEKS: Weeks = Weeks { first: Weekday::Monday, weekends: true };
const WORK_WEEKS: Weeks = Weeks { first: Weekday::Sunday, weekends: false };

/// Wednesday 9 December 2026.
fn wednesday() -> Date {
    date(2026, 12, 9)
}

#[test]
fn views_are_known_by_the_names_they_are_kept_under_and_the_week_comes_first() {
    for kind in Kind::ALL {
        assert_eq!(Kind::named(kind.name()), Some(kind));
    }
    assert_eq!(Kind::named("agenda"), None);
    assert_eq!(Kind::named("days"), None, "the custom view an earlier Ore kept opens as the week");
    assert_eq!(Kind::default(), Kind::Week);
    assert!(Kind::Day.has_hours() && Kind::Week.has_hours() && !Kind::Month.has_hours());
}

#[test]
fn a_week_starts_on_the_persons_first_day_and_leaves_its_weekend_out_when_asked() {
    let sunday = Page::new(Kind::Week, wednesday(), SUNDAY_WEEKS);
    assert_eq!((sunday.first(), sunday.last()), (date(2026, 12, 6), date(2026, 12, 12)));
    let monday = Page::new(Kind::Week, wednesday(), MONDAY_WEEKS);
    assert_eq!((monday.first(), monday.last()), (date(2026, 12, 7), date(2026, 12, 13)));

    let work = Page::new(Kind::Week, wednesday(), WORK_WEEKS);
    assert_eq!(work.days().len(), 5);
    assert_eq!((work.first(), work.last()), (date(2026, 12, 7), date(2026, 12, 11)));
    assert!(work.contains(wednesday()));
    assert!(!work.contains(date(2026, 12, 12)), "Saturday is left out");
    assert!(!work.contains(date(2026, 12, 6)), "and so is Sunday");
}

#[test]
fn a_month_holds_its_whole_weeks_and_a_year_its_every_day() {
    let sunday = Page::new(Kind::Month, wednesday(), SUNDAY_WEEKS);
    assert_eq!((sunday.first(), sunday.last()), (date(2026, 11, 29), date(2027, 1, 2)));
    assert_eq!(sunday.days().len(), 35);
    let monday = Page::new(Kind::Month, wednesday(), MONDAY_WEEKS);
    assert_eq!((monday.first(), monday.last()), (date(2026, 11, 30), date(2027, 1, 3)));
    let without_weekends = Page::new(Kind::Month, wednesday(), WORK_WEEKS);
    assert_eq!(without_weekends.days().len(), 35, "only the week view leaves weekends out");

    assert_eq!(Page::new(Kind::Year, wednesday(), SUNDAY_WEEKS).days().len(), 365);
    let leap = Page::new(Kind::Year, date(2028, 6, 1), SUNDAY_WEEKS);
    assert_eq!((leap.first(), leap.last(), leap.days().len()), (date(2028, 1, 1), date(2028, 12, 31), 366));
}

#[test]
fn the_schedule_lists_four_weeks_from_the_day_and_steps_right_beside_them() {
    let page = Page::new(Kind::Schedule, date(2027, 3, 31), SUNDAY_WEEKS);
    assert_eq!((page.first(), page.last()), (date(2027, 3, 31), date(2027, 4, 27)));
    let (back, on) = (page.stepped(-1), page.stepped(1));
    assert_eq!(add_days(back.last(), 1), page.first());
    assert_eq!(add_days(page.last(), 1), on.first());
}

#[test]
fn steps_move_by_the_views_own_length() {
    let stepped = |kind, steps| Page::new(kind, wednesday(), SUNDAY_WEEKS).stepped(steps).anchor();
    assert_eq!(stepped(Kind::Day, -1), date(2026, 12, 8));
    assert_eq!(stepped(Kind::Week, 2), date(2026, 12, 23));
    assert_eq!(stepped(Kind::Month, 1), date(2027, 1, 9));
    assert_eq!(stepped(Kind::Year, -1), date(2025, 12, 9));
    assert_eq!(stepped(Kind::Schedule, 1), date(2027, 1, 6));

    let week = Page::new(Kind::Week, wednesday(), WORK_WEEKS);
    let next = week.stepped(1);
    assert_eq!((next.first(), next.last()), (date(2026, 12, 14), date(2026, 12, 18)));
    assert_eq!(next.weeks(), WORK_WEEKS, "a step makes its page the same way");
}

#[test]
fn a_step_past_a_shorter_month_comes_back_to_the_day_the_person_went_to() {
    let walked = |kind, from, steps: &[i32]| {
        let mut page = Page::new(kind, from, SUNDAY_WEEKS);
        let step = |&steps: &i32| {
            page = page.stepped(steps);
            page.anchor()
        };
        steps.iter().map(step).collect::<Vec<_>>()
    };
    let (january, february) = (date(2027, 1, 31), date(2027, 2, 28));
    assert_eq!(walked(Kind::Month, january, &[1, -1, 1, 1]), [february, january, february, date(2027, 3, 31)]);
    let years = [date(2029, 2, 28), date(2032, 2, 29)];
    assert_eq!(walked(Kind::Year, date(2028, 2, 29), &[1, 3]), years, "a leap day");
    assert_eq!(walked(Kind::Month, february, &[1]), [date(2027, 3, 28)], "the 28th is the day gone to");
}

#[test]
fn a_page_is_read_with_the_pages_either_side_of_it() {
    let zone = TimeZone::get("Asia/Bangkok").unwrap();
    let page = Page::new(Kind::Week, wednesday(), SUNDAY_WEEKS);
    assert_eq!(page.window(&zone).start, start_of(date(2026, 12, 6), &zone));
    assert_eq!(page.window(&zone).end, start_of(date(2026, 12, 13), &zone));
    let reading = page.reading_window(&zone);
    assert_eq!(reading.start, start_of(date(2026, 11, 29), &zone));
    assert_eq!(reading.end, start_of(date(2026, 12, 20), &zone));
}

#[test]
fn titles_name_the_page_and_subtitles_say_more_where_it_helps() {
    let today = wednesday();
    let day = Page::new(Kind::Day, today, SUNDAY_WEEKS);
    assert_eq!(day.title(), "9 December 2026");
    assert_eq!(day.subtitle(today).as_deref(), Some("Wednesday · Today"));
    assert_eq!(day.stepped(1).subtitle(today).as_deref(), Some("Thursday"));

    let week = Page::new(Kind::Week, today, SUNDAY_WEEKS);
    assert_eq!(week.title(), "December 2026");
    assert_eq!(week.subtitle(today).as_deref(), Some("Week 50"));
    assert_eq!(Page::new(Kind::Week, date(2026, 12, 1), SUNDAY_WEEKS).title(), "Nov – Dec 2026");
    assert_eq!(Page::new(Kind::Week, date(2026, 12, 31), SUNDAY_WEEKS).title(), "Dec 2026 – Jan 2027");

    let month = Page::new(Kind::Month, today, SUNDAY_WEEKS);
    assert_eq!((month.title(), month.subtitle(today)), ("December 2026".to_owned(), None));
    let year = Page::new(Kind::Year, today, SUNDAY_WEEKS);
    assert_eq!((year.title(), year.subtitle(today)), ("2026".to_owned(), None));

    let schedule = Page::new(Kind::Schedule, today, SUNDAY_WEEKS);
    assert_eq!(schedule.title(), "Dec 2026 – Jan 2027");
    assert_eq!(schedule.subtitle(today).as_deref(), Some("From Wed 9 Dec"));
    assert_eq!(Page::new(Kind::Schedule, date(2027, 2, 1), SUNDAY_WEEKS).title(), "February 2027");
}
