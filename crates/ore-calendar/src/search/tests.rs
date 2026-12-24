use std::collections::HashMap;
use std::sync::Arc;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ore_core::search::SearchQuery;

use super::{Found, Index, MOST, service_searches};
use crate::calendar::CalendarId;
use crate::event::{Attachment, Attendee, Event, Person, Series, Status};
use crate::recurrence::Recurrence;
use crate::time::{EventTime, InstanceStart};
use crate::timeline::Timeline;

const WORK: CalendarId = CalendarId(1);
const HOME: CalendarId = CalendarId(2);

/// Monday 7 December 2026, noon.
fn now() -> Timestamp {
    at("2026-12-07T12:00:00Z")
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

/// An hour-long event on WORK starting `start`.
fn event(remote: &str, title: &str, start: &str) -> Event {
    let start = at(start);
    let time = EventTime::timed(start, start + SignedDuration::from_hours(1), Some("UTC"));
    Event { title: title.to_owned(), ..Event::new(WORK, remote, time) }
}

fn weekly(remote: &str, title: &str, start: &str, count: u32) -> Event {
    let line = format!("RRULE:FREQ=WEEKLY;COUNT={count}");
    Event { series: Series::Recurring(Recurrence { lines: vec![line] }), ..event(remote, title, start) }
}

fn find(events: &[Event], typed: &str) -> Found {
    let events: Vec<Arc<Event>> = events.iter().cloned().map(Arc::new).collect();
    let order = HashMap::from([(WORK, 0), (HOME, 1)]);
    let timeline = Timeline::of(&events, |_| TimeZone::UTC);
    Index::new(&timeline, |_| true, order).search(&SearchQuery::parse(typed), now(), &TimeZone::UTC, true)
}

/// The titles found, coming then past.
fn titles(events: &[Event], typed: &str) -> (Vec<String>, Vec<String>) {
    let found = find(events, typed);
    let titles = |list: &[crate::Occurrence]| list.iter().map(|o| o.event.title.clone()).collect();
    (titles(&found.coming), titles(&found.past))
}

/// The titles found, coming and past together.
fn all(events: &[Event], typed: &str) -> Vec<String> {
    let (mut coming, past) = titles(events, typed);
    coming.extend(past);
    coming
}

#[test]
fn words_are_found_from_where_they_start_in_the_title_place_details_and_people() {
    let events = [
        event("a", "Design review", "2026-12-08T09:00:00Z"),
        Event { location: "Bangkok office".to_owned(), ..event("b", "Lunch", "2026-12-09T09:00:00Z") },
        Event {
            details: "<p>Bring the <b>road</b>map&nbsp;&amp; notes</p>".to_owned(),
            ..event("c", "Planning", "2026-12-10T09:00:00Z")
        },
        Event {
            attendees: vec![Attendee { name: Some("Ploy Chan".to_owned()), ..Attendee::new("ploy@example.com") }],
            ..event("d", "One to one", "2026-12-11T09:00:00Z")
        },
    ];
    assert_eq!(all(&events, "rev"), ["Design review"], "from where a word starts");
    assert_eq!(all(&events, "view"), Vec::<String>::new(), "not from inside one");
    assert_eq!(all(&events, "bangkok"), ["Lunch"]);
    assert_eq!(all(&events, "roadmap notes"), ["Planning"], "details read as a person reads them");
    assert_eq!(all(&events, "nbsp"), Vec::<String>::new(), "a reference is the character it stands for");
    assert_eq!(all(&events, "ploy"), ["One to one"]);
    assert_eq!(all(&events, "example.com"), ["One to one"], "an address");
}

#[test]
fn operators_narrow_where_words_are_looked_for() {
    let organizer =
        Person { name: Some("Ploy".to_owned()), email: Some("ploy@example.com".to_owned()), is_self: false };
    let events = [
        Event { organizer: Some(organizer), ..event("a", "Sprint review", "2026-12-08T09:00:00Z") },
        Event {
            attendees: vec![Attendee::new("ploy@example.com")],
            location: "Review room".to_owned(),
            ..event("b", "Standup", "2026-12-09T09:00:00Z")
        },
        Event {
            attachments: vec![Attachment {
                title: "Budget.xlsx".to_owned(),
                link: "https://example.com/budget".to_owned(),
                mime_type: None,
                icon: None,
            }],
            ..event("c", "Budget", "2026-12-10T09:00:00Z")
        },
    ];
    assert_eq!(all(&events, "subject:review"), ["Sprint review"], "titles alone");
    assert_eq!(all(&events, "review"), ["Sprint review", "Standup"]);
    assert_eq!(all(&events, "from:ploy"), ["Sprint review"], "who organized it");
    assert_eq!(all(&events, "to:ploy"), ["Standup"], "its guests");
    assert_eq!(all(&events, "cc:ploy"), ["Standup"]);
    assert_eq!(all(&events, "filename:xlsx"), ["Budget"]);
}

#[test]
fn words_can_be_left_out_or_given_as_choices() {
    let events = [
        event("a", "Team lunch", "2026-12-08T09:00:00Z"),
        event("b", "Team dinner", "2026-12-09T09:00:00Z"),
        event("c", "Team standup", "2026-12-10T09:00:00Z"),
    ];
    assert_eq!(all(&events, "team -lunch"), ["Team dinner", "Team standup"]);
    assert_eq!(all(&events, "lunch OR dinner"), ["Team lunch", "Team dinner"]);
    assert_eq!(all(&events, "\"team standup\""), ["Team standup"]);
}

#[test]
fn a_search_with_no_word_to_look_for_finds_nothing() {
    let events = [event("a", "Team lunch", "2026-12-08T09:00:00Z")];
    for typed in ["", "   ", "-lunch", "is:unread", "after:2026/01/01"] {
        assert!(find(&events, typed).is_empty(), "{typed:?}");
    }
}

#[test]
fn after_and_before_narrow_the_words_to_the_days_between() {
    let events = [
        event("a", "Sync early", "2026-12-01T09:00:00Z"),
        event("b", "Sync mid", "2026-12-10T09:00:00Z"),
        event("c", "Sync late", "2026-12-20T09:00:00Z"),
        weekly("w", "Sync weekly", "2026-11-02T09:00:00Z", 20),
    ];
    assert_eq!(all(&events, "sync after:2026-12-05 before:2026-12-15"), ["Sync mid", "Sync weekly"]);
    let found = find(&events, "weekly after:2027-01-01");
    let first: Vec<_> = found.coming.iter().map(|o| o.instance).collect();
    assert_eq!(first, [Some(InstanceStart::At(at("2027-01-04T09:00:00Z")))], "a series by its first time in them");
    assert!(find(&events, "weekly after:2028-01-01").is_empty(), "nor one with none in them");
    assert_eq!(all(&events, "sync before:2026-12-02"), ["Sync early", "Sync weekly"]);
    let overnight = [event("n", "Sync overnight", "2026-12-09T23:30:00Z")];
    assert_eq!(all(&overnight, "sync after:2026-12-10"), ["Sync overnight"]);
    assert!(find(&overnight, "sync after:2026-12-10 before:2026-12-10").is_empty(), "no days between");
}

#[test]
fn a_series_that_comes_seldom_is_found_however_far_ahead() {
    let line = "RRULE:FREQ=YEARLY;INTERVAL=9;BYMONTH=2;BYMONTHDAY=29".to_owned();
    let seldom = Event {
        series: Series::Recurring(Recurrence { lines: vec![line] }),
        ..event("s", "Leap", "2024-02-29T09:00:00Z")
    };
    let found = find(&[seldom], "leap after:2026-01-01");
    assert_eq!(found.coming[0].instance, Some(InstanceStart::At(at("2060-02-29T09:00:00Z"))));
}

#[test]
fn series_that_never_end_are_found_from_a_day_on_without_placing_all_their_years() {
    // Placed to the last year there is, these take minutes.
    let daily = |n: usize| Event {
        series: Series::Recurring(Recurrence { lines: vec!["RRULE:FREQ=DAILY".to_owned()] }),
        ..event(&format!("d{n}"), "Standup", "2020-01-06T09:00:00Z")
    };
    let events: Vec<Event> = (0..MOST).map(daily).collect();
    let found = find(&events, "standup after:2026-12-10");
    let tenth = Some(InstanceStart::At(at("2026-12-10T09:00:00Z")));
    assert_eq!(found.coming.iter().filter(|standup| standup.instance == tenth).count(), MOST);
}

#[test]
fn coming_events_come_soonest_first_and_past_ones_by_the_latest_day_first() {
    let events = [
        event("a", "Sync later", "2026-12-20T09:00:00Z"),
        event("b", "Sync soon", "2026-12-08T09:00:00Z"),
        // Started at 11:30, ends at 12:30: on now, so coming.
        event("c", "Sync now", "2026-12-07T11:30:00Z"),
        event("d", "Sync long ago", "2026-01-05T09:00:00Z"),
        event("e", "Sync this morning", "2026-12-07T09:00:00Z"),
        event("f", "Sync at dawn", "2026-12-07T06:00:00Z"),
    ];
    let (coming, past) = titles(&events, "sync");
    assert_eq!(coming, ["Sync now", "Sync soon", "Sync later"]);
    assert_eq!(past, ["Sync at dawn", "Sync this morning", "Sync long ago"], "a day's in the order they happened");
}

#[test]
fn a_series_is_found_once_by_its_next_time_else_its_last() {
    let events = [
        weekly("w", "Weekly standup", "2026-11-02T09:00:00Z", 20),
        weekly("o", "Old standup", "2025-01-06T09:00:00Z", 10),
        weekly("f", "Far standup", "2020-01-06T09:00:00Z", 3),
    ];
    let found = find(&events, "standup");
    let next: Vec<_> = found.coming.iter().map(|o| (o.event.title.as_str(), o.instance)).collect();
    assert_eq!(next, [("Weekly standup", Some(InstanceStart::At(at("2026-12-14T09:00:00Z"))))]);
    let last: Vec<_> = found.past.iter().map(|o| (o.event.title.as_str(), o.instance)).collect();
    assert_eq!(
        last,
        [("Old standup", Some(InstanceStart::At(at("2025-03-10T09:00:00Z"))))],
        "a series over more than two years ago isn't looked through"
    );
}

#[test]
fn an_instance_changed_on_its_own_is_found_as_itself_and_stands_for_its_time() {
    let series = weekly("w", "Weekly standup", "2026-11-02T09:00:00Z", 20);
    let next = InstanceStart::At(at("2026-12-14T09:00:00Z"));
    let moved = Event {
        series: Series::Instance { series: "w".to_owned(), start: next },
        ..event("w_moved", "Weekly standup", "2026-12-15T15:00:00Z")
    };
    let after = InstanceStart::At(at("2026-12-21T09:00:00Z"));
    let cancelled = Event {
        status: Status::Cancelled,
        series: Series::Instance { series: "w".to_owned(), start: after },
        ..event("w_gone", "Weekly standup", "2026-12-21T09:00:00Z")
    };
    let found = find(&[series, moved, cancelled], "standup");
    let starts: Vec<_> = found.coming.iter().map(|o| o.time.window(&TimeZone::UTC).start).collect();
    assert_eq!(
        starts,
        [at("2026-12-15T15:00:00Z"), at("2026-12-28T09:00:00Z")],
        "the moved instance where it went, and the series by the next time it makes"
    );
}

#[test]
fn cancelled_events_are_not_found() {
    let events = [Event { status: Status::Cancelled, ..event("a", "Team lunch", "2026-12-08T09:00:00Z") }];
    assert!(find(&events, "lunch").is_empty());
}

#[test]
fn copies_of_one_event_on_two_calendars_are_found_once() {
    let copy = |calendar| Event {
        calendar,
        uid: Some("u-1@example.com".to_owned()),
        ..event("a", "Kickoff", "2026-12-08T09:00:00Z")
    };
    let found = find(&[copy(HOME), copy(WORK)], "kickoff");
    assert_eq!(found.coming.len(), 1);
    let on: Vec<CalendarId> = found.coming[0].copies().map(|copy| copy.calendar).collect();
    assert_eq!(on, [WORK, HOME], "the calendar first in order stands for the others");
}

#[test]
fn each_list_holds_the_nearest_most_events() {
    let hours = |from: Timestamp, count: i64, step: i64| -> Vec<Event> {
        (0..count)
            .map(|n| {
                let start = from + SignedDuration::from_hours(step * (n + 1));
                event(&format!("e{step}-{n}"), &format!("Call {n}"), &start.to_string())
            })
            .collect()
    };
    let mut events = hours(now(), MOST as i64 + 5, 1);
    events.extend(hours(now() - SignedDuration::from_hours(1), MOST as i64 + 5, -1));
    let found = find(&events, "call");
    assert_eq!((found.coming.len(), found.past.len()), (MOST, MOST));
    assert_eq!(found.coming[0].event.title, "Call 0", "the soonest kept");
    let past: Vec<&str> = found.past.iter().map(|o| o.event.title.as_str()).collect();
    assert!(past.contains(&"Call 0"), "the latest kept");
    assert!(!past.contains(&format!("Call {}", MOST + 4).as_str()), "the earliest left out");
}

#[test]
fn thai_is_found_inside_words() {
    let events = [event("a", "การประชุมทีม", "2026-12-08T09:00:00Z")];
    assert_eq!(all(&events, "ประชุม"), ["การประชุมทีม"]);
}

/// What a calendar service's search is asked for when the person types `typed`.
fn asked(typed: &str) -> Vec<String> {
    service_searches(&SearchQuery::parse(typed))
}

#[test]
fn a_service_is_asked_for_the_words_every_event_found_holds() {
    assert_eq!(asked("budget review"), ["budget review"]);
    assert_eq!(asked("subject:budget from:ploy \"new office\""), ["budget ploy new office"]);
    // What such a search can't narrow by is left to the search here.
    assert_eq!(asked("budget -draft filename:sheet is:unread"), ["budget"]);
}

#[test]
fn a_service_is_asked_once_for_each_alternative_of_the_first_set() {
    assert_eq!(asked("review standup OR retro"), ["review standup", "review retro"]);
    assert_eq!(asked("plan a OR b c OR d"), ["plan a", "plan b"]);
    // A set with an alternative such a search can't look for narrows nothing: the next does.
    assert_eq!(asked("filename:deck OR plan lunch OR dinner"), ["lunch", "dinner"]);
    assert_eq!(asked("lunch OR lunch"), ["lunch"]);
}

#[test]
fn a_service_is_asked_nothing_for_a_search_it_cant_look_for() {
    assert!(asked("").is_empty());
    assert!(asked("-draft").is_empty());
    assert!(asked("filename:deck").is_empty());
    assert!(asked("before:2025/01/01 has:attachment").is_empty());
    assert!(asked("budget bcc:nok").is_empty(), "no event says that of anyone");
    assert_eq!(asked("budget -bcc:nok"), ["budget"]);
}
