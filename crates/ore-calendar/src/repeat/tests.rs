use jiff::civil::date;

use super::{Repeat, place_in_month};
use crate::Rule;

#[test]
fn each_repeat_is_a_plain_rule_for_the_first_day_named_as_its_calendar_would() {
    // 29 December 2026 is the fifth Tuesday, and the last.
    let start = date(2026, 12, 29);
    let written: Vec<String> = Repeat::ALL.iter().map(|repeat| repeat.rule(start).to_string()).collect();
    assert_eq!(
        written,
        [
            "FREQ=DAILY",
            "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR",
            "FREQ=WEEKLY;BYDAY=TU",
            "FREQ=MONTHLY;BYMONTHDAY=29",
            "FREQ=MONTHLY;BYDAY=-1TU",
            "FREQ=YEARLY",
        ]
    );
    let labels: Vec<String> = Repeat::ALL.iter().map(|repeat| repeat.label(start)).collect();
    assert_eq!(
        labels,
        [
            "Daily",
            "Every weekday",
            "Weekly on Tuesday",
            "Monthly on day 29",
            "Monthly on the last Tuesday",
            "Annually on 29 December",
        ]
    );
}

#[test]
fn the_last_weekday_of_a_month_is_last_rather_than_fourth_or_fifth() {
    assert_eq!(place_in_month(date(2026, 12, 1)), 1);
    assert_eq!(place_in_month(date(2026, 12, 15)), 3);
    assert_eq!(place_in_month(date(2026, 12, 24)), 4, "the 31st is a Thursday too");
    assert_eq!(place_in_month(date(2026, 12, 25)), -1);
}

#[test]
fn a_repeat_follows_the_first_day_when_it_moves_and_any_other_rule_stays() {
    let weekly: Rule = "FREQ=WEEKLY;BYDAY=MO;COUNT=4".parse().unwrap();
    let moved = Repeat::following(&weekly, date(2026, 12, 7), date(2026, 12, 9));
    assert_eq!(moved.to_string(), "FREQ=WEEKLY;COUNT=4;BYDAY=WE", "its end kept");
    let custom: Rule = "FREQ=WEEKLY;BYDAY=MO,TH".parse().unwrap();
    assert_eq!(Repeat::following(&custom, date(2026, 12, 7), date(2026, 12, 9)), custom);
    assert_eq!(Repeat::of(&"FREQ=DAILY".parse().unwrap(), date(2026, 12, 7)), Some(Repeat::Daily));
    assert_eq!(Repeat::of(&"FREQ=MONTHLY;BYMONTHDAY=8".parse().unwrap(), date(2026, 12, 7)), None);
}
