use jiff::{SignedDuration, Timestamp};

use super::{Effect, HOLD, Key, MOST_TROUBLES, Request, RequestId, Signal, Stage, Tries, Work, step};
use crate::calendar::CalendarId;
use crate::change::CalendarListChange;
use crate::event::{Event, EventId};
use crate::time::{EventTime, InstanceStart};

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn id(calendar: u64, event: &str, instance: Option<InstanceStart>) -> EventId {
    EventId { calendar: CalendarId(calendar), event: event.to_owned(), instance }
}

fn asked(stage: &mut Stage, now: Timestamp) {
    assert_eq!(step(stage, Signal::Tick(now)), Effect::Ask);
}

#[test]
fn a_request_is_held_before_it_is_asked_and_asked_once_until_answered() {
    let now = at("2026-12-07T09:00:00Z");
    let request = Request::new(RequestId(1), Work::Delete { target: id(1, "e", None) }, false, now + HOLD);
    let mut stage = request.stage.clone();
    assert_eq!(stage.due(), Some(now + HOLD));
    assert!(!request.reached);
    assert_eq!(step(&mut stage, Signal::Tick(now + SignedDuration::from_secs(4))), Effect::None, "still held");
    asked(&mut stage, now + HOLD);
    assert_eq!(stage, Stage::Asked { since: now + HOLD, tries: Tries { asked: 1, troubles: 0 } });
    assert_eq!(stage.due(), None);
    assert_eq!(step(&mut stage, Signal::Tick(now + HOLD)), Effect::None, "asked once until it is answered");
}

#[test]
fn an_unreachable_service_is_asked_again_later_each_time_without_end() {
    let mut stage = Stage::first(at("2026-12-07T09:00:00Z"));
    let mut now = at("2026-12-07T09:00:00Z");
    let mut waits = Vec::new();
    for _ in 0..12 {
        asked(&mut stage, now);
        assert_eq!(step(&mut stage, Signal::Unreachable(now)), Effect::Changed);
        let due = stage.due().unwrap();
        waits.push(due.duration_since(now).as_secs());
        now = due;
    }
    assert_eq!(&waits[..4], [15, 30, 60, 120]);
    assert_eq!(waits.last(), Some(&3_600), "never longer than an hour");
}

#[test]
fn trouble_that_keeps_coming_is_a_refusal() {
    let now = at("2026-12-07T09:00:00Z");
    let mut stage = Stage::first(now);
    for trouble in 1..MOST_TROUBLES {
        asked(&mut stage, now + SignedDuration::from_hours(i64::from(trouble)));
        let signal = Signal::Trouble { now, reason: "busy".to_owned() };
        assert_eq!(step(&mut stage, signal), Effect::Changed, "trouble {trouble}");
    }
    asked(&mut stage, now + SignedDuration::from_hours(9));
    let signal = Signal::Trouble { now, reason: "The server is busy".to_owned() };
    assert_eq!(step(&mut stage, signal), Effect::Failed);
    assert_eq!(stage, Stage::Failed { reason: "The server is busy".to_owned() });
}

#[test]
fn a_refused_request_waits_for_the_person_and_tries_afresh_when_asked_to() {
    let now = at("2026-12-07T09:00:00Z");
    let mut stage = Stage::first(now);
    asked(&mut stage, now);
    assert_eq!(step(&mut stage, Signal::Refused("Not allowed".to_owned())), Effect::Failed);
    assert_eq!(step(&mut stage, Signal::Tick(now + HOLD)), Effect::None, "no try until the person asks");
    assert_eq!(step(&mut stage, Signal::Hurry(now)), Effect::None);
    let later = now + SignedDuration::from_mins(3);
    assert_eq!(step(&mut stage, Signal::Retry(later)), Effect::Changed);
    assert_eq!(stage, Stage::first(later));
}

#[test]
fn hurrying_asks_at_once_what_waits_and_reopening_asks_again_what_was_on_its_way() {
    let now = at("2026-12-07T09:00:00Z");
    let mut stage = Stage::first(now + SignedDuration::from_mins(10));
    assert_eq!(step(&mut stage, Signal::Hurry(now)), Effect::Changed);
    assert_eq!(stage.due(), Some(now));
    assert_eq!(step(&mut stage, Signal::Hurry(now)), Effect::None, "already due");
    asked(&mut stage, now);
    let tries = Tries { asked: 1, troubles: 0 };
    assert_eq!(stage.clone().reopened(), Stage::Due { at: now, tries });
    let failed = Stage::Failed { reason: "No".to_owned() };
    assert_eq!(failed.reopened().due(), Some(Timestamp::MIN), "refused as Ore closed, no one was told");
}

#[test]
fn requests_wait_on_the_events_they_change_a_series_with_its_instances() {
    let instance = InstanceStart::At(at("2026-12-14T02:00:00Z"));
    let respond =
        Work::Respond { target: id(1, "s", Some(instance)), response: crate::event::Response::Accepted, comment: None };
    assert_eq!(respond.keys(), [Key::Event(id(1, "s", None))]);
    assert_eq!(respond.calendar(), CalendarId(1));
    let moved = Work::Move { event: id(1, "e", None), to: CalendarId(2) };
    assert_eq!(moved.keys(), [Key::Event(id(1, "e", None)), Key::Event(id(2, "e", None))]);
    assert_eq!(moved.calendar(), CalendarId(1), "asked of the calendar it leaves");
    let start = at("2026-12-14T02:00:00Z");
    let following = Event::new(CalendarId(1), "f", EventTime::timed(start, start, None));
    let split = Work::Split { series: id(1, "s", None), at: instance, following: Some(following) };
    assert_eq!(split.events().collect::<Vec<_>>(), [id(1, "s", None), id(1, "f", None)]);
    let listed = Work::ChangeCalendar { calendar: CalendarId(3), change: CalendarListChange::Selected(false) };
    assert_eq!(listed.keys(), [Key::Calendar(CalendarId(3))]);
    assert_eq!(listed.events().count(), 0);
}
