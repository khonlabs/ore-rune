use std::collections::HashMap;
use std::sync::Arc;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ore_core::search::SearchQuery;

use super::{Found, Index, MOST, plain, service_searches};
use crate::calendar::CalendarId;
use crate::event::{Attachment, Attendee, Event, Person, Series, Status};
use crate::recurrence::Recurrence;
use crate::time::{EventTime, InstanceStart};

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
    Index::new(&events, HashMap::new(), order).search(&SearchQuery::parse(typed), now(), &TimeZone::UTC)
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
    assert_eq!(found.coming[0].event.calendar, WORK, "the calendar first in order stands for the others");
    assert_eq!(found.coming[0].also_on, [HOME]);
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

#[test]
fn details_in_html_read_as_words() {
    assert_eq!(plain::text("Plain text stays"), "Plain text stays");
    assert_eq!(plain::text("<p>One</p><p>Two</p>"), " One  Two ", "blocks apart");
    assert_eq!(plain::text("Line<br>break"), "Line break");
    assert_eq!(plain::text("<b>Ore</b>s and <a href=\"x\">links</a>"), "Ores and links", "inline tags run on");
    assert_eq!(plain::text("Tom &amp; Jerry &lt;3 &quot;hi&quot; &#39;x&#39;"), "Tom & Jerry <3 \"hi\" 'x'");
    assert_eq!(plain::text("caf&#233; &#xE9;t&eacute;"), "café ét&eacute;", "numbered; unknown names stay");
    assert_eq!(plain::text("a < b && c > d"), "a < b && c > d", "no tag, no reference");
    assert_eq!(plain::text("x<!-- a > b -->y"), "xy", "comments");
    assert_eq!(plain::text("unclosed <b"), "unclosed <b");
    assert_eq!(plain::text("&#0;&#x110000;"), "&#0;&#x110000;", "nothing a person reads");
    assert_eq!(plain::text("ราคา &ไทย"), "ราคา &ไทย", "an & before letters many bytes long");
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
}
