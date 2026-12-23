use jiff::civil::{date, datetime};

use super::{Component, Moment, Property, escape, parse, text_of, unescape};

const INVITATION: &str = "BEGIN:VCALENDAR\r\n\
PRODID:-//Google Inc//Google Calendar 70.9054//EN\r\n\
VERSION:2.0\r\n\
METHOD:REQUEST\r\n\
BEGIN:VEVENT\r\n\
DTSTART;TZID=Asia/Bangkok:20261207T090000\r\n\
DTEND;TZID=Asia/Bangkok:20261207T100000\r\n\
ORGANIZER;CN=Ploy Srisuk:mailto:ploy@example.com\r\n\
ATTENDEE;CUTYPE=INDIVIDUAL;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=\r\n\
\x20TRUE;CN=\"Nok, Design\";X-NUM-GUESTS=0:mailto:nok@example.com\r\n\
SUMMARY:Design review\\, round two\r\n\
DESCRIPTION:Agenda:\\n1. Reader\\n2. Composer\r\n\
BEGIN:VALARM\r\n\
ACTION:DISPLAY\r\n\
TRIGGER:-PT10M\r\n\
END:VALARM\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

#[test]
fn an_invitation_reads_into_its_parts_with_folded_lines_joined() {
    let calendar = parse(INVITATION).unwrap();
    assert_eq!(calendar.name, "VCALENDAR");
    assert_eq!(calendar.text("METHOD").as_deref(), Some("REQUEST"));
    let event = calendar.components_named("VEVENT").next().unwrap();
    assert_eq!(event.text("SUMMARY").as_deref(), Some("Design review, round two"));
    assert_eq!(event.text("DESCRIPTION").as_deref(), Some("Agenda:\n1. Reader\n2. Composer"));
    let attendee = event.property("ATTENDEE").unwrap();
    assert_eq!(attendee.param_value("rsvp"), Some("TRUE"), "folded mid-parameter");
    assert_eq!(attendee.param_value("CN"), Some("Nok, Design"), "quoted");
    assert_eq!(attendee.value, "mailto:nok@example.com");
    assert_eq!(event.property("ORGANIZER").unwrap().value, "mailto:ploy@example.com", "a colon in the value");
    assert_eq!(event.components_named("VALARM").next().unwrap().text("TRIGGER").as_deref(), Some("-PT10M"));
}

#[test]
fn moments_read_as_dates_instants_and_wall_clock_times() {
    let calendar = parse(INVITATION).unwrap();
    let event = &calendar.components[0];
    let start = event.property("DTSTART").unwrap().moment();
    let at = datetime(2026, 12, 7, 9, 0, 0, 0);
    assert_eq!(start, Some(Moment::Local { at, zone: Some("Asia/Bangkok".to_owned()) }));
    assert_eq!(Property::new("DTSTART", "20261207").moment(), Some(Moment::Date(date(2026, 12, 7))));
    let utc = Property::new("DTSTART", "20261207T020000Z").moment();
    assert_eq!(utc, Some(Moment::At("2026-12-07T02:00:00Z".parse().unwrap())));
    assert_eq!(Property::new("DTSTART", "20261207T090000").moment(), Some(Moment::Local { at, zone: None }));
    assert_eq!(Property::new("DTSTART", "20261207T0900").moment(), Some(Moment::Local { at, zone: None }));
    assert_eq!(Property::new("DTSTART", "soon").moment(), None);
    let date_with_a_time = Property::new("DTSTART", "20261207T000000").param("VALUE", "DATE");
    assert_eq!(date_with_a_time.moment(), Some(Moment::Date(date(2026, 12, 7))));
}

#[test]
fn bare_line_feeds_and_tab_folds_read_too() {
    let text = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:One\n\ttwo\nEND:VEVENT\nEND:VCALENDAR";
    let event = &parse(text).unwrap().components[0];
    assert_eq!(event.text("SUMMARY").as_deref(), Some("Onetwo"));
}

#[test]
fn a_line_inside_a_part_that_isnt_a_property_is_passed_over() {
    let text = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nfolded badly\r\nUID:a\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let event = &parse(text).unwrap().components[0];
    assert_eq!(event.properties, [Property::new("UID", "a")]);
}

#[test]
fn text_that_isnt_a_calendar_is_refused_saying_why() {
    let why = |text: &str| parse(text).unwrap_err().to_string();
    assert_eq!(why(""), "it is empty");
    assert_eq!(why("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\n"), "it ends before its parts do");
    assert_eq!(why("BEGIN:VCALENDAR\r\nEND:VEVENT\r\n"), "VEVENT ends where VCALENDAR should");
    assert_eq!(why("SUMMARY:Lunch\r\n"), "it says something outside any part");
    assert_eq!(why("END:VCALENDAR\r\n"), "a part ends that never began");
    assert_eq!(why("no colon here\r\n"), "“no colon here” isn’t a property");
    let deep = "BEGIN:A\r\n".repeat(9);
    assert_eq!(why(&deep), "its parts nest too deep");
}

#[test]
fn text_escapes_and_unescapes_both_ways() {
    let text = "Lunch; then a walk, maybe\\nothing\nSecond line\twith a tab";
    assert_eq!(escape(text), "Lunch\\; then a walk\\, maybe\\\\nothing\\nSecond line\twith a tab");
    assert_eq!(unescape(&escape(text)), text);
    assert_eq!(escape("one\r\ntwo\u{7}"), "one\\ntwo", "CRLF is one break; other control characters go");
}

#[test]
fn a_component_writes_with_crlf_and_lines_folded_at_75_octets_never_inside_a_character() {
    let mut reply = Component::new("vcalendar");
    reply.push(Property::new("METHOD", "REPLY"));
    let mut event = Component::new("VEVENT");
    event.push(
        Property::new("ATTENDEE", "mailto:nok@example.com").param("PARTSTAT", "ACCEPTED").param("CN", "Nok, Design"),
    );
    event.push(Property::text_of("SUMMARY", &"ประชุมทีม ".repeat(10)));
    reply.components.push(event);
    let written = reply.write();
    assert!(written.starts_with("BEGIN:VCALENDAR\r\nMETHOD:REPLY\r\nBEGIN:VEVENT\r\n"));
    assert!(written.contains("ATTENDEE;PARTSTAT=ACCEPTED;CN=\"Nok, Design\":mailto:nok@example.com\r\n"));
    assert!(written.ends_with("END:VEVENT\r\nEND:VCALENDAR\r\n"));
    assert!(written.split("\r\n").all(|line| line.len() <= 75), "{written}");
    assert_eq!(parse(&written).unwrap(), reply, "it reads back as it was");
}

#[test]
fn a_byte_order_mark_before_the_calendar_is_passed_over() {
    assert_eq!(parse(&format!("\u{feff}{INVITATION}")), parse(INVITATION));
}

#[test]
fn a_file_unfolds_as_octets_so_a_character_a_fold_split_is_whole_again() {
    assert_eq!(text_of(b"SUMMARY:Caf\xc3\r\n \xa9 au lait\r\n"), "SUMMARY:Caf\u{e9} au lait\r\n");
    assert_eq!(text_of(b"SUMMARY:Caf\xe9\r\n"), "SUMMARY:Caf\u{e9}\r\n", "not UTF-8: Latin-1");
    assert_eq!(text_of(b"A:b\n\tc\nD:e\r\n"), "A:bc\nD:e\r\n");
    let mut cut_short = "SUMMARY:ประชุม\r\nDESCRIPTION:วาระ".as_bytes().to_vec();
    cut_short.pop();
    assert_eq!(text_of(&cut_short), "SUMMARY:ประชุม\r\nDESCRIPTION:วาร\u{fffd}", "only what was cut is lost");
}

#[test]
fn a_parameter_says_quotes_carets_and_line_breaks_as_rfc_6868_writes_them() {
    let line = "ATTENDEE;CN=George Herman ^'Babe^' Ruth^nNew York^^:mailto:babe@example.com";
    let babe = Property::read(line).unwrap();
    assert_eq!(babe.param_value("CN"), Some("George Herman \"Babe\" Ruth\nNew York^"));
    assert_eq!(babe.line(), line);
    assert_eq!(Property::read("X;CN=^_^:v").unwrap().param_value("CN"), Some("^_^"), "a caret alone is itself");
}

#[test]
fn a_stray_break_in_a_value_starts_no_line_of_its_own() {
    let organizer = Property::new("ORGANIZER", "mailto:a@example.com\r\nSTATUS:CANCELLED\rX:1");
    assert_eq!(organizer.line(), "ORGANIZER:mailto:a@example.comSTATUS:CANCELLEDX:1");
}

#[test]
fn a_parameter_of_several_values_reads_them_all() {
    let line = "ATTENDEE;MEMBER=\"mailto:a@example.com\",\"mailto:b@example.com\";CN=Jane:mailto:jane@example.com";
    let attendee = Property::read(line).unwrap();
    assert_eq!(attendee.value, "mailto:jane@example.com");
    assert_eq!(attendee.param_value("MEMBER"), Some("mailto:a@example.com,mailto:b@example.com"));
    assert_eq!(attendee.param_value("CN"), Some("Jane"));
    assert_eq!(Property::read("X-A;B=c,\"d:e\":f").unwrap().param_value("B"), Some("c,d:e"));
}
