use jiff::Timestamp;
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;

use super::defined_zone;
use crate::ical::parse;

const OUTLOOK_BERLIN: &str = "BEGIN:VTIMEZONE\r\n\
TZID:W. Europe Standard Time\r\n\
BEGIN:STANDARD\r\n\
DTSTART:16010101T030000\r\n\
TZOFFSETFROM:+0200\r\n\
TZOFFSETTO:+0100\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\r\n\
END:STANDARD\r\n\
BEGIN:DAYLIGHT\r\n\
DTSTART:16010101T020000\r\n\
TZOFFSETFROM:+0100\r\n\
TZOFFSETTO:+0200\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\r\n\
END:DAYLIGHT\r\n\
END:VTIMEZONE\r\n";

/// The zone `text` defines, around noon on 1 July 2026.
fn zone(text: &str) -> TimeZone {
    defined_zone(&parse(text).unwrap(), date(2026, 7, 1).at(12, 0, 0, 0)).unwrap()
}

/// The hours from UTC of the zone `text` defines at noon on `day`.
fn hours_on(text: &str, day: Date) -> i32 {
    let noon = day.at(12, 0, 0, 0);
    let zone = defined_zone(&parse(text).unwrap(), noon).unwrap();
    zone.to_zoned(noon).unwrap().offset().seconds() / 3600
}

#[test]
fn a_zone_changing_each_year_follows_its_rule_as_the_named_zone_does() {
    let defined = zone(OUTLOOK_BERLIN);
    let berlin = TimeZone::get("Europe/Berlin").unwrap();
    for at in ["2026-01-15T12:00:00Z", "2026-03-29T00:59:59Z", "2026-03-29T01:00:00Z", "2026-07-01T12:00:00Z"] {
        let at: Timestamp = at.parse().unwrap();
        assert_eq!(defined.to_offset(at), berlin.to_offset(at), "at {at}");
    }
    let morning = date(2026, 10, 25).at(9, 0, 0, 0);
    assert_eq!(defined.to_timestamp(morning).unwrap(), berlin.to_timestamp(morning).unwrap());
}

#[test]
fn a_zone_south_of_the_equator_has_its_summer_across_the_new_year() {
    let sydney = "BEGIN:VTIMEZONE\r\nTZID:AUS Eastern Standard Time\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+1100\r\nTZOFFSETTO:+1000\r\n\
RRULE:FREQ=YEARLY;BYDAY=1SU;BYMONTH=4\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+1000\r\nTZOFFSETTO:+1100\r\n\
RRULE:FREQ=YEARLY;BYDAY=1SU;BYMONTH=10\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n";
    let defined = zone(sydney);
    let named = TimeZone::get("Australia/Sydney").unwrap();
    for at in ["2026-01-15T00:00:00Z", "2026-06-15T00:00:00Z", "2026-12-24T00:00:00Z"] {
        let at: Timestamp = at.parse().unwrap();
        assert_eq!(defined.to_offset(at), named.to_offset(at), "at {at}");
    }
}

#[test]
fn a_zone_without_both_changes_keeps_its_latest_offset() {
    let bangkok = "BEGIN:VTIMEZONE\r\nTZID:SE Asia Standard Time\r\nBEGIN:STANDARD\r\n\
DTSTART:16010101T000000\r\nTZOFFSETFROM:+0700\r\nTZOFFSETTO:+0700\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n";
    let at: Timestamp = "2026-07-01T12:00:00Z".parse().unwrap();
    assert_eq!(zone(bangkok).to_offset(at).seconds(), 7 * 3600);
    let india = "BEGIN:VTIMEZONE\r\nTZID:India\r\nBEGIN:STANDARD\r\nDTSTART:19451015T000000\r\n\
TZOFFSETTO:+0530\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\nDTSTART:19420901T000000\r\nTZOFFSETTO:+0630\r\n\
END:DAYLIGHT\r\nEND:VTIMEZONE\r\n";
    assert_eq!(zone(india).to_offset(at).seconds(), 5 * 3600 + 1800, "daylight time ended in 1945");
    let nothing = "BEGIN:VTIMEZONE\r\nTZID:Nowhere\r\nEND:VTIMEZONE\r\n";
    assert!(defined_zone(&parse(nothing).unwrap(), date(2026, 7, 1).at(12, 0, 0, 0)).is_none());
}

#[test]
fn a_rule_that_says_its_time_of_day_again_as_lotus_notes_writes_it_changes_the_clocks() {
    let notes = OUTLOOK_BERLIN.replace("RRULE:FREQ=YEARLY;", "RRULE:FREQ=YEARLY;BYMINUTE=0;BYHOUR=2;");
    assert_eq!((hours_on(&notes, date(2026, 7, 1)), hours_on(&notes, date(2026, 12, 1))), (2, 1));
}

#[test]
fn a_zone_defined_for_one_year_has_the_offset_of_the_day() {
    let one_year = "BEGIN:VTIMEZONE\r\nTZID:Berlin\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:20260329T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nEND:DAYLIGHT\r\n\
BEGIN:STANDARD\r\nDTSTART:20261025T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nEND:STANDARD\r\n\
END:VTIMEZONE\r\n";
    let on = |month, day| hours_on(one_year, date(2026, month, day));
    assert_eq!([on(1, 15), on(3, 28), on(3, 29), on(7, 1), on(10, 24), on(10, 25), on(12, 1)], [1, 1, 2, 2, 2, 1, 1]);
    let skipped = date(2026, 3, 29).at(2, 30, 0, 0);
    let zone = defined_zone(&parse(one_year).unwrap(), skipped).unwrap();
    assert_eq!(zone.to_timestamp(skipped).unwrap(), "2026-03-29T01:30:00Z".parse().unwrap(), "03:30 in summer time");
}

#[test]
fn a_rule_posix_cannot_say_changes_the_clocks_on_its_own_days() {
    // The second Sunday of March and the first of November, by the days of the month they fall on;
    // before 2007, the first Sunday of April and the last of October.
    let new_york = "BEGIN:VTIMEZONE\r\nTZID:NY\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:19870405T020000\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\n\
RRULE:FREQ=YEARLY;BYMONTH=4;BYDAY=1SU;UNTIL=20060402T070000Z\r\nEND:DAYLIGHT\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:20070311T020000\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\n\
RRULE:FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=8,9,10,11,12,13,14;BYDAY=SU\r\nEND:DAYLIGHT\r\n\
BEGIN:STANDARD\r\nDTSTART:19671029T020000\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\n\
RRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU;UNTIL=20061029T060000Z\r\nEND:STANDARD\r\n\
BEGIN:STANDARD\r\nDTSTART:20071104T020000\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\n\
RRULE:FREQ=YEARLY;BYMONTH=11;BYMONTHDAY=1,2,3,4,5,6,7;BYDAY=SU\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n";
    let named = TimeZone::get("America/New_York").unwrap();
    for year in [1995, 2006, 2007, 2026] {
        for (month, day) in [(1, 15), (3, 7), (3, 15), (4, 1), (4, 9), (7, 1), (10, 24), (10, 31), (11, 8), (12, 25)] {
            let day = date(year, month, day);
            let hours = named.to_zoned(day.at(12, 0, 0, 0)).unwrap().offset().seconds() / 3600;
            assert_eq!(hours_on(new_york, day), hours, "on {day}");
        }
    }
}
