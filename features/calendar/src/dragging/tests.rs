use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_calendar::occurrence::Occurrence;
use ore_calendar::store::CalendarStore;
use ore_calendar::time::{EventTime, Window};

use super::*;
use crate::tests::{at, store};

fn standup(store: &CalendarStore) -> Occurrence {
    let window = Window::days(date(2026, 12, 8), date(2026, 12, 8), &TimeZone::UTC);
    store
        .occurrences(window, &TimeZone::UTC)
        .into_iter()
        .find(|occurrence| occurrence.event.title == "Standup")
        .unwrap()
}

/// Monday 7 to Sunday 13 December 2026, in UTC.
fn week(store: &CalendarStore) -> Drawn {
    let days: Vec<Date> = (7..=13).map(|day| date(2026, 12, day)).collect();
    let window = Window::days(days[0], days[6], &TimeZone::UTC);
    Drawn::new(&store.occurrences(window, &TimeZone::UTC), &days, &TimeZone::UTC, true)
}

fn travel(days: f32, weeks: f32, minutes: f32) -> Event {
    Event::Travel(Travel { days, weeks, minutes })
}

fn id() -> EventId {
    standup(&store()).id()
}

/// Let go after a single press.
const RELEASE: Event = Event::Release { clicks: 1 };

#[test]
fn a_press_is_a_press_until_carried_past_half_a_quarter_hour_or_half_a_day() {
    let mut dragging = Dragging::Still;
    assert_eq!(step(&mut dragging, Event::Press(Grip::Event(id()))), None);
    assert_eq!(step(&mut dragging, travel(0.5, 0.0, 7.5)), None, "half of each is still a press");
    assert_eq!(dragging, Dragging::Pressed(Grip::Event(id())));
    assert_eq!(step(&mut dragging, RELEASE), None, "a press changes nothing: it picks the event");
    assert_eq!(dragging, Dragging::Still);

    step(&mut dragging, Event::Press(Grip::Event(id())));
    assert_eq!(step(&mut dragging, travel(0.0, 0.0, 8.0)), Some(Effect::Lifted));
    assert_eq!(dragging, Dragging::Moving { id: id(), days: 0, minutes: 15 });
    assert_eq!(step(&mut dragging, travel(0.0, 0.0, 37.0)), None, "lifted once");
    assert_eq!(dragging, Dragging::Moving { id: id(), days: 0, minutes: 30 }, "to the nearest quarter hour");
    step(&mut dragging, travel(1.4, 0.0, -50.0));
    assert_eq!(dragging, Dragging::Moving { id: id(), days: 1, minutes: -45 });
    let dropped = step(&mut dragging, RELEASE);
    assert_eq!(dropped, Some(Effect::Drop(Drop::Move { id: id(), days: 1, minutes: -45 })));
    assert_eq!(dragging, Dragging::Still);
}

#[test]
fn an_event_carried_back_to_where_it_was_or_put_back_changes_nothing() {
    let mut dragging = Dragging::Still;
    step(&mut dragging, Event::Press(Grip::Event(id())));
    step(&mut dragging, travel(1.0, 0.0, 30.0));
    step(&mut dragging, travel(0.2, 0.0, -3.0));
    assert_eq!(dragging, Dragging::Moving { id: id(), days: 0, minutes: 0 }, "still lifted");
    assert_eq!(step(&mut dragging, RELEASE), None);

    step(&mut dragging, Event::Press(Grip::Event(id())));
    step(&mut dragging, travel(2.0, 0.0, 0.0));
    assert_eq!(step(&mut dragging, Event::Cancel), None, "Escape puts it back");
    assert_eq!(dragging, Dragging::Still);
    assert_eq!(step(&mut dragging, travel(3.0, 0.0, 0.0)), None, "and the pointer moves nothing after");
    assert_eq!(step(&mut dragging, RELEASE), None);
}

#[test]
fn down_a_month_a_row_is_a_week() {
    let mut dragging = Dragging::Pressed(Grip::Event(id()));
    step(&mut dragging, travel(-1.6, 1.2, 0.0));
    assert_eq!(dragging, Dragging::Moving { id: id(), days: 5, minutes: 0 });
}

#[test]
fn an_end_and_a_new_event_follow_the_pointer_down_their_day_only() {
    let mut dragging = Dragging::Pressed(Grip::End(id()));
    assert_eq!(step(&mut dragging, travel(3.0, 0.0, 0.0)), None, "across days moves no end");
    assert_eq!(step(&mut dragging, travel(3.0, 0.0, 44.0)), Some(Effect::Lifted));
    assert_eq!(dragging, Dragging::Lengthening { id: id(), minutes: 45 });
    assert_eq!(step(&mut dragging, RELEASE), Some(Effect::Drop(Drop::Lengthen { id: id(), minutes: 45 })));

    let tuesday = date(2026, 12, 8);
    let mut dragging = Dragging::Pressed(Grip::Hours { day: tuesday, minute: 547 });
    assert_eq!(step(&mut dragging, travel(2.0, 0.0, 3.0)), None);
    assert_eq!(step(&mut dragging, travel(2.0, 0.0, 80.0)), Some(Effect::Lifted));
    assert_eq!(dragging, Dragging::Drawing { day: tuesday, from: 547, to: 627 }, "the pointer itself");
    step(&mut dragging, travel(0.0, 0.0, -100.0));
    assert_eq!(
        step(&mut dragging, RELEASE),
        Some(Effect::Drop(Drop::Draw { day: tuesday, from: 547, to: 447 })),
        "drawn upward"
    );
}

#[test]
fn a_double_click_on_empty_hours_places_a_new_event_there() {
    let tuesday = date(2026, 12, 8);
    let mut dragging = Dragging::Pressed(Grip::Hours { day: tuesday, minute: 547 });
    let placed = step(&mut dragging, Event::Release { clicks: 2 });
    assert_eq!(placed, Some(Effect::Place { day: tuesday, minute: 547 }));
    assert_eq!(dragging, Dragging::Still);

    let mut dragging = Dragging::Pressed(Grip::Event(id()));
    assert_eq!(step(&mut dragging, Event::Release { clicks: 2 }), None, "an event's double click is its own");
    let mut dragging = Dragging::Pressed(Grip::Hours { day: tuesday, minute: 547 });
    assert_eq!(step(&mut dragging, Event::Release { clicks: 3 }), None, "a third click places nothing more");
}

#[test]
fn the_ghost_is_where_letting_go_would_land_the_event_and_the_original_is_held() {
    let store = store();
    let drawn = week(&store);
    let utc = TimeZone::UTC;
    let ghost_of = |dragging: &Dragging| dragging.ghost(&drawn, &store, &utc);
    let moving = Dragging::Moving { id: id(), days: 1, minutes: 30 };
    assert!(moving.holds(&id()));
    let moved = ghost_of(&moving).unwrap();
    assert_eq!(moved.id(), id(), "the event itself");
    assert_eq!(moved.time, EventTime::timed(at("2026-12-09T09:30:00Z"), at("2026-12-09T09:45:00Z"), Some("UTC")));

    let back = Dragging::Moving { id: id(), days: 0, minutes: 0 };
    assert_eq!(ghost_of(&back).map(|ghost| ghost.time), Some(standup(&store).time), "where it is");

    let longer = Dragging::Lengthening { id: id(), minutes: 45 };
    let till_ten = EventTime::timed(at("2026-12-08T09:00:00Z"), at("2026-12-08T10:00:00Z"), Some("UTC"));
    assert_eq!(ghost_of(&longer).map(|ghost| ghost.time), Some(till_ten));

    let drawing = Dragging::Drawing { day: date(2026, 12, 8), from: 547, to: 627 };
    let new = ghost_of(&drawing).unwrap();
    assert_eq!(new.time, EventTime::timed(at("2026-12-08T09:00:00Z"), at("2026-12-08T10:30:00Z"), Some("UTC")));
    assert_eq!(new.event.calendar, crate::tests::OWN, "on the calendar new events go on");
    assert_eq!(new.event.title, "", "untitled until it is named");
    assert!(!drawing.holds(&id()));

    let gone_id = EventId { calendar: crate::tests::OWN, event: "gone".to_owned(), instance: None };
    let gone = Dragging::Moving { id: gone_id, days: 1, minutes: 0 };
    assert_eq!(ghost_of(&gone), None, "an event no longer on the page");
    assert_eq!(ghost_of(&Dragging::Pressed(Grip::Event(id()))), None);
}
