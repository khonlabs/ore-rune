use jiff::civil::{date, datetime};

use super::*;
use crate::draft::tests::{at, bangkok, occurrence, random, review, store, tuesday_ten};
use crate::event::Event;
use crate::rule::{Ends, Rule, Until};
use crate::time::InstanceStart;

fn new_draft(time: EventTime) -> Draft {
    Draft::new_at(&store(), time, &mut random()).unwrap()
}

fn rule_of(draft: &Draft) -> Option<Rule> {
    let Series::Recurring(recurrence) = &draft.event().series else { return None };
    recurrence.parsed(draft.event().time.is_all_day(), &bangkok()).editable_rule().cloned()
}

#[test]
fn a_new_event_starts_at_the_next_half_hour_today_and_at_nine_on_another_day() {
    let zone = bangkok();
    let today = date(2026, 12, 6);
    let start = |now: &str, day| zone_clock(new_event_start(day, at(now), &zone));
    assert_eq!(start("2026-12-06T02:10:00Z", today), datetime(2026, 12, 6, 9, 30, 0, 0));
    assert_eq!(start("2026-12-06T02:30:00Z", today), datetime(2026, 12, 6, 10, 0, 0, 0));
    assert_eq!(start("2026-12-06T16:40:25Z", today), datetime(2026, 12, 6, 23, 40, 0, 0), "late: now, to the minute");
    assert_eq!(start("2026-12-06T02:10:00Z", date(2026, 12, 9)), datetime(2026, 12, 9, 9, 0, 0, 0));
}

fn zone_clock(at: jiff::Timestamp) -> DateTime {
    bangkok().to_datetime(at)
}

#[test]
fn the_start_and_end_show_on_the_persons_clock_and_whole_days_end_on_their_last() {
    let zone = bangkok();
    let timed = new_draft(tuesday_ten());
    assert_eq!(
        (timed.starts(&zone), timed.ends(&zone)),
        (datetime(2026, 12, 8, 10, 0, 0, 0), datetime(2026, 12, 8, 11, 0, 0, 0))
    );
    let days = new_draft(EventTime::AllDay { start: date(2026, 12, 8), end: date(2026, 12, 11) });
    assert_eq!(days.ends(&zone), datetime(2026, 12, 10, 0, 0, 0, 0));
}

#[test]
fn moving_the_start_keeps_the_length_and_the_end_never_comes_first() {
    let zone = bangkok();
    let mut draft = new_draft(tuesday_ten());
    draft.set_start(datetime(2026, 12, 9, 14, 0, 0, 0), &zone);
    assert_eq!(draft.ends(&zone), datetime(2026, 12, 9, 15, 0, 0, 0));
    draft.set_end(datetime(2026, 12, 9, 16, 30, 0, 0), &zone);
    assert_eq!(draft.ends(&zone), datetime(2026, 12, 9, 16, 30, 0, 0));
    draft.set_end(datetime(2026, 12, 9, 13, 0, 0, 0), &zone);
    assert_eq!(draft.ends(&zone), datetime(2026, 12, 10, 13, 0, 0, 0), "the first 13:00 after the start");
    assert!(matches!(&draft.event().time, EventTime::Timed { zone: Some(name), .. } if name == "Asia/Bangkok"));

    let mut days = new_draft(EventTime::AllDay { start: date(2026, 12, 8), end: date(2026, 12, 10) });
    days.set_start(datetime(2026, 12, 20, 0, 0, 0, 0), &zone);
    assert_eq!(days.event().time, EventTime::AllDay { start: date(2026, 12, 20), end: date(2026, 12, 22) });
    days.set_end(datetime(2026, 12, 1, 0, 0, 0, 0), &zone);
    assert_eq!(days.event().time, EventTime::day(date(2026, 12, 20)), "one day at least");
}

#[test]
fn an_end_set_before_the_start_is_the_next_days() {
    let zone = bangkok();
    let on = |day, hour, minute| datetime(2026, 12, day, hour, minute, 0, 0);
    let late = EventTime::timed(at("2026-12-08T16:00:00Z"), at("2026-12-08T17:00:00Z"), Some("Asia/Bangkok"));
    let mut draft = new_draft(late);
    // Typed over midnight and back: from 23:00, 01:00 is tomorrow's and 23:30 tonight's.
    draft.set_end(on(9, 1, 0), &zone);
    assert_eq!(draft.ends(&zone), on(9, 1, 0));
    draft.set_end(on(9, 23, 30), &zone);
    assert_eq!(draft.ends(&zone), on(8, 23, 30), "the first 23:30 after it starts");
    draft.set_end(on(8, 1, 0), &zone);
    assert_eq!(draft.ends(&zone), on(9, 1, 0));
    draft.set_end(on(8, 23, 0), &zone);
    assert_eq!(draft.ends(&zone), on(8, 23, 0), "no length, as set");

    // A day chosen is kept, and so is the end of an event a day long or longer.
    draft.set_end(on(10, 23, 0), &zone);
    assert_eq!(draft.ends(&zone), on(10, 23, 0));
    draft.set_end(on(10, 23, 30), &zone);
    assert_eq!(draft.ends(&zone), on(10, 23, 30));
    draft.set_end(on(8, 9, 0), &zone);
    assert_eq!(draft.ends(&zone), on(9, 9, 0), "the start's day chosen, before it starts");
}

#[test]
fn an_event_starting_past_the_minute_can_end_in_it() {
    let zone = bangkok();
    let mut draft = new_draft(EventTime::timed(at("2026-12-08T03:00:30Z"), at("2026-12-08T04:00:30Z"), None));
    draft.set_end(datetime(2026, 12, 8, 10, 0, 0, 0), &zone);
    assert_eq!(draft.ends(&zone), draft.starts(&zone), "the minute it starts in, not a day later");
}

#[test]
fn days_given_a_time_stay_the_days_they_were() {
    let zone = bangkok();
    let timed = |start: &str, end: &str| EventTime::timed(at(start), at(end), Some("Asia/Bangkok"));
    let trip = EventTime::AllDay { start: date(2026, 12, 8), end: date(2026, 12, 11) };
    let mut draft = new_draft(trip.clone());
    draft.set_all_day(false, &zone);
    assert_eq!(draft.event().time, timed("2026-12-08T02:00:00Z", "2026-12-10T03:00:00Z"), "09:00 to 10:00 days later");
    draft.set_all_day(true, &zone);
    assert_eq!(draft.event().time, trip, "and back");

    // An hour made all-day and three days long, then given its time again.
    let mut meeting = new_draft(tuesday_ten());
    meeting.set_all_day(true, &zone);
    meeting.set_end(datetime(2026, 12, 10, 0, 0, 0, 0), &zone);
    meeting.set_all_day(false, &zone);
    assert_eq!(meeting.event().time, timed("2026-12-08T03:00:00Z", "2026-12-10T04:00:00Z"));

    // Overnight, cut to its first day: its length is all it can keep.
    let mut night = new_draft(timed("2026-12-08T15:00:00Z", "2026-12-08T19:00:00Z"));
    night.set_all_day(true, &zone);
    night.set_end(datetime(2026, 12, 8, 0, 0, 0, 0), &zone);
    night.set_all_day(false, &zone);
    assert_eq!(night.event().time, timed("2026-12-08T15:00:00Z", "2026-12-08T19:00:00Z"));
}

#[test]
fn a_time_the_clocks_show_twice_is_the_same_once_all_day_is_let_go() {
    let zone = TimeZone::get("America/New_York").unwrap();
    // From 01:30 to 01:45, both for the second time that night.
    let time = EventTime::timed(at("2026-11-01T06:30:00Z"), at("2026-11-01T06:45:00Z"), Some("America/New_York"));
    let mut draft = new_draft(time.clone());
    draft.set_all_day(true, &zone);
    draft.set_all_day(false, &zone);
    assert_eq!(draft.event().time, time);
}

#[test]
fn a_last_day_chosen_here_is_written_as_the_event_is() {
    let zone = bangkok();
    let mut draft = new_draft(tuesday_ten());
    let mut custom = draft.custom_repeat(Weekday::Monday, &zone);
    custom.stop = crate::repeat::Stop::OnDate;
    custom.set_until(date(2026, 12, 31));
    draft.set_custom_repeat(&custom, &zone);
    let until = |draft: &Draft| rule_of(draft).map(|rule| rule.ends);
    let moment = Some(Ends::On(Until::At(at("2026-12-31T16:59:59Z"))));
    assert_eq!(until(&draft), moment);
    draft.set_all_day(true, &zone);
    assert_eq!(until(&draft), Some(Ends::On(Until::Date(date(2026, 12, 31)))), "a day, as its days are");
    draft.set_all_day(false, &zone);
    assert_eq!(until(&draft), moment);
}

#[test]
fn an_event_made_all_day_and_timed_again_keeps_its_time_of_day() {
    let zone = bangkok();
    let mut draft = new_draft(tuesday_ten());
    draft.set_all_day(true, &zone);
    assert_eq!(draft.event().time, EventTime::day(date(2026, 12, 8)));
    draft.set_start(datetime(2026, 12, 12, 0, 0, 0, 0), &zone);
    draft.set_all_day(false, &zone);
    let back = EventTime::timed(at("2026-12-12T03:00:00Z"), at("2026-12-12T04:00:00Z"), Some("Asia/Bangkok"));
    assert_eq!(draft.event().time, back, "10:00 for an hour, on the day it now starts");

    // 22:00 on 7 December in New York is 10:00 on the 8th in Bangkok, where its day is read.
    let new_york = |start: &str, end: &str| EventTime::timed(at(start), at(end), Some("America/New_York"));
    let late = new_york("2026-12-08T03:00:00Z", "2026-12-08T04:00:00Z");
    let mut elsewhere = new_draft(late.clone());
    elsewhere.set_all_day(true, &zone);
    assert_eq!(elsewhere.event().time, EventTime::day(date(2026, 12, 8)));
    elsewhere.set_all_day(false, &zone);
    assert_eq!(elsewhere.event().time, late, "back where it was, not a day later");
    elsewhere.set_all_day(true, &zone);
    elsewhere.set_start(datetime(2026, 12, 10, 0, 0, 0, 0), &zone);
    elsewhere.set_all_day(false, &zone);
    let moved = new_york("2026-12-10T03:00:00Z", "2026-12-10T04:00:00Z");
    assert_eq!(elsewhere.event().time, moved, "two days later, at 22:00 on its own clock");

    let mut days = new_draft(EventTime::day(date(2026, 12, 8)));
    days.set_all_day(false, &zone);
    let nine = EventTime::timed(at("2026-12-08T02:00:00Z"), at("2026-12-08T03:00:00Z"), Some("Asia/Bangkok"));
    assert_eq!(days.event().time, nine, "a day that never had a time starts at nine");
}

#[test]
fn whole_days_cover_the_days_a_time_touches() {
    let zone = bangkok();
    let all_day = |start: &str, end: &str| {
        let mut draft = new_draft(EventTime::timed(at(start), at(end), Some("Asia/Bangkok")));
        draft.set_all_day(true, &zone);
        draft.event().time.clone()
    };
    let overnight = EventTime::AllDay { start: date(2026, 12, 8), end: date(2026, 12, 10) };
    assert_eq!(all_day("2026-12-08T15:00:00Z", "2026-12-08T19:00:00Z"), overnight, "22:00 to 02:00");
    assert_eq!(
        all_day("2026-12-08T16:00:00Z", "2026-12-08T17:00:00Z"),
        EventTime::day(date(2026, 12, 8)),
        "to midnight"
    );
    assert_eq!(all_day("2026-12-08T03:00:00Z", "2026-12-08T03:00:00Z"), EventTime::day(date(2026, 12, 8)), "no length");
}

#[test]
fn a_repeat_chosen_here_follows_the_first_day_and_one_already_there_stays() {
    let zone = bangkok();
    let mut draft = new_draft(tuesday_ten());
    assert_eq!(draft.repeating(&zone), Some(Repeating::Never));
    draft.set_repeat(Some(Repeat::Weekly), &zone);
    assert_eq!(draft.repeating(&zone), Some(Repeating::Preset(Repeat::Weekly)));
    draft.set_start(datetime(2026, 12, 10, 10, 0, 0, 0), &zone);
    assert_eq!(rule_of(&draft), Some(Repeat::Weekly.rule(date(2026, 12, 10))), "weekly on Thursday now");
    draft.set_repeat(None, &zone);
    assert_eq!(draft.event().series, Series::Single);

    let tuesdays: Rule = "FREQ=WEEKLY;BYDAY=TU".parse().unwrap();
    let series = Event { series: Series::Recurring(Recurrence::of(&tuesdays)), ..review() };
    let mut existing = Draft::of(&occurrence(&series));
    existing.set_start(datetime(2026, 12, 10, 10, 0, 0, 0), &zone);
    assert_eq!(rule_of(&existing), Some(tuesdays), "the store moves a series' weekday with its time");
}

#[test]
fn choosing_a_repeat_keeps_the_days_a_series_leaves_out() {
    let zone = bangkok();
    let lines = vec!["RRULE:FREQ=WEEKLY;BYDAY=TU".to_owned(), "EXDATE;TZID=Asia/Bangkok:20261215T100000".to_owned()];
    let series = Event { series: Series::Recurring(Recurrence { lines: lines.clone() }), ..review() };
    let mut draft = Draft::of(&occurrence(&series));
    assert_eq!(draft.repeating(&zone), Some(Repeating::Preset(Repeat::Weekly)), "whatever days it leaves out");
    draft.set_repeat(Some(Repeat::Weekly), &zone);
    assert!(!draft.has_changes(), "the repeat it has already");
    draft.set_repeat(Some(Repeat::Daily), &zone);
    let Series::Recurring(recurrence) = &draft.event().series else { panic!() };
    assert_eq!(recurrence.lines, ["RRULE:FREQ=DAILY".to_owned(), lines[1].clone()]);
}

#[test]
fn other_repeats_are_said_in_words_and_kept_until_another_is_chosen() {
    let zone = bangkok();
    let every_other: Rule = "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU".parse().unwrap();
    let series = Event { series: Series::Recurring(Recurrence::of(&every_other)), ..review() };
    let words = describe(&every_other, date(2026, 12, 8), &zone);
    assert_eq!(Draft::of(&occurrence(&series)).repeating(&zone), Some(Repeating::Custom(words)));

    let lines = vec!["RRULE:FREQ=WEEKLY;BYDAY=TU".to_owned(), "RDATE;VALUE=PERIOD:20261209T030000Z/PT1H".to_owned()];
    let odd = Event { series: Series::Recurring(Recurrence { lines: lines.clone() }), ..review() };
    let mut draft = Draft::of(&occurrence(&odd));
    assert_eq!(draft.repeating(&zone), Some(Repeating::Custom(UNREADABLE.to_owned())));
    draft.set_repeat(Some(Repeat::Weekly), &zone);
    let Series::Recurring(recurrence) = &draft.event().series else { panic!() };
    assert_eq!(recurrence.lines, ["RRULE:FREQ=WEEKLY;BYDAY=TU".to_owned()], "replaced whole");
}

#[test]
fn one_instance_of_a_series_repeats_as_its_series_does() {
    let zone = bangkok();
    let start = InstanceStart::At(at("2026-12-15T03:00:00Z"));
    let instance = Event { series: Series::Instance { series: "review".to_owned(), start }, ..review() };
    let mut draft = Draft::of(&occurrence(&instance));
    assert_eq!(draft.repeating(&zone), None);
    draft.set_repeat(Some(Repeat::Daily), &zone);
    assert_eq!(draft.event().series, instance.series);
}

#[test]
fn an_event_written_on_another_clock_says_so() {
    let zone = bangkok();
    let time = |name| EventTime::timed(at("2026-12-08T03:00:00Z"), at("2026-12-08T04:00:00Z"), Some(name));
    assert_eq!(new_draft(time("America/New_York")).other_zone(&zone), Some("America/New_York"));
    assert_eq!(new_draft(time("Asia/Jakarta")).other_zone(&zone), None, "the same clock under another name");
    assert_eq!(new_draft(EventTime::day(date(2026, 12, 8))).other_zone(&zone), None);
}

#[test]
fn a_repeat_of_the_persons_own_opens_on_the_series_rule_and_saves_for_the_first_day() {
    let zone = bangkok();
    let mut draft = new_draft(tuesday_ten());
    let mut custom = draft.custom_repeat(Weekday::Monday, &zone);
    assert_eq!(custom.rule(date(2026, 12, 8), false, &zone), Repeat::Weekly.rule(date(2026, 12, 8)), "weekly");
    custom.set_every(2);
    custom.toggle(jiff::civil::Weekday::Thursday);
    draft.set_custom_repeat(&custom, &zone);
    let every_other: Rule = "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,TH".parse().unwrap();
    assert_eq!(rule_of(&draft), Some(every_other.clone()));
    assert_eq!(draft.repeating(&zone), Some(Repeating::Custom(describe(&every_other, date(2026, 12, 8), &zone))));
    let again = draft.custom_repeat(Weekday::Monday, &zone);
    assert_eq!(again.rule(date(2026, 12, 8), false, &zone), every_other, "it opens again as it was left");
    let mut monthly = custom.clone();
    monthly.frequency = crate::rule::Frequency::Monthly;
    draft.set_custom_repeat(&monthly, &zone);
    draft.set_start(datetime(2026, 12, 10, 10, 0, 0, 0), &zone);
    let tenth: Rule = "FREQ=MONTHLY;INTERVAL=2;BYMONTHDAY=10".parse().unwrap();
    assert_eq!(rule_of(&draft), Some(tenth), "a day taken from the first day moves with it");

    let lines = vec!["RRULE:FREQ=WEEKLY;BYDAY=TU".to_owned(), "EXDATE;TZID=Asia/Bangkok:20261215T100000".to_owned()];
    let series = Event { series: Series::Recurring(Recurrence { lines: lines.clone() }), ..review() };
    let mut existing = Draft::of(&occurrence(&series));
    let same = existing.custom_repeat(Weekday::Monday, &zone);
    existing.set_custom_repeat(&same, &zone);
    assert!(!existing.has_changes(), "the rule it has already");
    let mut ten_times = same;
    ten_times.stop = crate::repeat::Stop::AfterTimes;
    existing.set_custom_repeat(&ten_times, &zone);
    let Series::Recurring(recurrence) = &existing.event().series else { panic!() };
    assert_eq!(recurrence.lines, ["RRULE:FREQ=WEEKLY;COUNT=10;BYDAY=TU".to_owned(), lines[1].clone()], "dates kept");
}

#[test]
fn a_repeat_with_a_last_day_still_happens_when_its_start_moves_past_that_day() {
    let zone = bangkok();
    let mut draft = new_draft(tuesday_ten());
    let mut custom = draft.custom_repeat(Weekday::Monday, &zone);
    custom.stop = crate::repeat::Stop::OnDate;
    custom.set_until(date(2026, 12, 20));
    draft.set_custom_repeat(&custom, &zone);
    draft.set_start(datetime(2026, 12, 29, 10, 0, 0, 0), &zone);
    let last = Ends::On(Until::At(at("2026-12-29T16:59:59Z")));
    assert_eq!(rule_of(&draft).map(|rule| rule.ends), Some(last), "to the end of its new first day");

    let mut days = new_draft(EventTime::day(date(2026, 12, 8)));
    let mut custom = days.custom_repeat(Weekday::Monday, &zone);
    custom.stop = crate::repeat::Stop::OnDate;
    custom.set_until(date(2026, 12, 20));
    days.set_custom_repeat(&custom, &zone);
    days.set_start(datetime(2026, 12, 12, 0, 0, 0, 0), &zone);
    let until = |draft: &Draft| rule_of(draft).map(|rule| rule.ends);
    assert_eq!(until(&days), Some(Ends::On(Until::Date(date(2026, 12, 20)))), "still before its last day");
    days.set_start(datetime(2026, 12, 29, 0, 0, 0, 0), &zone);
    assert_eq!(until(&days), Some(Ends::On(Until::Date(date(2026, 12, 29)))));
}
