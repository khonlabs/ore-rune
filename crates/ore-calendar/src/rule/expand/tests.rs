//! Most of these are RFC 5545's own examples (§3.8.5.3), dates as it lists them.

use jiff::civil::{Date, date};

use crate::Rule;

/// The first `n` dates `written` repeats on from `start`.
fn first(written: &str, start: Date, n: usize) -> Vec<Date> {
    let rule: Rule = written.parse().unwrap();
    rule.dates(start).take(n).collect()
}

/// All the dates `written` repeats on from `start`: a rule that ends.
fn all(written: &str, start: Date) -> Vec<Date> {
    first(written, start, 1_000)
}

fn days(year: i16, month: i8, days: &[i8]) -> Vec<Date> {
    days.iter().map(|&day| date(year, month, day)).collect()
}

fn dates<const N: usize>(listed: [(i16, i8, i8); N]) -> Vec<Date> {
    listed.iter().map(|&(y, m, d)| date(y, m, d)).collect()
}

#[test]
fn daily_ten_times_and_every_other_day() {
    assert_eq!(all("FREQ=DAILY;COUNT=10", date(1997, 9, 2)), days(1997, 9, &[2, 3, 4, 5, 6, 7, 8, 9, 10, 11]));
    let every_other = first("FREQ=DAILY;INTERVAL=2", date(1997, 9, 29), 3);
    assert_eq!(every_other, dates([(1997, 9, 29), (1997, 10, 1), (1997, 10, 3)]));
}

#[test]
fn weekly_on_tuesday_and_thursday_for_five_weeks() {
    let mut expected = days(1997, 9, &[2, 4, 9, 11, 16, 18, 23, 25, 30]);
    expected.push(date(1997, 10, 2));
    assert_eq!(all("FREQ=WEEKLY;COUNT=10;WKST=SU;BYDAY=TU,TH", date(1997, 9, 2)), expected);
}

#[test]
fn every_other_week_on_monday_wednesday_and_friday() {
    let found = first("FREQ=WEEKLY;INTERVAL=2;WKST=SU;BYDAY=MO,WE,FR", date(1997, 9, 1), 10);
    let mut expected = days(1997, 9, &[1, 3, 5, 15, 17, 19, 29]);
    expected.extend(days(1997, 10, &[1, 3, 13]));
    assert_eq!(found, expected);
}

#[test]
fn the_week_start_decides_which_weeks_an_every_other_week_rule_skips() {
    let monday = all("FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=MO", date(1997, 8, 5));
    assert_eq!(monday, days(1997, 8, &[5, 10, 19, 24]));
    let sunday = all("FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=SU", date(1997, 8, 5));
    assert_eq!(sunday, days(1997, 8, &[5, 17, 19, 31]));
}

#[test]
fn a_weekly_rule_without_weekdays_repeats_on_the_starts() {
    assert_eq!(first("FREQ=WEEKLY", date(2026, 12, 2), 3), days(2026, 12, &[2, 9, 16]));
}

#[test]
fn the_start_is_the_first_occurrence_even_when_the_rule_wouldnt_pick_it() {
    assert_eq!(all("FREQ=WEEKLY;BYDAY=MO;COUNT=3", date(2026, 12, 2)), days(2026, 12, &[2, 7, 14]));
}

#[test]
fn monthly_on_the_first_friday_and_the_second_to_last_monday() {
    let fridays = all("FREQ=MONTHLY;COUNT=10;BYDAY=1FR", date(1997, 9, 5));
    let expected = dates([
        (1997, 9, 5),
        (1997, 10, 3),
        (1997, 11, 7),
        (1997, 12, 5),
        (1998, 1, 2),
        (1998, 2, 6),
        (1998, 3, 6),
        (1998, 4, 3),
        (1998, 5, 1),
        (1998, 6, 5),
    ]);
    assert_eq!(fridays, expected);

    let mondays = all("FREQ=MONTHLY;COUNT=6;BYDAY=-2MO", date(1997, 9, 22));
    let expected = dates([(1997, 9, 22), (1997, 10, 20), (1997, 11, 17), (1997, 12, 22), (1998, 1, 19), (1998, 2, 16)]);
    assert_eq!(mondays, expected);
}

#[test]
fn monthly_on_the_third_to_last_day_and_on_the_31st_skipping_short_months() {
    let found = first("FREQ=MONTHLY;BYMONTHDAY=-3", date(1997, 9, 28), 6);
    let expected = dates([(1997, 9, 28), (1997, 10, 29), (1997, 11, 28), (1997, 12, 29), (1998, 1, 29), (1998, 2, 26)]);
    assert_eq!(found, expected);

    let found = first("FREQ=MONTHLY", date(2026, 1, 31), 4);
    assert_eq!(found, dates([(2026, 1, 31), (2026, 3, 31), (2026, 5, 31), (2026, 7, 31)]));
}

#[test]
fn the_last_weekday_of_each_month_by_position() {
    let found = first("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1", date(1997, 9, 30), 7);
    let expected = dates([
        (1997, 9, 30),
        (1997, 10, 31),
        (1997, 11, 28),
        (1997, 12, 31),
        (1998, 1, 30),
        (1998, 2, 27),
        (1998, 3, 31),
    ]);
    assert_eq!(found, expected);
}

#[test]
fn every_friday_the_13th() {
    let found = first("FREQ=MONTHLY;BYDAY=FR;BYMONTHDAY=13", date(1997, 9, 2), 6);
    let expected = dates([(1997, 9, 2), (1998, 2, 13), (1998, 3, 13), (1998, 11, 13), (1999, 8, 13), (2000, 10, 13)]);
    assert_eq!(found, expected);
}

#[test]
fn yearly_in_june_and_july_and_on_days_of_the_year() {
    let found = all("FREQ=YEARLY;COUNT=10;BYMONTH=6,7", date(1997, 6, 10));
    let expected: Vec<Date> = (1997..=2001).flat_map(|year| [date(year, 6, 10), date(year, 7, 10)]).collect();
    assert_eq!(found, expected);

    let found = all("FREQ=YEARLY;COUNT=6;BYYEARDAY=1,100,200", date(1997, 1, 1));
    let expected = dates([(1997, 1, 1), (1997, 4, 10), (1997, 7, 19), (1998, 1, 1), (1998, 4, 10), (1998, 7, 19)]);
    assert_eq!(found, expected);
}

#[test]
fn yearly_on_the_20th_monday_and_the_monday_of_week_20() {
    let found = first("FREQ=YEARLY;BYDAY=20MO", date(1997, 5, 19), 3);
    assert_eq!(found, dates([(1997, 5, 19), (1998, 5, 18), (1999, 5, 17)]));
    let found = first("FREQ=YEARLY;BYWEEKNO=20;BYDAY=MO", date(1997, 5, 12), 3);
    assert_eq!(found, dates([(1997, 5, 12), (1998, 5, 11), (1999, 5, 17)]));
}

#[test]
fn every_thursday_in_march() {
    let found = first("FREQ=YEARLY;BYMONTH=3;BYDAY=TH", date(1997, 3, 13), 7);
    let mut expected = days(1997, 3, &[13, 20, 27]);
    expected.extend(days(1998, 3, &[5, 12, 19, 26]));
    assert_eq!(found, expected);
}

#[test]
fn a_birthday_on_the_29th_of_february_comes_in_leap_years_only() {
    let found = first("FREQ=YEARLY", date(2096, 2, 29), 3);
    assert_eq!(found, dates([(2096, 2, 29), (2104, 2, 29), (2108, 2, 29)]), "2100 isn’t a leap year");
}

#[test]
fn a_rule_that_picks_no_date_ever_again_ends() {
    assert_eq!(all("FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30", date(2026, 1, 1)), [date(2026, 1, 1)]);
    assert_eq!(all("FREQ=DAILY;BYMONTH=2;BYMONTHDAY=31", date(2026, 1, 1)), [date(2026, 1, 1)]);
}

#[test]
fn a_rule_stops_at_the_last_date_there_is() {
    let found = all("FREQ=YEARLY", date(9_997, 6, 1));
    assert_eq!(found, dates([(9_997, 6, 1), (9_998, 6, 1), (9_999, 6, 1)]));
}

#[test]
fn skipping_to_a_day_gives_from_it_what_reading_from_the_start_does() {
    let rules = [
        "FREQ=DAILY;INTERVAL=3",
        "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR;WKST=SU",
        "FREQ=MONTHLY;BYDAY=-1FR",
        "FREQ=MONTHLY;INTERVAL=5;BYMONTHDAY=31",
        "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29",
        "FREQ=YEARLY;INTERVAL=2;BYWEEKNO=1;BYDAY=MO",
        "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;UNTIL=20400101",
    ];
    let start = date(2001, 1, 31);
    for written in rules {
        let rule: Rule = written.parse().unwrap();
        for from in [date(2001, 2, 1), date(2013, 6, 15), date(2028, 2, 28)] {
            let read: Vec<Date> = rule.dates(start).skip_while(|&d| d < from).take(12).collect();
            let skipped: Vec<Date> = rule.dates(start).skip_to(from).skip_while(|&d| d < from).take(12).collect();
            assert_eq!(skipped, read, "{written} from {from}");
        }
    }
    let counted: Rule = "FREQ=DAILY;COUNT=3".parse().unwrap();
    let after_three: Vec<Date> = counted.dates(start).skip_to(date(2001, 2, 2)).collect();
    assert_eq!(after_three, days(2001, 1, &[31]).into_iter().chain(days(2001, 2, &[1, 2])).collect::<Vec<_>>());
}

#[test]
fn picked_dates_hold_the_start_only_when_the_rule_picks_it() {
    let wednesdays: Rule = "FREQ=WEEKLY;BYDAY=WE;COUNT=2".parse().unwrap();
    // 6 December 2026 is a Sunday.
    assert_eq!(wednesdays.picked_dates(date(2026, 12, 6)).collect::<Vec<_>>(), days(2026, 12, &[9, 16]));
    assert_eq!(wednesdays.picked_dates(date(2026, 12, 9)).collect::<Vec<_>>(), days(2026, 12, &[9, 16]));
    assert_eq!(wednesdays.dates(date(2026, 12, 6)).collect::<Vec<_>>(), days(2026, 12, &[6, 9]));
}
