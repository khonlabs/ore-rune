use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;

use super::{Invitation, Method};
use crate::event::{Attendee, Response};
use crate::ical::{Moment, parse};
use crate::recurrence::Recurrence;
use crate::time::{EventTime, InstanceStart};

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn bangkok() -> TimeZone {
    TimeZone::get("Asia/Bangkok").unwrap()
}

/// An invitation with the given lines in its one event.
fn with_event(lines: &str) -> String {
    format!("BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:e1\r\n{lines}END:VEVENT\r\nEND:VCALENDAR\r\n")
}

fn time_of(lines: &str) -> EventTime {
    Invitation::read(&with_event(lines), &bangkok()).unwrap().time
}

const GOOGLE: &str = "BEGIN:VCALENDAR\r\n\
PRODID:-//Google Inc//Google Calendar 70.9054//EN\r\n\
VERSION:2.0\r\n\
METHOD:REQUEST\r\n\
BEGIN:VEVENT\r\n\
DTSTART;TZID=Asia/Bangkok:20261207T090000\r\n\
DTEND;TZID=Asia/Bangkok:20261207T100000\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO\r\n\
EXDATE;TZID=Asia/Bangkok:20261228T090000\r\n\
ORGANIZER;CN=Ploy Srisuk:mailto:ploy@example.com\r\n\
UID:7kukuqrfedlm2f9t0vr2m2vrdo@google.com\r\n\
ATTENDEE;CUTYPE=INDIVIDUAL;ROLE=REQ-PARTICIPANT;PARTSTAT=ACCEPTED;CN=Ploy Srisuk;X-NUM-GUESTS=0:mailto:ploy@example.com\r\n\
ATTENDEE;CUTYPE=INDIVIDUAL;ROLE=OPT-PARTICIPANT;PARTSTAT=NEEDS-ACTION;CN=\"Nok, Design\";X-NUM-GUESTS=1:mailto:Nok@Example.com\r\n\
ATTENDEE;CUTYPE=ROOM;ROLE=REQ-PARTICIPANT;PARTSTAT=TENTATIVE;CN=Room 4:mailto:room4@resource.example.com\r\n\
ATTENDEE;PARTSTAT=DELEGATED;CN=Nobody:mailto:not-an-address\r\n\
SEQUENCE:2\r\n\
STATUS:CONFIRMED\r\n\
SUMMARY:Design review\\, weekly\r\n\
LOCATION:Room 4\r\n\
DESCRIPTION:Agenda:\\n1. Mocks\\n2. Copy\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

#[test]
fn a_google_invitation_reads_into_its_event() {
    let invitation = Invitation::read(GOOGLE, &TimeZone::UTC).unwrap();
    assert_eq!(invitation.method, Method::Request);
    assert_eq!(invitation.uid, "7kukuqrfedlm2f9t0vr2m2vrdo@google.com");
    assert_eq!((invitation.instance, invitation.sequence, invitation.cancelled), (None, 2, false));
    assert_eq!(invitation.title, "Design review, weekly");
    assert_eq!(invitation.details, "Agenda:\n1. Mocks\n2. Copy");
    assert_eq!(invitation.location, "Room 4");
    let start = at("2026-12-07T02:00:00Z");
    assert_eq!(invitation.time, EventTime::timed(start, at("2026-12-07T03:00:00Z"), Some("Asia/Bangkok")));
    let organizer = invitation.organizer.as_ref().unwrap();
    assert_eq!(
        (organizer.email.as_deref(), organizer.name.as_deref()),
        (Some("ploy@example.com"), Some("Ploy Srisuk"))
    );
    let guests: Vec<(&str, Response, bool, bool, bool, u32)> = invitation
        .attendees
        .iter()
        .map(|a| (a.email.as_str(), a.response, a.optional, a.resource, a.organizer, a.additional_guests))
        .collect();
    assert_eq!(
        guests,
        [
            ("ploy@example.com", Response::Accepted, false, false, true, 0),
            ("Nok@Example.com", Response::NeedsAction, true, false, false, 1),
            ("room4@resource.example.com", Response::Tentative, false, true, false, 0),
        ],
        "an attendee without an address is left out"
    );
    assert_eq!(invitation.attendees[1].name.as_deref(), Some("Nok, Design"));
    let lines = ["RRULE:FREQ=WEEKLY;BYDAY=MO", "EXDATE;TZID=Asia/Bangkok:20261228T090000"].map(str::to_owned);
    assert_eq!(invitation.recurrence, Some(Recurrence { lines: lines.to_vec() }));
    assert!(invitation.is_series());
    assert_eq!(
        invitation.guest(["someone@example.com", "nok@example.com"]).map(|a| a.response),
        Some(Response::NeedsAction)
    );
    assert!(invitation.guest(["someone@example.com"]).is_none());
}

#[test]
fn an_outlook_zone_reads_by_the_definition_the_invitation_carries() {
    let text = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\n\
BEGIN:VTIMEZONE\r\nTZID:W. Europe Standard Time\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n\
BEGIN:VEVENT\r\nUID:040000008200E00074C5B7101A82E008\r\n\
DTSTART;TZID=W. Europe Standard Time:20260615T140000\r\n\
DTEND;TZID=W. Europe Standard Time:20260615T150000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let invitation = Invitation::read(text, &bangkok()).unwrap();
    let EventTime::Timed { start, end, zone, .. } = invitation.time else { panic!("a time of day") };
    assert_eq!((start, end, zone), (at("2026-06-15T12:00:00Z"), at("2026-06-15T13:00:00Z"), None));
}

#[test]
fn a_series_sent_with_changed_instances_first_is_read_as_the_series() {
    let text = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\n\
BEGIN:VEVENT\r\nUID:s1\r\nRECURRENCE-ID:20261214T020000Z\r\nDTSTART:20261215T020000Z\r\nSUMMARY:Moved\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:s1\r\nDTSTART:20261207T020000Z\r\nRRULE:FREQ=WEEKLY\r\nSUMMARY:Standup\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";
    let invitation = Invitation::read(text, &bangkok()).unwrap();
    assert_eq!((invitation.title.as_str(), invitation.instance), ("Standup", None));
    let only_instance = text.replace(
        "BEGIN:VEVENT\r\nUID:s1\r\nDTSTART:20261207T020000Z\r\nRRULE:FREQ=WEEKLY\r\nSUMMARY:Standup\r\nEND:VEVENT\r\n",
        "",
    );
    let instance = Invitation::read(&only_instance, &bangkok()).unwrap();
    assert_eq!(instance.instance, Some(InstanceStart::At(at("2026-12-14T02:00:00Z"))));
    assert!(!instance.is_series());
    let day = Invitation::read(
        &with_event("RECURRENCE-ID;VALUE=DATE:20261214\r\nDTSTART;VALUE=DATE:20261215\r\n"),
        &bangkok(),
    );
    assert_eq!(day.unwrap().instance, Some(InstanceStart::Day(date(2026, 12, 14))));
}

#[test]
fn whole_days_last_a_day_at_least_and_a_length_wins_over_an_end() {
    let day = |start: i8, end: i8| EventTime::AllDay { start: date(2026, 12, start), end: date(2026, 12, end) };
    assert_eq!(time_of("DTSTART;VALUE=DATE:20261207\r\n"), day(7, 8));
    assert_eq!(time_of("DTSTART;VALUE=DATE:20261207\r\nDTEND;VALUE=DATE:20261210\r\n"), day(7, 10));
    assert_eq!(time_of("DTSTART;VALUE=DATE:20261207\r\nDTEND;VALUE=DATE:20261205\r\n"), day(7, 8));
    let both = "DTSTART;VALUE=DATE:20261207\r\nDTEND;VALUE=DATE:20261210\r\nDURATION:P1W\r\n";
    assert_eq!(time_of(both), day(7, 14));
    assert_eq!(time_of("DTSTART;VALUE=DATE:20261207\r\nDURATION:PT2H\r\n"), day(7, 8));
    assert_eq!(time_of("DTSTART;VALUE=DATE:20261207\r\nDTEND:20261210T090000Z\r\n"), day(7, 8), "an end at a time");
}

#[test]
fn a_length_counts_days_on_the_clock_of_the_start_and_a_harmful_one_is_passed_over() {
    let start = "DTSTART;TZID=America/New_York:20261031T120000\r\n";
    let timed = |start: &str, end: &str| EventTime::timed(at(start), at(end), Some("America/New_York"));
    let over_the_change = time_of(&format!("{start}DURATION:P1DT1H\r\n"));
    assert_eq!(over_the_change, timed("2026-10-31T16:00:00Z", "2026-11-01T18:00:00Z"), "25 hours from 12 to 13");
    assert_eq!(time_of(&format!("{start}DURATION:+PT90M\r\n")), timed("2026-10-31T16:00:00Z", "2026-10-31T17:30:00Z"));
    let end = "DTEND;TZID=America/New_York:20261031T130000\r\n";
    for harmful in ["P9999D", "-PT1H", "P1Y", "PT99999999999S", "soon"] {
        let fallback = time_of(&format!("{start}{end}DURATION:{harmful}\r\n"));
        assert_eq!(fallback, timed("2026-10-31T16:00:00Z", "2026-10-31T17:00:00Z"), "{harmful}");
    }
    assert_eq!(time_of(start), timed("2026-10-31T16:00:00Z", "2026-10-31T16:00:00Z"), "no end: no length");
    let before = "DTEND;TZID=America/New_York:20261031T110000\r\n";
    assert_eq!(time_of(&format!("{start}{before}")), timed("2026-10-31T16:00:00Z", "2026-10-31T16:00:00Z"));
}

#[test]
fn an_end_further_on_than_the_longest_length_is_passed_over_as_such_a_length_is() {
    let far = time_of("DTSTART:20261207T020000Z\r\nDTEND:99991231T235959Z\r\n");
    assert_eq!(far, EventTime::timed(at("2026-12-07T02:00:00Z"), at("2026-12-07T02:00:00Z"), None));
    let ten_years = time_of("DTSTART:20261207T020000Z\r\nDTEND:20361207T020000Z\r\n");
    assert_eq!(ten_years, EventTime::timed(at("2026-12-07T02:00:00Z"), at("2036-12-07T02:00:00Z"), None));
    let days = time_of("DTSTART;VALUE=DATE:20261207\r\nDTEND;VALUE=DATE:99991231\r\n");
    assert_eq!(days, EventTime::day(date(2026, 12, 7)));
}

#[test]
fn times_written_without_a_known_zone_are_read_where_the_person_is() {
    let floating = EventTime::timed(at("2026-12-07T02:00:00Z"), at("2026-12-07T03:00:00Z"), None);
    assert_eq!(time_of("DTSTART:20261207T090000\r\nDTEND:20261207T100000\r\n"), floating);
    let unknown = "DTSTART;TZID=Somewhere Else:20261207T090000\r\nDTEND;TZID=Somewhere Else:20261207T100000\r\n";
    assert_eq!(time_of(unknown), floating);
    let utc = EventTime::timed(at("2026-12-07T09:00:00Z"), at("2026-12-07T10:00:00Z"), None);
    assert_eq!(time_of("DTSTART:20261207T090000Z\r\nDTEND:20261207T100000Z\r\n"), utc);
}

#[test]
fn a_flight_lands_in_the_zone_its_end_is_written_in() {
    let flight = "DTSTART;TZID=Asia/Bangkok:20261207T090000\r\nDTEND;TZID=Asia/Tokyo:20261207T170000\r\n";
    let time = time_of(flight);
    let expected = EventTime::Timed {
        start: at("2026-12-07T02:00:00Z"),
        end: at("2026-12-07T08:00:00Z"),
        zone: Some("Asia/Bangkok".to_owned()),
        end_zone: Some("Asia/Tokyo".to_owned()),
    };
    assert_eq!(time, expected);
}

#[test]
fn a_cancellation_or_a_cancelled_event_calls_it_off() {
    let cancel = with_event("DTSTART:20261207T090000Z\r\n").replace("METHOD:REQUEST", "METHOD:CANCEL");
    let cancelled = Invitation::read(&cancel, &bangkok()).unwrap();
    assert_eq!((cancelled.method, cancelled.cancelled), (Method::Cancel, true));
    let status = Invitation::read(&with_event("DTSTART:20261207T090000Z\r\nSTATUS:CANCELLED\r\n"), &bangkok());
    assert!(status.unwrap().cancelled);
    let no_method = with_event("DTSTART:20261207T090000Z\r\n").replace("METHOD:REQUEST\r\n", "");
    assert_eq!(Invitation::read(&no_method, &bangkok()).unwrap().method, Method::Publish);
    let counter = with_event("DTSTART:20261207T090000Z\r\n").replace("REQUEST", "x-proposal");
    assert_eq!(Invitation::read(&counter, &bangkok()).unwrap().method, Method::Other("x-proposal".to_owned()));
}

#[test]
fn an_invitation_without_an_event_a_uid_or_a_start_is_refused_saying_why() {
    let why = |text: &str| Invitation::read(text, &bangkok()).unwrap_err().to_string();
    assert_eq!(why("BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nEND:VCALENDAR\r\n"), "it holds no event");
    let no_uid = with_event("DTSTART:20261207T090000Z\r\n").replace("UID:e1", "UID: ");
    assert_eq!(why(&no_uid), "its event has no UID");
    assert_eq!(why(&with_event("DTSTART:tomorrow\r\n")), "its event's time can't be read");
    assert_eq!(why("hello"), "“hello” isn’t a property");
}

#[test]
fn an_answer_is_written_as_a_reply_its_organizer_reads_back() {
    let invitation = Invitation::read(GOOGLE, &bangkok()).unwrap();
    let guest = invitation.guest(["nok@example.com"]).unwrap().clone();
    let now = at("2026-12-06T10:30:00Z");
    let reply = invitation.reply(&guest, Response::Tentative, Some("  Late by 10 minutes; sorry "), now).unwrap();
    assert!(reply.starts_with("BEGIN:VCALENDAR\r\n") && reply.ends_with("END:VCALENDAR\r\n"));
    let calendar = parse(&reply).unwrap();
    assert_eq!(calendar.text("METHOD").as_deref(), Some("REPLY"));
    let event = &calendar.components[0];
    assert_eq!(event.text("UID").as_deref(), Some("7kukuqrfedlm2f9t0vr2m2vrdo@google.com"));
    assert_eq!(event.text("SEQUENCE").as_deref(), Some("2"));
    assert_eq!(event.property("DTSTAMP").and_then(|stamp| stamp.moment()), Some(Moment::At(now)));
    assert_eq!(event.text("COMMENT").as_deref(), Some("Late by 10 minutes; sorry"));
    let attendee = event.property("ATTENDEE").unwrap();
    assert_eq!(attendee.value, "mailto:Nok@Example.com");
    assert_eq!(
        (attendee.param_value("PARTSTAT"), attendee.param_value("CN")),
        (Some("TENTATIVE"), Some("Nok, Design"))
    );
    assert_eq!(event.property("ORGANIZER").map(|organizer| organizer.value.as_str()), Some("mailto:ploy@example.com"));
    let read_back = Invitation::read(&reply, &bangkok()).unwrap();
    assert_eq!(read_back.method, Method::Reply);
    assert_eq!(read_back.uid, invitation.uid, "a reply is matched to its event by its UID");
    let EventTime::Timed { start, end, .. } = read_back.time else { panic!("a time of day") };
    assert_eq!((start, end), (at("2026-12-07T02:00:00Z"), at("2026-12-07T03:00:00Z")), "the time answered");
    let answered = Attendee { name: guest.name.clone(), response: Response::Tentative, ..Attendee::new(&guest.email) };
    assert_eq!(read_back.attendees, [answered], "only the answer: the guest's role is the organizer's to say");
    assert!(invitation.reply(&guest, Response::NeedsAction, None, now).is_none(), "no answer is no reply");
}

#[test]
fn an_answer_to_one_instance_names_the_instance() {
    let text = with_event(
        "RECURRENCE-ID;VALUE=DATE:20261214\r\nDTSTART;VALUE=DATE:20261215\r\nORGANIZER:mailto:ploy@example.com\r\n",
    );
    let invitation = Invitation::read(&text, &bangkok()).unwrap();
    let reply =
        invitation.reply(&Attendee::new("me@example.com"), Response::Accepted, None, at("2026-12-06T10:30:00Z"));
    let calendar = parse(&reply.unwrap()).unwrap();
    let instance = calendar.components[0].property("RECURRENCE-ID").unwrap();
    assert_eq!((instance.value.as_str(), instance.param_value("VALUE")), ("20261214", Some("DATE")));
    let without_organizer = Invitation { organizer: None, ..invitation };
    assert!(
        without_organizer
            .reply(&Attendee::new("me@example.com"), Response::Accepted, None, at("2026-12-06T10:30:00Z"))
            .is_none()
    );
}
