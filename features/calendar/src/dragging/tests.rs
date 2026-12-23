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

fn travel(days: i32, minutes: f32) -> Event {
    Event::Travel(Travel { days, minutes, crossing: None })
}

fn id() -> EventId {
    standup(&store()).id()
}

/// Pressed, closing nothing.
fn pressed(grip: Grip) -> Dragging {
    Dragging::Pressed { grip, closed: false }
}

/// Let go after a single press.
const RELEASE: Event = Event::Release { clicks: 1 };

#[test]
fn a_press_is_a_press_until_carried_past_half_a_quarter_hour_or_onto_another_day() {
    let mut dragging = Dragging::Still;
    assert_eq!(step(&mut dragging, Event::press(Grip::Event(id()))), None);
    assert_eq!(step(&mut dragging, travel(0, 7.5)), None, "half a quarter hour is still a press");
    assert_eq!(dragging, pressed(Grip::Event(id())));
    assert_eq!(step(&mut dragging, RELEASE), None, "a press changes nothing: it picks the event");
    assert_eq!(dragging, Dragging::Still);

    step(&mut dragging, Event::press(Grip::Event(id())));
    assert_eq!(step(&mut dragging, travel(0, 8.0)), Some(Effect::Lifted));
    assert_eq!(dragging, Dragging::Moving { id: id(), copy: false, days: 0, minutes: 15, crossing: None });
    assert_eq!(step(&mut dragging, travel(0, 37.0)), None, "lifted once");
    assert_eq!(
        dragging,
        Dragging::Moving { id: id(), copy: false, days: 0, minutes: 30, crossing: None },
        "to the nearest quarter hour"
    );
    step(&mut dragging, travel(1, -50.0));
    assert_eq!(dragging, Dragging::Moving { id: id(), copy: false, days: 1, minutes: -45, crossing: None });
    let dropped = step(&mut dragging, RELEASE);
    assert_eq!(dropped, Some(Effect::Drop(Drop::Move { id: id(), days: 1, minutes: -45, crossing: None })));
    assert_eq!(dragging, Dragging::Still);
}

#[test]
fn an_event_carried_back_to_where_it_was_or_put_back_changes_nothing() {
    let mut dragging = Dragging::Still;
    step(&mut dragging, Event::press(Grip::Event(id())));
    step(&mut dragging, travel(1, 30.0));
    step(&mut dragging, travel(0, -3.0));
    assert_eq!(
        dragging,
        Dragging::Moving { id: id(), copy: false, days: 0, minutes: 0, crossing: None },
        "still lifted"
    );
    assert_eq!(step(&mut dragging, RELEASE), None);

    step(&mut dragging, Event::press(Grip::Event(id())));
    step(&mut dragging, travel(2, 0.0));
    assert_eq!(step(&mut dragging, Event::Cancel), None, "Escape puts it back");
    assert_eq!(dragging, Dragging::Still);
    assert_eq!(step(&mut dragging, travel(3, 0.0)), None, "and the pointer moves nothing after");
    assert_eq!(step(&mut dragging, RELEASE), None);
}

#[test]
fn the_pointer_is_over_the_day_whose_cell_it_is_in_or_the_nearest() {
    // December 2026 from Monday 30 November: five weeks of 100 by 80 a day, under the day names.
    let days: Vec<_> = (0..35).map(|day| add_days(date(2026, 11, 30), day)).collect();
    let month = DayCells { row: [60.0, 40.0, 700.0, 80.0], across: 7 };
    let at = |point| month.day_at(point, &days);
    assert_eq!(at([60.0, 40.0]), Some(days[0]));
    assert_eq!(at([159.0, 119.0]), Some(days[0]), "to the cell's last corner");
    assert_eq!(at([160.0, 120.0]), Some(days[8]), "a day on and a week down");
    assert_eq!(at([10.0, 200.0]), Some(days[14]), "beside the month, its nearest day");
    assert_eq!(at([900.0, 900.0]), Some(days[34]));
    // Five working days over their hours, scrolled up under their names.
    let hours = DayCells { row: [60.0, -400.0, 500.0, 1152.0], across: 5 };
    assert_eq!(hours.day_at([255.0, 300.0], &days[..5]), Some(days[1]));
    assert_eq!(hours.day_at([255.0, 300.0], &[]), None);
}

#[test]
fn an_end_and_a_new_event_follow_the_pointer_down_their_day_only() {
    let mut dragging = pressed(Grip::Edge(id(), Edge::End));
    assert_eq!(step(&mut dragging, travel(3, 0.0)), None, "across days moves no end");
    assert_eq!(step(&mut dragging, travel(3, 44.0)), Some(Effect::Lifted));
    assert_eq!(dragging, Dragging::Resizing { id: id(), edge: Edge::End, minutes: 45 });
    assert_eq!(
        step(&mut dragging, RELEASE),
        Some(Effect::Drop(Drop::Resize { id: id(), edge: Edge::End, minutes: 45 }))
    );

    let tuesday = date(2026, 12, 8);
    let mut dragging = pressed(Grip::Empty(Spot::Hour { day: tuesday, minute: 547 }));
    assert_eq!(step(&mut dragging, travel(2, 3.0)), None);
    assert_eq!(step(&mut dragging, travel(2, 80.0)), Some(Effect::Lifted));
    assert_eq!(dragging, Dragging::Drawing { day: tuesday, from: 547, to: 627 }, "the pointer itself");
    step(&mut dragging, travel(0, -100.0));
    assert_eq!(
        step(&mut dragging, RELEASE),
        Some(Effect::Drop(Drop::Draw { day: tuesday, from: 547, to: 447 })),
        "drawn upward"
    );
}

#[test]
fn a_press_on_an_empty_spot_places_a_new_event_there_unless_it_closed_what_was_open() {
    let tuesday = date(2026, 12, 8);
    let hour = Spot::Hour { day: tuesday, minute: 547 };
    let mut dragging = pressed(Grip::Empty(hour));
    assert_eq!(step(&mut dragging, RELEASE), Some(Effect::Place(hour)));
    assert_eq!(dragging, Dragging::Still);

    let closing = Event::Press { grip: Grip::Empty(Spot::Day(tuesday)), closed: true };
    step(&mut dragging, closing.clone());
    assert_eq!(step(&mut dragging, RELEASE), None, "it only closed what was open over the page");
    step(&mut dragging, closing);
    let second = step(&mut dragging, Event::Release { clicks: 2 });
    assert_eq!(second, Some(Effect::Place(Spot::Day(tuesday))), "the second click of a double click places");

    let mut dragging = pressed(Grip::Event(id()));
    assert_eq!(step(&mut dragging, Event::Release { clicks: 2 }), None, "an event's double click is its own");
}

#[test]
fn new_whole_days_follow_the_pointer_across_the_days() {
    let tuesday = date(2026, 12, 8);
    let mut dragging = pressed(Grip::Empty(Spot::Day(tuesday)));
    assert_eq!(step(&mut dragging, travel(0, 90.0)), None, "down the hours is no day");
    assert_eq!(step(&mut dragging, travel(2, 0.0)), Some(Effect::Lifted));
    assert_eq!(dragging, Dragging::DrawingDays { from: tuesday, days: 2 });
    step(&mut dragging, travel(-3, 0.0));
    let drawn = step(&mut dragging, RELEASE);
    assert_eq!(drawn, Some(Effect::Drop(Drop::DrawDays { from: tuesday, to: date(2026, 12, 5) })), "drawn back");
}

#[test]
fn an_events_start_follows_the_pointer_down_its_day_and_a_copy_moves_as_the_event_would() {
    let mut dragging = pressed(Grip::Edge(id(), Edge::Start));
    assert_eq!(step(&mut dragging, travel(2, 0.0)), None, "across days moves no start");
    assert_eq!(step(&mut dragging, travel(0, -31.0)), Some(Effect::Lifted));
    assert_eq!(dragging, Dragging::Resizing { id: id(), edge: Edge::Start, minutes: -30 });
    let dropped = step(&mut dragging, RELEASE);
    assert_eq!(dropped, Some(Effect::Drop(Drop::Resize { id: id(), edge: Edge::Start, minutes: -30 })));

    let mut dragging = pressed(Grip::Copy(id()));
    assert_eq!(step(&mut dragging, travel(1, 15.0)), Some(Effect::Lifted));
    assert_eq!(dragging, Dragging::Moving { id: id(), copy: true, days: 1, minutes: 15, crossing: None });
    assert!(!dragging.holds(&id()), "the event stays where it is");
    let dropped = step(&mut dragging, RELEASE);
    assert_eq!(dropped, Some(Effect::Drop(Drop::Copy { id: id(), days: 1, minutes: 15, crossing: None })));
}

#[test]
fn the_ghost_is_where_letting_go_would_land_the_event_and_the_original_is_held() {
    let store = store();
    let drawn = week(&store);
    let utc = TimeZone::UTC;
    let ghost_of = |dragging: &Dragging| dragging.ghost(&drawn, &store, &utc);
    let moving = Dragging::Moving { id: id(), copy: false, days: 1, minutes: 30, crossing: None };
    assert!(moving.holds(&id()));
    let moved = ghost_of(&moving).unwrap();
    assert_eq!(moved.id(), id(), "the event itself");
    assert_eq!(moved.time, EventTime::timed(at("2026-12-09T09:30:00Z"), at("2026-12-09T09:45:00Z"), Some("UTC")));

    let back = Dragging::Moving { id: id(), copy: false, days: 0, minutes: 0, crossing: None };
    assert_eq!(ghost_of(&back).map(|ghost| ghost.time), Some(standup(&store).time), "where it is");

    let longer = Dragging::Resizing { id: id(), edge: Edge::End, minutes: 45 };
    let till_ten = EventTime::timed(at("2026-12-08T09:00:00Z"), at("2026-12-08T10:00:00Z"), Some("UTC"));
    assert_eq!(ghost_of(&longer).map(|ghost| ghost.time), Some(till_ten));
    let earlier = Dragging::Resizing { id: id(), edge: Edge::Start, minutes: -30 };
    let from_half_past = EventTime::timed(at("2026-12-08T08:30:00Z"), at("2026-12-08T09:15:00Z"), Some("UTC"));
    assert_eq!(ghost_of(&earlier).map(|ghost| ghost.time), Some(from_half_past));
    let copy = Dragging::Moving { id: id(), copy: true, days: 1, minutes: 0, crossing: None };
    let copied = ghost_of(&copy).unwrap();
    assert_eq!(copied.time, EventTime::timed(at("2026-12-09T09:00:00Z"), at("2026-12-09T09:15:00Z"), Some("UTC")));

    let days = Dragging::DrawingDays { from: date(2026, 12, 9), days: -1 };
    let over = EventTime::AllDay { start: date(2026, 12, 8), end: date(2026, 12, 10) };
    assert_eq!(ghost_of(&days).map(|ghost| ghost.time), Some(over), "both days, drawn back");

    let drawing = Dragging::Drawing { day: date(2026, 12, 8), from: 547, to: 627 };
    let new = ghost_of(&drawing).unwrap();
    assert_eq!(new.time, EventTime::timed(at("2026-12-08T09:00:00Z"), at("2026-12-08T10:30:00Z"), Some("UTC")));
    assert_eq!(new.event.calendar, crate::tests::OWN, "on the calendar new events go on");
    assert_eq!(new.event.title, "", "untitled until it is named");
    assert!(!drawing.holds(&id()));

    let gone_id = EventId { calendar: crate::tests::OWN, event: "gone".to_owned(), instance: None };
    let gone = Dragging::Moving { id: gone_id, copy: false, days: 1, minutes: 0, crossing: None };
    assert_eq!(ghost_of(&gone), None, "an event no longer on the page");
    assert_eq!(ghost_of(&pressed(Grip::Event(id()))), None);
}

#[test]
fn the_pointer_crosses_lanes_only_from_one_into_the_other() {
    let day = date(2026, 12, 9);
    // The lane 40 high under the day names; the hours scrolled up 200 behind it, 24 × 48 tall.
    let lanes = Lanes { all_day: Some([60.0, 40.0, 700.0, 40.0]), hours: [60.0, -120.0, 700.0, 1152.0] };
    let (lane, hours, header) = ([110.0, 60.0], [110.0, 300.0], [110.0, 20.0]);
    assert_eq!(lanes.crossing(hours, [260.0, 60.0], day), Some(Crossing::Days(day)));
    let two_thirty = [460.0, -120.0 + 14.5 * 48.0];
    assert_eq!(lanes.crossing(lane, two_thirty, day), Some(Crossing::Hours { day, minute: 14 * 60 + 30 }));
    assert_eq!(lanes.crossing(hours, [110.0, 400.0], day), None, "within the hours");
    assert_eq!(lanes.crossing(lane, [300.0, 50.0], day), None, "within the lane");
    assert_eq!(lanes.crossing(lane, header, day), None, "the hours under the day names are hidden");
}

#[test]
fn a_press_carried_into_the_other_lane_alone_lifts_the_event() {
    let mut dragging = Dragging::Still;
    step(&mut dragging, Event::press(Grip::Event(id())));
    let crossing = Some(Crossing::Days(jiff::civil::date(2026, 12, 9)));
    let lifted = step(&mut dragging, Event::Travel(Travel { crossing, ..Travel::default() }));
    assert_eq!(lifted, Some(Effect::Lifted));
    let dropped = step(&mut dragging, Event::Release { clicks: 1 });
    assert_eq!(dropped, Some(Effect::Drop(Drop::Move { id: id(), days: 0, minutes: 0, crossing })));
}
