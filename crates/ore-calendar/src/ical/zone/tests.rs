use jiff::Timestamp;
use jiff::civil::date;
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

fn zone(text: &str) -> TimeZone {
    defined_zone(&parse(text).unwrap()).unwrap()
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
    assert!(defined_zone(&parse(nothing).unwrap()).is_none());
}
