use jiff::civil::date;
use ore_calendar::event::{Event as CalendarEvent, EventId, Series};
use ore_calendar::store::EventPage;
use ore_calendar::time::{EventTime, zone_named};
use rune::{Key, Runtime};

use crate::editor::Bound;
use crate::editor::tests::{act, draft, key, press, save, type_into};
use crate::tests::{Host, OWN, all_day, at, click, host, meeting, now, shown, time_of, window};
use crate::{Kind, actions};

/// The editor open on `event`, one of the account's own.
fn editing(event: CalendarEvent) -> (Runtime<Host>, EventId) {
    let id = event.id();
    let mut host = host(Kind::Week);
    host.store.apply_events(EventPage { calendar: OWN, events: vec![event], removed: Vec::new(), listing: None });
    let mut rt = window(host);
    assert!(act(&mut rt, |host| actions::edit(host, &id)));
    (rt, id)
}

/// Types `digits` over the time in field `name`, from its hour on.
fn type_time(rt: &mut Runtime<Host>, name: &str, digits: &str) {
    click(rt, &key(&format!("{name}-hour")));
    for digit in digits.chars() {
        press(rt, Key::Text(digit.to_string()));
    }
}

fn utc(start: &str, end: &str) -> EventTime {
    EventTime::timed(at(start), at(end), Some("UTC"))
}

fn drafted(rt: &Runtime<Host>) -> EventTime {
    draft(rt).expect("the editor is open").event().time.clone()
}

#[test]
fn an_edit_that_leaves_the_time_alone_keeps_it_to_the_second() {
    let call = meeting(OWN, "Call", "2026-12-10T09:00:30Z", "2026-12-10T09:20:45Z");
    let (mut rt, id) = editing(call.clone());
    // Through the time's field and out of it, changing nothing there.
    click(&mut rt, &key("starts-time-hour"));
    type_into(&mut rt, "location", "Room 5");
    click(&mut rt, &key("save"));
    assert!(!shown(&rt, &key("save")));
    assert_eq!(rt.state.store.event(&id).unwrap().location, "Room 5");
    assert_eq!(time_of(&rt, &id), call.time);
}

#[test]
fn an_end_typed_before_the_start_is_the_next_days() {
    let (mut rt, id) = editing(meeting(OWN, "Party", "2026-12-10T22:00:00Z", "2026-12-10T23:00:00Z"));
    type_time(&mut rt, "ends-time", "0130");
    press(&mut rt, Key::Enter);
    assert_eq!(drafted(&rt), utc("2026-12-10T22:00:00Z", "2026-12-11T01:30:00Z"));
    type_time(&mut rt, "ends-time", "2330");
    press(&mut rt, Key::Enter);
    assert_eq!(drafted(&rt), utc("2026-12-10T22:00:00Z", "2026-12-10T23:30:00Z"), "the same evening again");
    // Typed and saved before the field is left.
    type_time(&mut rt, "ends-time", "02");
    save(&mut rt);
    assert_eq!(time_of(&rt, &id), utc("2026-12-10T22:00:00Z", "2026-12-11T02:30:00Z"));
}

#[test]
fn a_time_out_of_the_day_is_never_taken() {
    let (mut rt, _) = editing(meeting(OWN, "Party", "2026-12-10T09:00:00Z", "2026-12-10T10:00:00Z"));
    type_time(&mut rt, "starts-time", "2575");
    press(&mut rt, Key::Enter);
    let EventTime::Timed { start, end, .. } = drafted(&rt) else { panic!("still at a time") };
    let clock = start.to_zoned(jiff::tz::TimeZone::UTC);
    assert_eq!(clock.date(), date(2026, 12, 10));
    assert_eq!(end.duration_since(start), jiff::SignedDuration::from_hours(1), "as long as it was");
}

#[test]
fn days_switched_to_a_time_and_back_are_the_same_days() {
    let trip = all_day(OWN, "Trip", date(2026, 12, 8), date(2026, 12, 10));
    let (mut rt, _) = editing(trip.clone());
    click(&mut rt, &key("all-day"));
    assert_eq!(drafted(&rt), utc("2026-12-08T09:00:00Z", "2026-12-10T10:00:00Z"));
    click(&mut rt, &key("all-day"));
    assert_eq!(drafted(&rt), trip.time);
    assert!(!draft(&rt).unwrap().has_changes(), "nothing to save, or to ask about");
}

#[test]
fn a_new_time_zone_shows_the_events_time_on_its_clocks_and_saving_leaves_the_time_alone() {
    let call = meeting(OWN, "Call", "2026-12-10T09:00:00Z", "2026-12-10T10:00:00Z");
    let (mut rt, id) = editing(call.clone());
    // One end typed and its field not yet left, as the person’s clock turns to another zone’s.
    type_time(&mut rt, "ends-time", "11");
    act(&mut rt, |host| host.half.keep_time(now(), zone_named("Asia/Bangkok").unwrap()));
    let fields = &rt.state.half.editor.editor().unwrap().fields;
    assert_eq!(fields.bound(Bound::Start).value(false), Some(date(2026, 12, 10).at(16, 0, 0, 0)));
    assert_eq!(fields.bound(Bound::End).value(false), Some(date(2026, 12, 10).at(18, 0, 0, 0)));
    save(&mut rt);
    assert_eq!(time_of(&rt, &id), utc("2026-12-10T09:00:00Z", "2026-12-10T11:00:00Z"));
}

#[test]
fn one_event_of_a_series_that_says_more_than_the_sheet_shows_keeps_its_rule() {
    let lines = vec!["RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1".to_owned()];
    let series = Series::Recurring(ore_calendar::recurrence::Recurrence { lines: lines.clone() });
    let payday = CalendarEvent { series, ..meeting(OWN, "Payday", "2026-11-30T09:00:00Z", "2026-11-30T09:30:00Z") };
    let mut host = host(Kind::Month);
    host.store.apply_events(EventPage { calendar: OWN, events: vec![payday], removed: Vec::new(), listing: None });
    let mut rt = window(host);
    let december = EventId {
        calendar: OWN,
        event: "Payday".to_owned(),
        instance: Some(ore_calendar::time::InstanceStart::At(at("2026-12-31T09:00:00Z"))),
    };
    assert!(act(&mut rt, |host| actions::edit(host, &december)));
    let part = |name: &str| super::super::custom_repeat::key(name);
    assert!(act(&mut rt, crate::custom_repeat));
    click(&mut rt, &part("done"));
    assert!(!draft(&rt).unwrap().has_changes(), "opened and closed, it is as it was");
    act(&mut rt, crate::custom_repeat);
    click(&mut rt, &format!("{}/segment2", part("ends")));
    click(&mut rt, &part("done"));
    let Series::Recurring(repeats) = &draft(&rt).unwrap().event().series else { panic!("still a series") };
    assert_eq!(repeats.lines, ["RRULE:FREQ=MONTHLY;COUNT=10;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1"]);
}
