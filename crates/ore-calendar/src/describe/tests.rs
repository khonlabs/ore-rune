use jiff::civil::{Date, Weekday, date};
use jiff::tz::TimeZone;

use super::{CUSTOM, describe, list, ordinal, weekday_list};
use crate::Rule;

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
fn ordinals_and_lists_read_as_people_write_them() {
    assert_eq!([1, 5, -1, -2].map(ordinal), ["first", "fifth", "last", "second to last"]);
    assert_eq!([6, 11, 21, 22, 23, -3].map(ordinal), ["6th", "11th", "21st", "22nd", "23rd", "third to last"]);
    assert_eq!(list(&[]), "");
    assert_eq!(list(&["Nok"]), "Nok");
    assert_eq!(list(&["Nok", "Ploy"]), "Nok and Ploy");
    assert_eq!(weekday_list(vec![Weekday::Sunday, Weekday::Monday, Weekday::Sunday]), "Monday and Sunday");
}
