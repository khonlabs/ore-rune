use jiff::civil::date;
use jiff::tz::TimeZone;

use super::{Repeat, ending_no_sooner_than, following, place_in_month};
use crate::Rule;
use crate::rule::{Ends, Until};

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
fn a_repeat_on_its_first_days_day_follows_it_and_any_other_rule_stays() {
    let (monday, wednesday) = (date(2026, 12, 7), date(2026, 12, 9));
    let moved = |rule: &str, to| following(&rule.parse().unwrap(), monday, to).to_string();
    assert_eq!(moved("FREQ=WEEKLY;BYDAY=MO;COUNT=4", wednesday), "FREQ=WEEKLY;COUNT=4;BYDAY=WE", "its end kept");
    assert_eq!(moved("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO", wednesday), "FREQ=WEEKLY;INTERVAL=2;BYDAY=WE", "its own too");
    assert_eq!(moved("FREQ=MONTHLY;INTERVAL=3;BYMONTHDAY=7", wednesday), "FREQ=MONTHLY;INTERVAL=3;BYMONTHDAY=9");
    assert_eq!(moved("FREQ=YEARLY;BYMONTH=12;BYMONTHDAY=7", date(2027, 1, 2)), "FREQ=YEARLY;BYMONTH=1;BYMONTHDAY=2");
    assert_eq!(moved("FREQ=YEARLY;BYMONTHDAY=7", date(2027, 1, 2)), "FREQ=YEARLY;BYMONTHDAY=2");
    assert_eq!(moved("FREQ=YEARLY;BYMONTH=12;BYDAY=1MO", wednesday), "FREQ=YEARLY;BYMONTH=12;BYDAY=2WE");
    assert_eq!(
        moved("FREQ=YEARLY;BYMONTH=12", date(2027, 1, 2)),
        "FREQ=YEARLY;BYMONTH=1",
        "its date is the first day's"
    );
    // 7 December is the first Monday; 30 December the last Wednesday.
    assert_eq!(moved("FREQ=MONTHLY;BYDAY=1MO", date(2026, 12, 30)), "FREQ=MONTHLY;BYDAY=-1WE");
    for stays in
        ["FREQ=WEEKLY;BYDAY=MO,TH", "FREQ=WEEKLY;BYDAY=TU", "FREQ=MONTHLY;BYMONTHDAY=7;BYMONTH=3", "FREQ=DAILY"]
    {
        assert_eq!(moved(stays, wednesday), stays.parse::<Rule>().unwrap().to_string(), "{stays}");
    }
    assert_eq!(Repeat::of(&"FREQ=DAILY".parse().unwrap(), monday), Some(Repeat::Daily));
    assert_eq!(Repeat::of(&"FREQ=MONTHLY;BYMONTHDAY=8".parse().unwrap(), monday), None);
}

#[test]
fn a_rule_ending_before_its_first_day_ends_on_it_and_any_other_is_kept() {
    let zone = TimeZone::get("Asia/Bangkok").unwrap();
    let first = date(2026, 12, 29);
    let ends = |rule: &str| ending_no_sooner_than(rule.parse().unwrap(), first, false, &zone).ends;
    let end_of_first = Ends::On(Until::At("2026-12-29T16:59:59Z".parse().unwrap()));
    assert_eq!(ends("FREQ=DAILY;UNTIL=20261220"), end_of_first);
    assert_eq!(ends("FREQ=DAILY;UNTIL=20261220T165959Z"), end_of_first);
    assert_eq!(ends("FREQ=DAILY;UNTIL=20261220T100000"), end_of_first);
    let on_its_first = "2026-12-29T03:00:00Z".parse().unwrap();
    assert_eq!(ends("FREQ=DAILY;UNTIL=20261229T030000Z"), Ends::On(Until::At(on_its_first)), "its first day already");
    assert_eq!(ends("FREQ=DAILY;UNTIL=20261231"), Ends::On(Until::At("2026-12-31T16:59:59Z".parse().unwrap())));
    assert_eq!(ends("FREQ=DAILY;COUNT=3"), Ends::After(3));
    assert_eq!(ends("FREQ=DAILY"), Ends::Never);
    let all_day = |rule: &str| ending_no_sooner_than(rule.parse().unwrap(), first, true, &zone).ends;
    assert_eq!(all_day("FREQ=DAILY;UNTIL=20261220"), Ends::On(Until::Date(first)));
    assert_eq!(all_day("FREQ=DAILY;UNTIL=20261231"), Ends::On(Until::Date(date(2026, 12, 31))));
    let written_for_a_time = all_day("FREQ=DAILY;UNTIL=20261231T165959Z");
    assert_eq!(written_for_a_time, Ends::On(Until::Date(date(2026, 12, 31))), "a day, once the event is all day");
}

#[test]
fn a_repeat_on_the_last_day_or_a_weekday_counted_from_the_other_end_follows_it_too() {
    let moved = |rule: &str, old, new| following(&rule.parse().unwrap(), old, new).to_string();
    // 24 February 2026 is the fourth Tuesday, and the last.
    let (tuesday, wednesday) = (date(2026, 2, 24), date(2026, 2, 25));
    assert_eq!(moved("FREQ=MONTHLY;BYDAY=4TU", tuesday, wednesday), "FREQ=MONTHLY;BYDAY=4WE");
    assert_eq!(moved("FREQ=MONTHLY;BYDAY=-1TU", tuesday, wednesday), "FREQ=MONTHLY;BYDAY=-1WE");
    assert_eq!(moved("FREQ=MONTHLY;BYDAY=-2TU", date(2026, 2, 17), date(2026, 2, 18)), "FREQ=MONTHLY;BYDAY=-2WE");
    let (last, first) = (date(2026, 2, 28), date(2026, 3, 1));
    assert_eq!(moved("FREQ=MONTHLY;BYMONTHDAY=-1", last, first), "FREQ=MONTHLY;BYMONTHDAY=1");
    assert_eq!(moved("FREQ=MONTHLY;BYMONTHDAY=-1", last, date(2026, 3, 31)), "FREQ=MONTHLY;BYMONTHDAY=-1");
}
