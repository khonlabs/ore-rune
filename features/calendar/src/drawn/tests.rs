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

/// The id of the event the page draws titled `title`.
fn id_of(drawn: &Drawn, title: &str) -> EventId {
    let mut occurrences = drawn.spanning.iter().chain(drawn.timed.iter().flatten());
    occurrences.find(|occurrence| occurrence.event.title == title).map(Occurrence::id).expect(title)
}

/// Where stepping `steps` from the event titled `from` (none, when None) lands, among the events
/// the page drew but `folded`: its title.
fn step(drawn: &Drawn, from: Option<&str>, steps: isize, folded: &[&str]) -> Option<String> {
    let picked = from.map(|title| id_of(drawn, title));
    let folded: Vec<EventId> = folded.iter().map(|title| id_of(drawn, title)).collect();
    let shown = |id: &EventId| !folded.contains(id);
    let id = drawn.step_from(picked.as_ref(), steps, &week(), &TimeZone::UTC, shown)?;
    Some(drawn.find(&id)?.event.title.clone())
}

#[test]
fn the_keyboard_goes_through_the_page_day_by_day_each_event_once_on_its_first_day() {
    let drawn = drawn(&store(), &week(), true);
    let order = ["Standup", "Design review", "Offsite", "Late call"];
    for pair in order.windows(2) {
        assert_eq!(step(&drawn, Some(pair[0]), 1, &[]).as_deref(), Some(pair[1]));
        assert_eq!(step(&drawn, Some(pair[1]), -1, &[]).as_deref(), Some(pair[0]));
    }
    assert_eq!(step(&drawn, Some("Late call"), 1, &[]), None, "past the end");
    assert_eq!(step(&drawn, Some("Standup"), -1, &[]), None, "before the start");
    assert_eq!(step(&drawn, Some("Standup"), 2, &[]).as_deref(), Some("Offsite"));
}

#[test]
fn with_none_of_the_page_picked_the_keyboard_starts_at_the_first_or_going_back_the_last() {
    let drawn = drawn(&store(), &week(), true);
    assert_eq!(step(&drawn, None, 1, &[]).as_deref(), Some("Standup"));
    assert_eq!(step(&drawn, None, -1, &[]).as_deref(), Some("Late call"));
    let elsewhere = EventId { calendar: TEAM, event: "on-another-page".to_owned(), instance: None };
    let first = drawn.step_from(Some(&elsewhere), 1, &week(), &TimeZone::UTC, |_| true);
    assert_eq!(first, Some(id_of(&drawn, "Standup")), "picked off the page");
    let empty = Drawn::new(&[], &week(), &TimeZone::UTC, true);
    assert_eq!(empty.step_from(None, 1, &week(), &TimeZone::UTC, |_| true), None);
    assert_eq!(empty.step_from(None, -1, &week(), &TimeZone::UTC, |_| true), None);
}

#[test]
fn the_keyboard_passes_over_what_the_page_did_not_draw() {
    let drawn = drawn(&store(), &week(), false);
    assert_eq!(step(&drawn, Some("Standup"), 1, &[]).as_deref(), Some("Offsite"), "declined, hidden");
    assert_eq!(step(&drawn, Some("Standup"), 1, &["Offsite"]).as_deref(), Some("Late call"), "folded away");
    assert_eq!(step(&drawn, None, -1, &["Late call"]).as_deref(), Some("Offsite"));
}
