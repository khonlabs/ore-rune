use jiff::civil::date;
use ore_calendar::event::Event;
use ore_calendar::store::EventPage;
use rune::Runtime;

use super::*;
use crate::tests::{Host, OWN, TEAM, all_day, host, meeting, settle, shown, today, window};
use crate::when::event_key;

/// The calendar's page with more on today than a month's day has room for, and a trip into the week
/// after.
fn crowded(kind: Kind) -> Runtime<Host> {
    let mut host = host(kind);
    let calls = (11..21).map(|hour| {
        let [start, end] = [0, 30].map(|minute| format!("2026-12-09T{hour}:{minute:02}:00Z"));
        meeting(OWN, &format!("Call at {hour}"), &start, &end)
    });
    let events: Vec<Event> = calls.chain([all_day(OWN, "Trip", date(2026, 12, 12), date(2026, 12, 15))]).collect();
    host.store.apply_events(EventPage { calendar: OWN, events, removed: Vec::new(), listing: None });
    window(host)
}

/// Checks that each event of the page is where its place says, and that one without a place is
/// nowhere on it. How many have a place.
fn check_places(rt: &Runtime<Host>) -> usize {
    let (half, kind) = (&rt.state.half, rt.state.half.browsing().kind());
    let drawn = half.drawn(&rt.state.store, true);
    let is_anywhere = |id: &EventId| {
        let key = event_key(id);
        rt.elements().iter().any(|element| element.key.as_ref().is_some_and(|drawn| drawn.starts_with(&key)))
    };
    let placed = drawn.events().iter().filter(|event| match half.place(&drawn, &event.id()) {
        Some(place) => {
            assert!(shown(rt, &place.key), "{kind:?} draws {:?} at {place:?}", event.event.title);
            true
        }
        None => {
            assert!(!is_anywhere(&event.id()), "{kind:?} draws {:?} though it has no place", event.event.title);
            false
        }
    });
    placed.count()
}

#[test]
fn an_event_has_a_place_wherever_the_page_draws_it_and_nowhere_else() {
    for kind in [Kind::Day, Kind::Week, Kind::Month] {
        let rt = crowded(kind);
        let on_page = rt.state.half.drawn(&rt.state.store, true).events().len();
        let placed = check_places(&rt);
        match kind {
            Kind::Month => assert!(0 < placed && placed < on_page, "today folds some away"),
            _ => assert_eq!(placed, on_page, "{kind:?} draws all of its events"),
        }
    }
}

#[test]
fn what_a_month_folds_away_has_a_place_once_its_day_is_listed_beside_it() {
    let mut rt = crowded(Kind::Month);
    let folded = check_places(&rt);
    rt.update(|host, _| host.half.browsing_mut().list_day(today()));
    settle(&mut rt);
    assert!(check_places(&rt) > folded);
}

#[test]
fn an_event_has_no_place_while_a_search_shows_over_the_page() {
    let mut rt = crowded(Kind::Week);
    let standup = EventId { calendar: OWN, event: "Standup".into(), instance: None };
    let drawn = rt.state.half.drawn(&rt.state.store, true);
    assert!(rt.state.half.place(&drawn, &standup).is_some());
    rt.update(|host, _| host.half.search_for("standup"));
    assert_eq!(rt.state.half.place(&drawn, &standup), None);
}

#[test]
fn an_event_of_another_page_has_no_place() {
    let rt = crowded(Kind::Day);
    let offsite = EventId { calendar: TEAM, event: "Offsite".into(), instance: None };
    assert_eq!(rt.state.half.place(&rt.state.half.drawn(&rt.state.store, true), &offsite), None);
}
