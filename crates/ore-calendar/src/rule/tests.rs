use jiff::civil::{Date, Weekday, date, datetime};

use super::{Ends, Frequency, NthWeekday, Rule, Until};

fn read(written: &str) -> Rule {
    written.parse().unwrap_or_else(|err| panic!("{written}: {err}"))
}

fn refused(written: &str) -> String {
    written.parse::<Rule>().expect_err(written).to_string()
}

#[test]
fn a_rule_reads_with_or_without_its_name_and_in_any_case() {
    let rule = read("RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;WKST=SU");
    assert_eq!(rule.frequency, Frequency::Weekly);
    assert_eq!(rule.interval, 2);
    assert_eq!(rule.weekdays, [NthWeekday::every(Weekday::Monday), NthWeekday::every(Weekday::Wednesday)]);
    assert_eq!(rule.week_start, Weekday::Sunday);
    assert_eq!(rule, read("freq=weekly;byday=mo,we;interval=2;wkst=su"));
}

#[test]
fn nth_weekdays_months_days_and_positions_read() {
    let rule = read("FREQ=MONTHLY;BYDAY=-1FR,+2TU;BYMONTHDAY=1,-1;BYSETPOS=-1");
    assert_eq!(rule.weekdays, [NthWeekday::nth(-1, Weekday::Friday), NthWeekday::nth(2, Weekday::Tuesday)]);
    assert_eq!(rule.month_days, [1, -1]);
    assert_eq!(rule.positions, [-1]);
    let yearly = read("FREQ=YEARLY;BYMONTH=2,8;BYWEEKNO=20;BYYEARDAY=-1,100");
    assert_eq!((yearly.months, yearly.weeks, yearly.year_days), (vec![2, 8], vec![20], vec![-1, 100]));
}

#[test]
fn a_rule_ends_after_a_count_or_on_a_day_an_instant_or_a_wall_clock_time() {
    assert_eq!(read("FREQ=DAILY").ends, Ends::Never);
    assert_eq!(read("FREQ=DAILY;COUNT=10").ends, Ends::After(10));
    assert_eq!(read("FREQ=DAILY;UNTIL=20261231").ends, Ends::On(Until::Date(date(2026, 12, 31))));
    let at = "2026-12-31T17:00:00Z".parse().unwrap();
    assert_eq!(read("FREQ=DAILY;UNTIL=20261231T170000Z").ends, Ends::On(Until::At(at)));
    let local = datetime(2026, 12, 31, 9, 0, 0, 0);
    assert_eq!(read("FREQ=DAILY;UNTIL=20261231T090000").ends, Ends::On(Until::Local(local)));
}

#[test]
fn a_rule_writes_back_as_it_reads_its_parts_in_one_order() {
    for written in [
        "FREQ=DAILY",
        "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE,FR;WKST=SU",
        "FREQ=MONTHLY;COUNT=5;BYDAY=-1FR",
        "FREQ=MONTHLY;UNTIL=20270101T000000Z;BYMONTHDAY=15",
        "FREQ=YEARLY;UNTIL=20300101;BYMONTH=3;BYDAY=2SU",
        "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
    ] {
        assert_eq!(read(written).to_string(), written);
    }
    assert_eq!(read("RRULE:byday=we;freq=weekly;interval=1").to_string(), "FREQ=WEEKLY;BYDAY=WE");
}

#[test]
fn a_calendars_own_parts_are_passed_over() {
    assert_eq!(read("FREQ=DAILY;X-NAME=whatever"), read("FREQ=DAILY"));
}

#[test]
fn rules_that_repeat_within_a_day_or_dont_make_sense_are_refused_saying_why() {
    assert_eq!(refused("FREQ=HOURLY"), "it repeats within a day");
    assert_eq!(refused("FREQ=DAILY;BYHOUR=9"), "it repeats within a day");
    assert_eq!(refused("BYDAY=MO"), "it says not how often it repeats");
    assert_eq!(refused("FREQ=DAILY;COUNT=2;UNTIL=20260101"), "it ends both after a count and on a day");
    assert_eq!(refused("FREQ=WEEKLY;BYDAY=1MO"), "only a monthly or yearly rule picks the nth weekday");
    assert_eq!(refused("FREQ=MONTHLY;BYWEEKNO=3"), "only a yearly rule repeats by week of the year");
    assert_eq!(refused("FREQ=WEEKLY;BYMONTHDAY=3"), "a weekly rule can’t repeat by day of the month");
    assert_eq!(refused("FREQ=MONTHLY;BYYEARDAY=3"), "only a yearly rule repeats by day of the year");
    assert_eq!(refused("FREQ=DAILY;BYMONTHDAY=0"), "BYMONTHDAY can’t be 0");
    assert_eq!(refused("FREQ=DAILY;BYMONTH=13"), "BYMONTH can’t be “13”");
    assert_eq!(refused("FREQ=DAILY;INTERVAL=0"), "INTERVAL can’t be “0”");
    assert_eq!(refused("FREQ=DAILY;BYDAY=XX"), "“XX” isn’t a weekday");
    assert_eq!(refused("FREQ=DAILY;UNTIL=soon"), "UNTIL can’t be “soon”");
    assert_eq!(refused("EXDATE:20260101"), "not a recurrence rule");
    assert_eq!(refused("FREQ=DAILY;COLOR=red"), "“COLOR” isn’t a part of a recurrence rule");
}

#[test]
fn a_part_named_in_other_letters_is_refused_not_cut_inside_a_letter() {
    assert_eq!(refused("FREQ=DAILY;€X=1"), "“€X” isn’t a part of a recurrence rule");
    assert_eq!(refused("FREQ=DAILY;xé=1"), "“xé” isn’t a part of a recurrence rule");
}

/// The first dates `written` gives a series that starts on `start`.
fn dates(written: &str, start: Date, count: usize) -> Vec<Date> {
    read(written).dates(start).take(count).collect()
}

#[test]
fn each_part_of_a_yearly_rule_narrows_what_the_others_name() {
    let start = date(2026, 1, 1);
    // The first Friday of the year, only when it is a 1st or a 2nd.
    let first_friday = dates("FREQ=YEARLY;BYMONTHDAY=1,2;BYDAY=1FR", start, 4);
    assert_eq!(first_friday, [start, date(2026, 1, 2), date(2027, 1, 1), date(2032, 1, 2)]);
    // A day of week 20 that is the 15th of a month.
    let in_a_week = dates("FREQ=YEARLY;BYWEEKNO=20;BYMONTHDAY=15", start, 3);
    assert_eq!(in_a_week, [start, date(2026, 5, 15), date(2028, 5, 15)]);
}

#[test]
fn a_yearly_day_with_no_month_named_is_in_the_month_it_starts_in() {
    // As Google Calendar gives a birthday kept on an Android phone, and shows it once a year.
    let birthday = dates("FREQ=YEARLY;WKST=MO;INTERVAL=1;BYMONTHDAY=25", date(2026, 3, 25), 3);
    assert_eq!(birthday, [2026, 2027, 2028].map(|year| date(year, 3, 25)));
}

#[test]
fn a_leap_day_on_a_chosen_weekday_comes_round_however_long_it_takes() {
    // Sunday 29 February 2032, then 2060, 2088 and, past 2100, which has none, 2128.
    let sundays = dates("FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29;BYDAY=SU", date(2032, 2, 29), 4);
    assert_eq!(sundays, [2032, 2060, 2088, 2128].map(|year| date(year, 2, 29)));
    assert_eq!(dates("FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30", date(2026, 2, 1), 9).len(), 1, "never again");
}
