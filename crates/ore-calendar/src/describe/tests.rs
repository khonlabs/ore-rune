use jiff::civil::{Date, Weekday, date};
use jiff::tz::TimeZone;

use super::{CUSTOM, describe, invitation_repeats, list, ordinal, repeats, weekday_list};
use crate::Rule;
use crate::calendar::CalendarId;
use crate::event::{Event, Series};
use crate::invitation::{Invitation, Method};
use crate::recurrence::Recurrence;
use crate::time::{EventTime, InstanceStart};

/// 7 December 2026 is a Monday.
const MONDAY: Date = date(2026, 12, 7);

fn words(written: &str) -> String {
    let rule: Rule = written.parse().unwrap();
    describe(&rule, MONDAY, &TimeZone::get("Asia/Bangkok").unwrap())
}

#[test]
fn daily_and_weekly_rules_read_as_google_calendar_says_them() {
    assert_eq!(words("FREQ=DAILY"), "Daily");
    assert_eq!(words("FREQ=DAILY;INTERVAL=3"), "Every 3 days");
    assert_eq!(words("FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR"), "Every weekday");
    assert_eq!(words("FREQ=WEEKLY;BYDAY=FR,TH,WE,TU,MO"), "Every weekday");
    assert_eq!(words("FREQ=WEEKLY"), "Weekly on Monday", "the start's day");
    assert_eq!(words("FREQ=WEEKLY;BYDAY=WE,MO;WKST=SU"), "Weekly on Monday and Wednesday");
    assert_eq!(words("FREQ=WEEKLY;INTERVAL=2;BYDAY=SU,MO,FR"), "Every 2 weeks on Monday, Friday and Sunday");
    assert_eq!(
        words("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TU,WE,TH,FR"),
        "Every 2 weeks on Monday, Tuesday, Wednesday, Thursday and Friday"
    );
    assert_eq!(words("FREQ=DAILY;BYDAY=MO,WE"), CUSTOM);
}

#[test]
fn monthly_and_yearly_rules_name_their_day() {
    assert_eq!(words("FREQ=MONTHLY"), "Monthly on day 7");
    assert_eq!(words("FREQ=MONTHLY;BYMONTHDAY=-1"), "Monthly on the last day");
    assert_eq!(words("FREQ=MONTHLY;INTERVAL=3;BYMONTHDAY=15"), "Every 3 months on day 15");
    assert_eq!(words("FREQ=MONTHLY;BYDAY=-1FR"), "Monthly on the last Friday");
    assert_eq!(words("FREQ=MONTHLY;BYDAY=2TU"), "Monthly on the second Tuesday");
    assert_eq!(words("FREQ=MONTHLY;BYMONTHDAY=-3"), CUSTOM);
    assert_eq!(words("FREQ=YEARLY"), "Annually on 7 December");
    assert_eq!(words("FREQ=YEARLY;BYMONTH=10;BYMONTHDAY=25"), "Annually on 25 October");
    assert_eq!(words("FREQ=YEARLY;INTERVAL=4;BYMONTH=11;BYDAY=1TU"), "Every 4 years on the first Tuesday of November");
    assert_eq!(words("FREQ=YEARLY;BYMONTH=1,7"), CUSTOM);
    assert_eq!(words("FREQ=YEARLY;BYMONTH=10"), "Annually on 7 October");
    // With no month, a day of the month is in the first day's, and a weekday counts through the year.
    assert_eq!(words("FREQ=YEARLY;BYMONTHDAY=7"), "Annually on 7 December");
    assert_eq!(words("FREQ=YEARLY;BYDAY=2MO"), CUSTOM);
    assert_eq!(words("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1"), CUSTOM);
}

#[test]
fn an_end_follows_the_pattern() {
    assert_eq!(words("FREQ=DAILY;COUNT=1"), "Daily, once");
    assert_eq!(words("FREQ=WEEKLY;COUNT=10"), "Weekly on Monday, 10 times");
    assert_eq!(words("FREQ=DAILY;UNTIL=20261231"), "Daily, until 31 December 2026");
    // 17:00 in UTC on the 31st is midnight on 1 January in Bangkok, the series' zone.
    assert_eq!(words("FREQ=DAILY;UNTIL=20261231T170000Z"), "Daily, until 1 January 2027");
    assert_eq!(words("FREQ=MONTHLY;BYSETPOS=1;BYDAY=MO;COUNT=2"), "Custom, 2 times");
}

#[test]
fn a_rule_that_ends_before_the_series_time_that_day_ends_the_day_before() {
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    let until = |written: &str| describe(&written.parse::<Rule>().unwrap(), MONDAY.at(9, 0, 0, 0), &bangkok);
    // Midnight in UTC is 07:00 in Bangkok, before that day's nine o'clock.
    assert_eq!(until("FREQ=DAILY;UNTIL=20261231T000000Z"), "Daily, until 30 December 2026");
    assert_eq!(until("FREQ=DAILY;UNTIL=20261231T020000Z"), "Daily, until 31 December 2026", "its last start");
    assert_eq!(until("FREQ=DAILY;UNTIL=20261231"), "Daily, until 31 December 2026");
}

#[test]
fn ordinals_and_lists_read_as_people_write_them() {
    assert_eq!([1, 5, -1, -2].map(ordinal), ["first", "fifth", "last", "second to last"]);
    assert_eq!([6, 11, 21, 22, 23, -3].map(ordinal), ["6th", "11th", "21st", "22nd", "23rd", "third to last"]);
    assert_eq!(list(&[]), "");
    assert_eq!(list(&["Nok"]), "Nok");
    assert_eq!(list(&["Nok", "Ploy"]), "Nok and Ploy");
    assert_eq!(weekday_list(vec![Weekday::Sunday, Weekday::Monday, Weekday::Sunday]), "Monday and Sunday");
}

#[test]
fn an_event_says_how_it_repeats_or_that_it_is_part_of_a_series() {
    let zone = TimeZone::get("Asia/Bangkok").unwrap();
    // 09:00 in Bangkok on Monday 7 December 2026.
    let start: jiff::Timestamp = "2026-12-07T02:00:00Z".parse().unwrap();
    let time = EventTime::timed(start, start + jiff::SignedDuration::from_hours(1), Some("Asia/Bangkok"));
    let mut event = Event::new(CalendarId(1), "standup", time);
    assert_eq!(repeats(&event, &zone), None, "a single event");
    let weekly = Recurrence { lines: vec!["RRULE:FREQ=WEEKLY;COUNT=4".to_owned()] };
    event.series = Series::Recurring(weekly);
    assert_eq!(repeats(&event, &zone).as_deref(), Some("Weekly on Monday, 4 times"));
    event.series = Series::Recurring(Recurrence { lines: vec!["RDATE:20261209T020000Z".to_owned()] });
    assert_eq!(repeats(&event, &zone).as_deref(), Some("Repeats"), "dates alone");
    for more in ["RRULE:FREQ=WEEKLY;BYDAY=FR", "EXRULE:FREQ=WEEKLY;INTERVAL=2"] {
        let lines = ["RRULE:FREQ=WEEKLY;BYDAY=MO", more].map(str::to_owned).to_vec();
        event.series = Series::Recurring(Recurrence { lines });
        assert_eq!(repeats(&event, &zone).as_deref(), Some(CUSTOM), "no one rule says it: {more}");
    }
    event.series = Series::Instance { series: "standup".to_owned(), start: InstanceStart::At(start) };
    assert_eq!(repeats(&event, &zone).as_deref(), Some("Part of a series"));
}

#[test]
fn an_invitation_says_how_its_event_repeats_counting_in_the_zone_it_was_written_in() {
    // 23:30 in New York on Sunday 6 December 2026: already Monday in Bangkok.
    let start: jiff::Timestamp = "2026-12-07T04:30:00Z".parse().unwrap();
    let time = EventTime::timed(start, start + jiff::SignedDuration::from_hours(1), Some("America/New_York"));
    let mut invitation = Invitation {
        method: Method::Request,
        uid: "call".to_owned(),
        instance: None,
        sequence: 0,
        title: "Late call".to_owned(),
        location: String::new(),
        details: String::new(),
        time,
        organizer: None,
        attendees: Vec::new(),
        recurrence: None,
        cancelled: false,
        zone: TimeZone::get("America/New_York").unwrap(),
        others: 0,
    };
    assert_eq!(invitation_repeats(&invitation), None, "it happens once");
    invitation.recurrence = Some(Recurrence { lines: vec!["RRULE:FREQ=WEEKLY".to_owned()] });
    assert_eq!(invitation_repeats(&invitation).as_deref(), Some("Weekly on Sunday"), "New York's day");
    invitation.instance = Some(InstanceStart::At(start));
    assert_eq!(invitation_repeats(&invitation).as_deref(), Some("Part of a series"));
}
