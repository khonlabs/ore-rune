use jiff::civil::date;
use ore_calendar::event::Response;
use ore_calendar::store::CalendarStore;
use ore_calendar::time::Window;

use super::*;
use crate::tests::{OWN, TEAM, invited, meeting, store};

/// Monday 7 to Sunday 13 December 2026.
fn week() -> Vec<Date> {
    (7..=13).map(|day| date(2026, 12, day)).collect()
}

fn drawn(store: &CalendarStore, days: &[Date], declined: bool) -> Drawn {
    let window = Window::days(days[0], *days.last().unwrap(), &TimeZone::UTC);
    Drawn::new(&store.occurrences(window, &TimeZone::UTC), days, &TimeZone::UTC, declined)
}

fn titles(occurrences: &[Occurrence]) -> Vec<&str> {
    occurrences.iter().map(|occurrence| occurrence.event.title.as_str()).collect()
}

#[test]
fn all_day_events_span_the_days_and_timed_ones_sit_on_theirs() {
    let drawn = drawn(&store(), &week(), true);
    assert_eq!(titles(&drawn.spanning), ["Offsite"]);
    assert_eq!(titles(&drawn.timed[1]), ["Standup"]);
    assert_eq!(titles(&drawn.timed[2]), ["Design review"]);
    assert!(drawn.timed[3].is_empty() && drawn.timed[6].is_empty());
}

#[test]
fn an_event_past_midnight_is_on_both_days_it_reaches() {
    let drawn = drawn(&store(), &week(), true);
    assert_eq!(titles(&drawn.timed[4]), ["Late call"]);
    assert_eq!(titles(&drawn.timed[5]), ["Late call"]);
}

#[test]
fn a_timed_event_a_day_or_longer_spans_the_days_as_a_bar() {
    let mut store = store();
    let trip = meeting(TEAM, "Trip", "2026-12-07T08:00:00Z", "2026-12-09T08:00:00Z");
    store.apply_events(ore_calendar::store::EventPage {
        calendar: TEAM,
        events: vec![trip],
        removed: Vec::new(),
        listing: None,
    });
    let drawn = drawn(&store, &week(), true);
    assert!(titles(&drawn.spanning).contains(&"Trip"));
    assert!(drawn.timed.iter().all(|day| !titles(day).contains(&"Trip")));
}

#[test]
fn where_the_person_works_is_written_under_the_date_not_drawn_as_an_event() {
    let drawn = drawn(&store(), &week(), true);
    assert_eq!(drawn.places[0], Some(WorkPlace::Office { label: Some("Bangkok HQ".to_owned()) }));
    assert!(drawn.places[1..].iter().all(Option::is_none));
    assert!(!titles(&drawn.spanning).iter().any(|title| title.starts_with("works-")));
}

#[test]
fn declined_events_stay_only_while_the_person_shows_them() {
    let hidden = drawn(&store(), &week(), false);
    assert!(hidden.timed[2].is_empty());
    let declined = &drawn(&store(), &week(), true).timed[2][0];
    assert!(is_event(declined, true));
    assert!(!is_event(declined, false));
}

#[test]
fn an_invitation_not_declined_is_an_event_either_way() {
    let mut store = store();
    let lunch = invited(meeting(OWN, "Lunch", "2026-12-10T12:00:00Z", "2026-12-10T13:00:00Z"), Response::NeedsAction);
    store.apply_events(ore_calendar::store::EventPage {
        calendar: OWN,
        events: vec![lunch],
        removed: Vec::new(),
        listing: None,
    });
    let drawn = drawn(&store, &week(), false);
    assert_eq!(titles(&drawn.timed[3]), ["Lunch"]);
}

#[test]
fn days_left_off_the_page_take_nothing_with_them() {
    // A week without its weekend: the late call's Saturday half has no column to sit in.
    let days: Vec<Date> = week().into_iter().take(5).collect();
    let drawn = drawn(&store(), &days, true);
    assert_eq!(drawn.timed.len(), 5);
    assert_eq!(titles(&drawn.timed[4]), ["Late call"]);
    assert_eq!(page_days(&days, (date(2026, 12, 12), date(2026, 12, 13))), 5..5);
    assert_eq!(page_days(&days, (date(2026, 12, 5), date(2026, 12, 8))), 0..2);
}

#[test]
fn a_day_lists_its_all_day_events_first_then_the_rest_by_start() {
    let mut store = store();
    let events = vec![
        meeting(TEAM, "Breakfast", "2026-12-10T07:00:00Z", "2026-12-10T08:00:00Z"),
        meeting(TEAM, "Night shift", "2026-12-09T22:00:00Z", "2026-12-11T06:00:00Z"),
    ];
    store.apply_events(ore_calendar::store::EventPage { calendar: TEAM, events, removed: Vec::new(), listing: None });
    let drawn = drawn(&store, &week(), true);
    let thursday: Vec<&str> = drawn
        .of_day(3, date(2026, 12, 10), &TimeZone::UTC)
        .iter()
        .map(|occurrence| occurrence.event.title.as_str())
        .collect();
    assert_eq!(thursday, ["Offsite", "Night shift", "Breakfast"]);
    assert!(drawn.of_day(6, date(2026, 12, 13), &TimeZone::UTC).is_empty());
}

#[test]
fn each_day_counts_the_minutes_its_events_take() {
    let drawn = drawn(&store(), &week(), true);
    assert_eq!(drawn.busy.get(&date(2026, 12, 8)), Some(&15), "the standup");
    assert_eq!(drawn.busy.get(&date(2026, 12, 10)), Some(&480), "the offsite: a working day");
    assert_eq!(drawn.busy.get(&date(2026, 12, 9)), None, "declined takes no time");
}
