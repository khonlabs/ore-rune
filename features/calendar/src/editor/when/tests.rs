use jiff::civil::date;
use ore_calendar::event::{Event as CalendarEvent, EventId};
use ore_calendar::store::EventPage;
use ore_calendar::time::EventTime;
use rune::{Key, Runtime};

use crate::editor::tests::{act, draft, key, press, type_into};
use crate::tests::{Host, OWN, click, host, meeting, shown, time_of, window};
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
fn a_time_out_of_the_day_is_never_taken() {
    let (mut rt, _) = editing(meeting(OWN, "Party", "2026-12-10T09:00:00Z", "2026-12-10T10:00:00Z"));
    type_time(&mut rt, "starts-time", "2575");
    press(&mut rt, Key::Enter);
    let EventTime::Timed { start, end, .. } = drafted(&rt) else { panic!("still at a time") };
    let clock = start.to_zoned(jiff::tz::TimeZone::UTC);
    assert_eq!(clock.date(), date(2026, 12, 10));
    assert_eq!(end.duration_since(start), jiff::SignedDuration::from_hours(1), "as long as it was");
}
