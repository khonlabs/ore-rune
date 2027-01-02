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
    Drawn::new(store.occurrences(window, &TimeZone::UTC), &days, &TimeZone::UTC, true)
}

fn by(days: i32, minutes: f32) -> Travel {
    Travel { days, minutes, crossing: None }
}

fn travel(days: i32, minutes: f32) -> Event {
    Event::Travel(by(days, minutes))
}

fn carrying(grip: Grip, days: i32, minutes: f32) -> Dragging {
    Dragging::Carrying { grip, day: None, travel: by(days, minutes) }
}

/// Let go `days` days and `minutes` minutes from where it was pressed.
fn dropped(grip: Grip, days: i32, minutes: f32) -> Option<Effect> {
    Some(Effect::Drop { grip, travel: by(days, minutes) })
}

/// Where what is dragged would land let go now, in UTC.
fn lands(dragging: &Dragging) -> Option<EventTime> {
    let store = store();
    dragging.ghost(&week(&store), &store, &TimeZone::UTC).map(|ghost| ghost.time)
}

/// From `start` to `end`, written in UTC.
fn timed(start: &str, end: &str) -> Option<EventTime> {
    Some(EventTime::timed(at(start), at(end), Some("UTC")))
}

fn id() -> EventId {
    standup(&store()).id()
}

/// Pressed, closing nothing.
fn pressed(grip: Grip) -> Dragging {
    Dragging::Pressed { grip, day: None, closed: false }
}

/// Let go after a single press.
const RELEASE: Event = Event::Release { clicks: 1 };

#[test]
fn a_press_is_a_press_until_carried_past_half_a_quarter_hour_or_onto_another_day() {
    let mut dragging = Dragging::Still;
    assert_eq!(step(&mut dragging, Event::press(Grip::Event(id()), None)), None);
    assert_eq!(step(&mut dragging, travel(0, 7.5)), None, "half a quarter hour is still a press");
    assert_eq!(dragging, pressed(Grip::Event(id())));
    assert_eq!(step(&mut dragging, RELEASE), None, "a press changes nothing: it picks the event");
    assert_eq!(dragging, Dragging::Still);

    step(&mut dragging, Event::press(Grip::Event(id()), None));
    assert_eq!(step(&mut dragging, travel(0, 8.0)), Some(Effect::Lifted));
    assert_eq!(lands(&dragging), timed("2026-12-08T09:15:00Z", "2026-12-08T09:30:00Z"));
    assert_eq!(step(&mut dragging, travel(0, 37.0)), None, "lifted once");
    let to_the_quarter = timed("2026-12-08T09:30:00Z", "2026-12-08T09:45:00Z");
    assert_eq!(lands(&dragging), to_the_quarter, "to the nearest quarter hour");
    step(&mut dragging, travel(1, -50.0));
    assert_eq!(lands(&dragging), timed("2026-12-09T08:15:00Z", "2026-12-09T08:30:00Z"));
    assert_eq!(step(&mut dragging, RELEASE), dropped(Grip::Event(id()), 1, -50.0));
    assert_eq!(dragging, Dragging::Still);
}

#[test]
fn an_event_carried_back_to_where_it_was_or_put_back_changes_nothing() {
    let mut dragging = Dragging::Still;
    step(&mut dragging, Event::press(Grip::Event(id()), None));
    step(&mut dragging, travel(1, 30.0));
    step(&mut dragging, travel(0, -3.0));
    assert!(dragging.is_carrying(), "still lifted");
    assert_eq!(step(&mut dragging, RELEASE), None);

    step(&mut dragging, Event::press(Grip::Event(id()), None));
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
    assert_eq!(lands(&dragging), timed("2026-12-08T09:00:00Z", "2026-12-08T10:00:00Z"));
    assert_eq!(step(&mut dragging, RELEASE), dropped(Grip::Edge(id(), Edge::End), 3, 44.0));

    let tuesday = date(2026, 12, 8);
    let nine_seven = Grip::Empty(Spot::Hour { day: tuesday, minute: 547 });
    let mut dragging = pressed(nine_seven.clone());
    assert_eq!(step(&mut dragging, travel(2, 3.0)), None);
    assert_eq!(step(&mut dragging, travel(2, 80.0)), Some(Effect::Lifted));
    let every_quarter = timed("2026-12-08T09:00:00Z", "2026-12-08T10:30:00Z");
    assert_eq!(lands(&dragging), every_quarter, "every quarter hour the pointer itself touches");
    step(&mut dragging, travel(0, -100.0));
    assert_eq!(lands(&dragging), timed("2026-12-08T07:15:00Z", "2026-12-08T09:15:00Z"), "drawn upward");
    step(&mut dragging, travel(0, 0.0));
    assert_eq!(step(&mut dragging, RELEASE), dropped(nine_seven, 0, 0.0), "a new event is there once drawn");
}

#[test]
fn a_press_on_an_empty_spot_places_a_new_event_there_unless_it_closed_what_was_open() {
    let tuesday = date(2026, 12, 8);
    let hour = Spot::Hour { day: tuesday, minute: 547 };
    let mut dragging = pressed(Grip::Empty(hour));
    assert_eq!(step(&mut dragging, RELEASE), Some(Effect::Place(hour)));
    assert_eq!(dragging, Dragging::Still);

    let closing = Event::Press { grip: Grip::Empty(Spot::Day(tuesday)), day: None, closed: true };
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
    let till_thursday = EventTime::AllDay { start: tuesday, end: date(2026, 12, 11) };
    assert_eq!(lands(&dragging), Some(till_thursday));
    step(&mut dragging, travel(-3, 0.0));
    let from_saturday = EventTime::AllDay { start: date(2026, 12, 5), end: date(2026, 12, 9) };
    assert_eq!(lands(&dragging), Some(from_saturday), "drawn back");
    assert_eq!(step(&mut dragging, RELEASE), dropped(Grip::Empty(Spot::Day(tuesday)), -3, 0.0));
}

#[test]
fn an_events_start_follows_the_pointer_down_its_day_and_a_copy_moves_as_the_event_would() {
    let mut dragging = pressed(Grip::Edge(id(), Edge::Start));
    assert_eq!(step(&mut dragging, travel(2, 0.0)), None, "across days moves no start");
    assert_eq!(step(&mut dragging, travel(0, -31.0)), Some(Effect::Lifted));
    assert_eq!(lands(&dragging), timed("2026-12-08T08:30:00Z", "2026-12-08T09:15:00Z"));
    assert_eq!(step(&mut dragging, RELEASE), dropped(Grip::Edge(id(), Edge::Start), 0, -31.0));

    let mut dragging = pressed(Grip::Copy(id()));
    assert_eq!(step(&mut dragging, travel(1, 15.0)), Some(Effect::Lifted));
    assert_eq!(lands(&dragging), timed("2026-12-09T09:15:00Z", "2026-12-09T09:30:00Z"));
    assert!(dragging.held().is_none(), "the event stays where it is");
    assert_eq!(step(&mut dragging, RELEASE), dropped(Grip::Copy(id()), 1, 15.0));
}

#[test]
fn the_ghost_is_where_letting_go_would_land_the_event_and_the_original_is_held() {
    let store = store();
    let drawn = week(&store);
    let ghost_of = |dragging: &Dragging| dragging.ghost(&drawn, &store, &TimeZone::UTC);
    let moving = carrying(Grip::Event(id()), 1, 30.0);
    assert!(moving.held() == Some(&id()));
    assert_eq!(ghost_of(&moving).unwrap().id(), id(), "the event itself");
    assert_eq!(lands(&moving), timed("2026-12-09T09:30:00Z", "2026-12-09T09:45:00Z"));
    assert_eq!(lands(&carrying(Grip::Event(id()), 0, 0.0)), Some(standup(&store).time), "where it is");

    let longer = carrying(Grip::Edge(id(), Edge::End), 0, 45.0);
    assert!(longer.held() == Some(&id()));
    assert_eq!(lands(&longer), timed("2026-12-08T09:00:00Z", "2026-12-08T10:00:00Z"));
    let earlier = carrying(Grip::Edge(id(), Edge::Start), 0, -30.0);
    assert_eq!(lands(&earlier), timed("2026-12-08T08:30:00Z", "2026-12-08T09:15:00Z"));
    let copy = carrying(Grip::Copy(id()), 1, 0.0);
    assert_eq!(lands(&copy), timed("2026-12-09T09:00:00Z", "2026-12-09T09:15:00Z"));

    let days = carrying(Grip::Empty(Spot::Day(date(2026, 12, 9))), -1, 0.0);
    let over = EventTime::AllDay { start: date(2026, 12, 8), end: date(2026, 12, 10) };
    assert_eq!(lands(&days), Some(over), "both days, drawn back");

    let drawing = carrying(Grip::Empty(Spot::Hour { day: date(2026, 12, 8), minute: 547 }), 0, 80.0);
    let new = ghost_of(&drawing).unwrap();
    assert_eq!(Some(new.time), timed("2026-12-08T09:00:00Z", "2026-12-08T10:30:00Z"));
    assert_eq!(new.event.calendar, crate::tests::OWN, "on the calendar new events go on");
    assert_eq!(new.event.title, "", "untitled until it is named");
    assert!(drawing.held().is_none());

    let gone = EventId { calendar: crate::tests::OWN, event: "gone".into(), instance: None };
    assert_eq!(ghost_of(&carrying(Grip::Event(gone), 1, 0.0)), None, "an event no longer on the page");
    assert_eq!(ghost_of(&pressed(Grip::Event(id()))), None);
}

/// A short event's edge let go where it was leaves the event as short as it is.
#[test]
fn an_edge_carried_back_to_where_it_was_changes_nothing() {
    let short = EventTime::timed(at("2026-12-08T09:00:00Z"), at("2026-12-08T09:05:00Z"), Some("UTC"));
    for edge in [Edge::Start, Edge::End] {
        let time = Grip::Edge(id(), edge).time(by(0, 0.0), |_| Some(short.clone()), &TimeZone::UTC);
        assert_eq!(time.as_ref(), Some(&short), "{edge:?}");
    }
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
    step(&mut dragging, Event::press(Grip::Event(id()), None));
    let crossing = Some(Crossing::Days(jiff::civil::date(2026, 12, 9)));
    let travel = Travel { crossing, ..Travel::default() };
    assert_eq!(step(&mut dragging, Event::Travel(travel)), Some(Effect::Lifted));
    assert_eq!(lands(&dragging), Some(EventTime::day(date(2026, 12, 9))));
    assert_eq!(step(&mut dragging, RELEASE), Some(Effect::Drop { grip: Grip::Event(id()), travel }));
}
