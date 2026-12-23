use jiff::civil::{Weekday, date};
use jiff::tz::TimeZone;

use super::{CustomRepeat, MonthlyOn, Stop};
use crate::repeat::Repeat;
use crate::rule::{Ends, Frequency, Rule, Until};

fn bangkok() -> TimeZone {
    TimeZone::get("Asia/Bangkok").unwrap()
}

fn rule(text: &str) -> Rule {
    text.parse().unwrap()
}

#[test]
fn with_no_rule_it_opens_weekly_on_the_first_days_weekday_which_reads_as_weekly() {
    let tuesday = date(2026, 12, 8);
    let custom = CustomRepeat::of(None, tuesday, Weekday::Monday, &bangkok());
    assert_eq!((custom.frequency, custom.every(), custom.stop), (Frequency::Weekly, 1, Stop::Never));
    assert!(custom.falls_on(Weekday::Tuesday));
    assert_eq!(custom.rule(tuesday, false, &bangkok()), Repeat::Weekly.rule(tuesday), "the preset, by its rule");
    assert_eq!((custom.until(), custom.times()), (date(2027, 3, 8), 10), "where stopping starts from");
}

#[test]
fn a_rule_it_can_show_reads_into_the_sheet_and_writes_back_as_it_was() {
    let tuesday = date(2026, 12, 8);
    let zone = bangkok();
    for text in [
        "FREQ=WEEKLY;INTERVAL=2;COUNT=6;BYDAY=MO,WE",
        "FREQ=DAILY;INTERVAL=3",
        "FREQ=MONTHLY;BYMONTHDAY=8",
        "FREQ=MONTHLY;INTERVAL=2;BYDAY=2TU",
        "FREQ=YEARLY;UNTIL=20301207T165959Z",
    ] {
        let read = rule(text);
        assert_eq!(
            CustomRepeat::of(Some(&read), tuesday, Weekday::Monday, &zone).rule(tuesday, false, &zone),
            read,
            "{text}"
        );
    }
    let monday_and_wednesday =
        CustomRepeat::of(Some(&rule("FREQ=WEEKLY;BYDAY=WE,MO,WE")), tuesday, Weekday::Monday, &zone);
    assert!(monday_and_wednesday.falls_on(Weekday::Monday) && !monday_and_wednesday.falls_on(Weekday::Tuesday));
    let mut and_friday = monday_and_wednesday;
    and_friday.toggle(Weekday::Friday);
    assert_eq!(and_friday.rule(tuesday, false, &zone).to_string(), "FREQ=WEEKLY;BYDAY=MO,WE,FR", "once each");
}

#[test]
fn every_other_week_counts_weeks_from_the_day_the_persons_start_or_the_one_the_series_has() {
    let zone = bangkok();
    // Sunday 6 December 2026.
    let sunday = date(2026, 12, 6);
    let dates = |rule: &Rule| rule.dates(sunday).take(4).collect::<Vec<_>>();
    let sunday_and_monday = [sunday, date(2026, 12, 7), date(2026, 12, 20), date(2026, 12, 21)];
    let mut custom = CustomRepeat::of(None, sunday, Weekday::Sunday, &zone);
    custom.set_every(2);
    custom.toggle(Weekday::Monday);
    let written = custom.rule(sunday, false, &zone);
    assert_eq!(written.to_string(), "FREQ=WEEKLY;INTERVAL=2;BYDAY=SU,MO;WKST=SU");
    assert_eq!(dates(&written), sunday_and_monday, "the Monday after each Sunday, in the person's week");

    let read = rule("FREQ=WEEKLY;INTERVAL=2;BYDAY=SU,MO;WKST=SU");
    let opened = CustomRepeat::of(Some(&read), sunday, Weekday::Monday, &zone);
    assert_eq!(opened.rule(sunday, false, &zone), read, "the series' week start, whatever the person's");
    assert_eq!(dates(&opened.rule(sunday, false, &zone)), sunday_and_monday);
}

#[test]
fn a_monthly_repeat_keeps_the_first_days_date_or_its_weekday() {
    let zone = bangkok();
    let mut custom = CustomRepeat::of(Some(&rule("FREQ=MONTHLY;BYDAY=2TU")), date(2026, 12, 8), Weekday::Monday, &zone);
    assert_eq!(custom.monthly_on, MonthlyOn::Weekday);
    // 29 December 2026 is the last Tuesday.
    let last_tuesday = date(2026, 12, 29);
    assert_eq!(custom.rule(last_tuesday, false, &zone).to_string(), "FREQ=MONTHLY;BYDAY=-1TU");
    custom.monthly_on = MonthlyOn::Date;
    assert_eq!(custom.rule(last_tuesday, false, &zone).to_string(), "FREQ=MONTHLY;BYMONTHDAY=29");
}

#[test]
fn stopping_on_a_date_ends_a_timed_series_at_that_days_end_and_an_all_day_one_on_it() {
    let zone = bangkok();
    let start = date(2026, 12, 8);
    let mut custom = CustomRepeat::of(None, start, Weekday::Monday, &zone);
    custom.stop = Stop::OnDate;
    custom.set_until(date(2027, 3, 6));
    let at = "2027-03-06T16:59:59Z".parse().unwrap();
    assert_eq!(custom.rule(start, false, &zone).ends, Ends::On(Until::At(at)), "the last second in Bangkok");
    assert_eq!(custom.rule(start, true, &zone).ends, Ends::On(Until::Date(date(2027, 3, 6))));
    custom.set_until(date(2026, 11, 1));
    assert_eq!(custom.rule(start, true, &zone).ends, Ends::On(Until::Date(start)), "never before it starts");

    let read = CustomRepeat::of(Some(&rule("FREQ=DAILY;UNTIL=20270306T165959Z")), start, Weekday::Monday, &zone);
    assert_eq!((read.stop, read.until()), (Stop::OnDate, date(2027, 3, 6)), "read on the person's clock");
}

#[test]
fn switching_how_it_stops_keeps_the_day_and_the_number_chosen() {
    let start = date(2026, 12, 8);
    let mut custom = CustomRepeat::of(None, start, Weekday::Monday, &bangkok());
    custom.stop = Stop::AfterTimes;
    custom.set_times(4);
    custom.stop = Stop::OnDate;
    custom.set_until(date(2027, 1, 31));
    custom.stop = Stop::AfterTimes;
    assert_eq!(custom.rule(start, true, &bangkok()).ends, Ends::After(4));
    custom.stop = Stop::OnDate;
    assert_eq!(custom.rule(start, true, &bangkok()).ends, Ends::On(Until::Date(date(2027, 1, 31))));
    custom.stop = Stop::Never;
    assert_eq!(custom.rule(start, true, &bangkok()).ends, Ends::Never);
}

#[test]
fn a_weekly_repeat_always_falls_on_a_day_and_numbers_stay_in_reach() {
    let tuesday = date(2026, 12, 8);
    let mut custom = CustomRepeat::of(None, tuesday, Weekday::Monday, &bangkok());
    custom.toggle(Weekday::Tuesday);
    assert!(custom.falls_on(Weekday::Tuesday), "the last day stays");
    custom.toggle(Weekday::Sunday);
    custom.toggle(Weekday::Monday);
    assert_eq!(custom.rule(tuesday, false, &bangkok()).to_string(), "FREQ=WEEKLY;BYDAY=MO,TU,SU", "Monday first");
    custom.toggle(Weekday::Tuesday);
    assert!(!custom.falls_on(Weekday::Tuesday));

    custom.set_every(0);
    assert_eq!(custom.every(), 1);
    custom.set_every(5000);
    assert_eq!(custom.every(), CustomRepeat::MOST_EVERY);
    custom.set_times(0);
    assert_eq!(custom.times(), 1);
    custom.set_times(5000);
    assert_eq!(custom.times(), CustomRepeat::MOST_TIMES);
}

#[test]
fn it_says_itself_in_words_and_names_its_monthly_choices_from_the_first_day() {
    let start = date(2026, 12, 29);
    let mut custom =
        CustomRepeat::of(Some(&rule("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=6")), start, Weekday::Monday, &bangkok());
    assert_eq!(custom.words(start), "Every 2 weeks on Monday and Wednesday, 6 times");
    custom.stop = Stop::OnDate;
    custom.set_until(date(2027, 3, 6));
    assert!(custom.words(start).starts_with("Every 2 weeks on Monday and Wednesday, until"), "{}", custom.words(start));
    assert_eq!(MonthlyOn::Date.label(start), "On day 29");
    assert_eq!(MonthlyOn::Weekday.label(start), "On the last Tuesday");
}

#[test]
fn what_the_sheet_cant_show_of_a_rule_stays_until_other_days_are_chosen() {
    let zone = bangkok();
    // Thursday 31 December 2026.
    let start = date(2026, 12, 31);
    let open = |text: &str| CustomRepeat::of(Some(&rule(text)), start, Weekday::Monday, &zone);
    for text in [
        "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
        "FREQ=MONTHLY;BYMONTHDAY=-1",
        "FREQ=YEARLY;BYMONTH=6,12;BYDAY=-1TH",
        "FREQ=WEEKLY",
        "FREQ=DAILY;INTERVAL=120;COUNT=1500",
        // Seven in the morning of the last day in Bangkok: an event at nine doesn't happen on it.
        "FREQ=DAILY;UNTIL=20270105T000000Z",
    ] {
        assert_eq!(open(text).rule(start, false, &zone), rule(text), "{text}");
    }
    let mut last_workday = open("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1");
    last_workday.stop = Stop::AfterTimes;
    last_workday.set_times(4);
    assert_eq!(
        last_workday.rule(start, false, &zone).to_string(),
        "FREQ=MONTHLY;COUNT=4;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
        "its end changed, its days kept"
    );
    last_workday.monthly_on = MonthlyOn::Weekday;
    assert_eq!(last_workday.rule(start, false, &zone).to_string(), "FREQ=MONTHLY;COUNT=4;BYDAY=-1TH");
}
