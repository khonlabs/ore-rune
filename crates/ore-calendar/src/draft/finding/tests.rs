use std::sync::Arc;

use jiff::civil::date;

use super::*;
use crate::calendar::Settings;
use crate::draft::tests::{
    OFFICE, PLOY, TEAM, at, bangkok, occurrence, random, review, store, store_with, tuesday_ten,
};
use crate::event::{Availability, Event};
use crate::store::CalendarStore;
use crate::time::EventTime;

/// Tuesday 8 December 2026 in Bangkok, from `from` to `to` (hours and minutes).
fn tuesday(from: (i8, i8), to: (i8, i8)) -> Window {
    let at = |(hour, minute): (i8, i8)| crate::time::instant(date(2026, 12, 8).at(hour, minute, 0, 0), &bangkok());
    Window::new(at(from), at(to))
}

fn timed(window: Window) -> EventTime {
    EventTime::timed(window.start, window.end, Some("Asia/Bangkok"))
}

fn event(calendar: crate::calendar::CalendarId, remote: &str, window: Window) -> Event {
    Event { title: remote.to_owned(), ..Event::new(calendar, remote, timed(window)) }
}

fn new_draft(store: &CalendarStore, time: EventTime) -> Draft {
    Draft::new_at(store, time, &mut random()).unwrap()
}

#[test]
fn the_guests_asked_about_are_everyone_but_the_person_and_rooms_over_the_day_shown() {
    let mut event = review();
    event.attendees.push(Attendee { resource: true, ..Attendee::new("room-4@resource.example") });
    let draft = Draft::of(&occurrence(&event));
    let asked: Vec<&str> = draft.guests_to_ask().map(|guest| &*guest.email).collect();
    assert_eq!(asked, ["nok@ore.example"]);
    assert_eq!(
        draft.busy_query(date(2026, 12, 8), &bangkok()),
        BusyQuery {
            people: vec!["nok@ore.example".to_owned()],
            window: Window::new(at("2026-12-07T17:00:00Z"), at("2026-12-08T17:00:00Z")),
        },
        "the day from midnight to midnight on the person's clock"
    );
}

#[test]
fn the_persons_own_time_comes_from_each_accounts_primary_calendar_but_the_event_edited() {
    let uid = Some(Arc::from("review@ore.example"));
    let edited = Event { uid: uid.clone(), ..review() };
    let copy = Event { uid, ..event(OFFICE, "review-copy", tuesday((10, 0), (11, 0))) };
    let standup = event(PLOY, "standup", tuesday((9, 0), (9, 30)));
    let lunch = event(OFFICE, "lunch", tuesday((12, 0), (13, 0)));
    let team = event(TEAM, "team", tuesday((14, 0), (15, 0)));
    let free = Event { availability: Availability::Free, ..event(PLOY, "gym", tuesday((16, 0), (17, 0))) };
    let store = store_with(Settings::default(), &[], vec![edited.clone(), copy, standup, lunch, team, free]);
    let day = tuesday((0, 0), (23, 59));

    let draft = Draft::of(&occurrence(&edited));
    assert_eq!(
        draft.my_busy(&store, day, &bangkok()),
        FreeBusy::Busy(vec![tuesday((9, 0), (9, 30)), tuesday((12, 0), (13, 0))]),
        "the event edited and its copy hold up nothing, nor a calendar not the person's own, nor time marked free"
    );
    let another = new_draft(&store, timed(tuesday((15, 0), (16, 0))));
    assert_eq!(
        another.my_busy(&store, day, &bangkok()),
        FreeBusy::Busy(vec![tuesday((9, 0), (9, 30)), tuesday((10, 0), (11, 0)), tuesday((12, 0), (13, 0))]),
        "a new event clashes with the review"
    );
}

#[test]
fn the_time_it_was_saved_at_stays_its_guests_busy_time_and_a_new_event_has_none() {
    let mut draft = Draft::of(&occurrence(&review()));
    draft.move_to(tuesday((14, 0), (15, 0)), &bangkok());
    assert_eq!(draft.saved_window(&bangkok()), Some(tuesday((10, 0), (11, 0))));
    assert_eq!(new_draft(&store(), tuesday_ten()).saved_window(&bangkok()), None);
}

#[test]
fn the_length_looked_for_is_the_events_own_at_least_a_quarter_hour_and_an_all_day_ones_usual_length() {
    let store = store_with(Settings { default_event_minutes: 30, ..Settings::default() }, &[], Vec::new());
    let length = |time| new_draft(&store, time).length_to_find(&store);
    assert_eq!(length(tuesday_ten()), SignedDuration::from_hours(1));
    assert_eq!(length(timed(tuesday((10, 0), (10, 5)))), SignedDuration::from_mins(15));
    assert_eq!(length(EventTime::day(date(2026, 12, 8))), SignedDuration::from_mins(30));
}

#[test]
fn the_hours_shown_are_the_working_ones_widened_to_the_events_part_of_the_day() {
    let (store, zone, tuesday_date) = (store(), bangkok(), date(2026, 12, 8));
    let hours = |time, day| new_draft(&store, time).hours_on(day, 9..17, &zone);
    assert_eq!(hours(tuesday_ten(), tuesday_date), 9..17);
    assert_eq!(hours(timed(tuesday((7, 30), (8, 15))), tuesday_date), 7..17);
    assert_eq!(hours(timed(tuesday((16, 0), (18, 30))), tuesday_date), 9..19, "the hour it ends in, whole");
    assert_eq!(hours(timed(tuesday((16, 0), (18, 0))), tuesday_date), 9..18);
    assert_eq!(hours(EventTime::day(tuesday_date), tuesday_date), 9..17, "an all-day event takes no hours");
    assert_eq!(hours(tuesday_ten(), date(2026, 12, 9)), 9..17, "nor one on another day");

    let late = EventTime::timed(at("2026-12-07T15:00:00Z"), at("2026-12-07T18:00:00Z"), Some("Asia/Bangkok"));
    assert_eq!(hours(late.clone(), date(2026, 12, 7)), 9..24, "into the next day: to midnight");
    assert_eq!(hours(late, tuesday_date), 0..17, "from the day before: from midnight");
    let to_midnight = EventTime::timed(at("2026-12-07T16:00:00Z"), at("2026-12-07T17:00:00Z"), Some("Asia/Bangkok"));
    assert_eq!(hours(to_midnight, tuesday_date), 9..17, "one ending as the day starts takes none of it");
}

#[test]
fn a_time_found_moves_the_event_on_its_own_clocks_and_gives_an_all_day_one_a_time() {
    let slot = tuesday((14, 0), (15, 0));
    let mut draft = new_draft(&store(), tuesday_ten());
    assert!(!draft.is_at(slot));
    draft.move_to(slot, &TimeZone::get("Europe/Paris").unwrap());
    assert_eq!(draft.event().time, timed(slot), "written in the zone it was");
    assert!(draft.is_at(slot));

    let mut all_day = new_draft(&store(), EventTime::day(date(2026, 12, 8)));
    assert!(!all_day.is_at(tuesday((0, 0), (23, 59))), "an all-day event is at no time found");
    all_day.move_to(slot, &TimeZone::get("Europe/Paris").unwrap());
    assert_eq!(all_day.event().time, EventTime::timed(slot.start, slot.end, Some("Europe/Paris")));
}
