use std::sync::Arc;

use jiff::civil::date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ore_calendar::alert::Lead;
use ore_calendar::event::{Conference, EntryKind, EntryPoint};
use ore_calendar::{CalendarId, Event, EventId, EventTime, InstanceStart, Occurrence};
use rune_notify::Notification;

use super::{Act, alert_of, lead, name, notification};

const WORK: CalendarId = CalendarId(4);

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn standup() -> Event {
    let start = at("2026-12-07T10:00:00Z");
    let time = EventTime::timed(start, start + SignedDuration::from_mins(30), None);
    Event { title: "Stand-up".to_owned(), ..Event::new(WORK, "standup", time) }
}

fn occurrence(event: Event) -> Occurrence {
    let time = event.time.clone();
    Occurrence::new(Arc::new(event), time, None)
}

#[test]
fn an_alert_is_named_by_its_occurrence_and_found_again_by_that_name() {
    let ids = [
        EventId { calendar: WORK, event: "standup".into(), instance: None },
        EventId { calendar: WORK, event: "weekly".into(), instance: Some(InstanceStart::Day(date(2026, 12, 8))) },
        EventId {
            calendar: WORK,
            event: "abc.def_ghi".into(),
            instance: Some(InstanceStart::At(at("2026-12-08T09:00:00Z"))),
        },
    ];
    for id in ids {
        assert_eq!(alert_of(&name(&id)), Some(id.clone()), "{}", name(&id));
    }
    assert_eq!(name(&EventId { calendar: WORK, event: "standup".into(), instance: None }), "event.4.-.standup");
    for other in ["mail.12", "summary.3", "event.x.-.standup", "event.4.someday.standup", "event.4"] {
        assert_eq!(alert_of(other), None, "{other}");
    }
}

#[test]
fn an_alert_says_how_soon_its_event_starts_in_the_largest_whole_units() {
    let said = [
        (Lead::Minutes(0), "Starting now"),
        (Lead::Minutes(1), "In 1 minute"),
        (Lead::Minutes(10), "In 10 minutes"),
        (Lead::Minutes(60), "In 1 hour"),
        (Lead::Minutes(90), "In 1 hour 30 minutes"),
        (Lead::Minutes(120), "In 2 hours"),
        (Lead::Minutes(1_440), "In 1 day"),
        (Lead::Minutes(2_880), "In 2 days"),
        (Lead::Minutes(1_500), "In 25 hours"),
        (Lead::Minutes(-5), "Started 5 minutes ago"),
        (Lead::Days(0), "Today"),
        (Lead::Days(-1), "Today"),
        (Lead::Days(1), "Tomorrow"),
        (Lead::Days(3), "In 3 days"),
    ];
    for (given, words) in said {
        assert_eq!(lead(given), words, "{given:?}");
    }
}

#[test]
fn an_alert_gives_the_title_when_and_how_soon_and_where_and_offers_snooze() {
    let posted = notification(&occurrence(standup()), at("2026-12-07T09:50:00Z"), &TimeZone::UTC);
    let expected = Notification::new("event.4.-.standup", "Stand-up")
        .body("10:00 – 10:30 · In 10 minutes")
        .sound(true)
        .action("snooze", "Snooze 5 Minutes");
    assert_eq!(posted, expected);

    let somewhere = Event { title: "  ".to_owned(), location: "Room 4".to_owned(), ..standup() };
    let posted = notification(&occurrence(somewhere), at("2026-12-07T10:05:00Z"), &TimeZone::UTC);
    let expected = Notification::new("event.4.-.standup", "(No title)")
        .body("10:00 – 10:30 · Started 5 minutes ago\nRoom 4")
        .sound(true)
        .action("snooze", "Snooze 5 Minutes");
    assert_eq!(posted, expected);
}

#[test]
fn an_alert_of_an_event_with_a_video_call_offers_to_join_it() {
    let video =
        EntryPoint { kind: EntryKind::Video, uri: "https://meet.example.com/abc".to_owned(), label: None, code: None };
    let call = Event {
        conference: Some(Box::new(Conference { entry_points: vec![video], ..Conference::default() })),
        ..standup()
    };
    let posted = notification(&occurrence(call), at("2026-12-07T09:50:00Z"), &TimeZone::UTC);
    let expected = Notification::new("event.4.-.standup", "Stand-up")
        .body("10:00 – 10:30 · In 10 minutes")
        .sound(true)
        .action("join", "Join")
        .action("snooze", "Snooze 5 Minutes");
    assert_eq!(posted, expected);
    assert_eq!(Act::of("join"), Some(Act::Join));
    assert_eq!(Act::of("snooze"), Some(Act::Snooze));
    assert_eq!(Act::of("read"), None, "a mail notification's button");
}

#[test]
fn an_all_day_alert_says_the_day_it_comes() {
    let holiday =
        Event { title: "Holiday".to_owned(), ..Event::new(WORK, "holiday", EventTime::day(date(2026, 12, 10))) };
    let posted = notification(&occurrence(holiday), at("2026-12-09T09:00:00Z"), &TimeZone::UTC);
    let expected = Notification::new("event.4.-.holiday", "Holiday")
        .body("All day · Tomorrow")
        .sound(true)
        .action("snooze", "Snooze 5 Minutes");
    assert_eq!(posted, expected);
}
