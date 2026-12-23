use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_core::AccountId;

use super::{copy_of, following_series, new_event, series_changes};
use crate::calendar::{AccessRole, Calendar, CalendarId};
use crate::change::{EventChanges, RecurrenceChange};
use crate::event::{
    Attachment, Attendee, Conference, Event, Kind, KindDetails, Person, Reminders, Response, Series, Status,
};
use crate::recurrence::Recurrence;
use crate::rule::Rule;
use crate::time::{EventTime, InstanceStart};

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn calendar(meet: bool) -> Calendar {
    let conference_types = if meet { vec![Conference::GOOGLE_MEET.to_owned()] } else { Vec::new() };
    Calendar {
        access: AccessRole::Owner,
        conference_types,
        ..Calendar::new(CalendarId(1), AccountId(1), "me@example.com", "Me")
    }
}

/// Mondays 09:00–10:00 in Bangkok from 7 December 2026.
fn mondays(rule: &str) -> Event {
    let rule: Rule = rule.parse().unwrap();
    let time = EventTime::timed(at("2026-12-07T02:00:00Z"), at("2026-12-07T03:00:00Z"), Some("Asia/Bangkok"));
    Event {
        title: "Planning".to_owned(),
        series: Series::Recurring(Recurrence::of(&rule)),
        ..Event::new(CalendarId(1), "planning", time)
    }
}

fn bangkok() -> TimeZone {
    TimeZone::get("Asia/Bangkok").unwrap()
}

fn counter() -> impl FnMut() -> u128 {
    let mut next = 0;
    move || {
        next += 1;
        next
    }
}

#[test]
fn a_copy_invites_the_guests_anew_with_a_call_of_its_own_where_its_calendar_makes_one() {
    let me = Attendee { is_self: true, response: Response::Accepted, ..Attendee::new("me@example.com") };
    let guest = Attendee {
        response: Response::Declined,
        comment: Some("Away".to_owned()),
        ..Attendee::new("ploy@example.com")
    };
    let link = "https://example.com/plan".to_owned();
    let plan = Attachment { title: "Plan".to_owned(), link, mime_type: None, icon: None };
    let event = Event {
        title: "Review".to_owned(),
        location: "Room 4".to_owned(),
        uid: Some("u-1".to_owned()),
        etag: Some("7".to_owned()),
        organizer: Some(Person { is_self: true, ..Person::default() }),
        attendees: vec![me.clone(), guest],
        conference: Some(Conference::new_google_meet("old")),
        attachments: vec![plan],
        ..mondays("FREQ=WEEKLY")
    };
    let time = EventTime::day(date(2026, 12, 9));
    let copy = copy_of(&event, &calendar(true), time.clone(), &mut counter());
    assert_eq!((copy.title.as_str(), copy.location.as_str(), &copy.time), ("Review", "Room 4", &time));
    assert_eq!((copy.uid.clone(), copy.etag.clone(), copy.series.clone()), (None, None, Series::Single));
    assert_eq!(copy.attachments, event.attachments, "its files with it");
    assert_ne!(copy.remote, event.remote);
    assert_eq!(copy.attendees[0], me, "the calendar's own answer stands");
    assert_eq!((copy.attendees[1].response, copy.attendees[1].comment.clone()), (Response::NeedsAction, None));
    let call = copy.conference.as_ref().and_then(|conference| conference.request_id.clone());
    assert!(call.is_some_and(|request| request != "old"), "a call of its own");
    let without_meet = copy_of(&event, &calendar(false), time, &mut counter());
    assert_eq!(without_meet.conference, None);
}

#[test]
fn a_series_moves_as_its_occurrence_did_and_a_weekly_one_follows_it_to_its_new_weekday() {
    let series = mondays("FREQ=WEEKLY;BYDAY=MO");
    // The third Monday, moved to the Tuesday after at 10:00.
    let occurrence = series.time.moved_to(InstanceStart::At(at("2026-12-21T02:00:00Z")), &bangkok());
    let moved = EventTime::timed(at("2026-12-22T03:00:00Z"), at("2026-12-22T04:00:00Z"), Some("Asia/Bangkok"));
    let changes = EventChanges { time: Some(moved.clone()), ..EventChanges::default() };
    let changed = series_changes(&series, &occurrence, changes, &bangkok());
    let first = EventTime::timed(at("2026-12-08T03:00:00Z"), at("2026-12-08T04:00:00Z"), Some("Asia/Bangkok"));
    assert_eq!(changed.time, Some(first));
    let tuesdays: Rule = "FREQ=WEEKLY;BYDAY=TU".parse().unwrap();
    assert_eq!(changed.recurrence, Some(RecurrenceChange::Repeats(Recurrence::of(&tuesdays))));

    let chosen = RecurrenceChange::Repeats(Recurrence::of(&"FREQ=DAILY".parse().unwrap()));
    let changes =
        EventChanges { time: Some(moved.clone()), recurrence: Some(chosen.clone()), ..EventChanges::default() };
    assert_eq!(series_changes(&series, &occurrence, changes, &bangkok()).recurrence, Some(chosen), "said itself");
    let daily = mondays("FREQ=DAILY");
    let changes = EventChanges { time: Some(moved), ..EventChanges::default() };
    assert_eq!(series_changes(&daily, &occurrence, changes, &bangkok()).recurrence, None);
    let retitled = EventChanges { title: Some("Plan".to_owned()), ..EventChanges::default() };
    assert_eq!(series_changes(&series, &occurrence, retitled.clone(), &bangkok()), retitled);
}

#[test]
fn a_series_whose_days_stay_moves_on_the_clock_alone() {
    let weekdays = mondays("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR");
    // Tuesday's, dropped on Wednesday at 10:00, then on Wednesday at the time it has.
    let occurrence = weekdays.time.moved_to(InstanceStart::At(at("2026-12-15T02:00:00Z")), &bangkok());
    let dropped = |start: &str| {
        let moved = weekdays.time.moved_to(InstanceStart::At(at(start)), &bangkok());
        let changes = EventChanges { time: Some(moved), ..EventChanges::default() };
        series_changes(&weekdays, &occurrence, changes, &bangkok())
    };
    let later = EventTime::timed(at("2026-12-07T03:00:00Z"), at("2026-12-07T04:00:00Z"), Some("Asia/Bangkok"));
    let changed = EventChanges { time: Some(later), ..EventChanges::default() };
    assert_eq!(dropped("2026-12-16T03:00:00Z"), changed, "from the first Monday on, still every weekday");
    assert!(dropped("2026-12-16T02:00:00Z").is_empty(), "and there is nothing to change");
}

/// The changes to all of `series`' events that `changes`, made to its occurrence at `from`, make.
fn changed(series: &Event, from: &str, changes: EventChanges) -> EventChanges {
    let occurrence = series.time.moved_to(InstanceStart::At(at(from)), &bangkok());
    series_changes(series, &occurrence, changes, &bangkok())
}

fn repeating(rule: &str) -> RecurrenceChange {
    RecurrenceChange::Repeats(Recurrence::of(&rule.parse().unwrap()))
}

fn an_hour_from(start: &str) -> EventTime {
    let start = at(start);
    EventTime::timed(start, start + jiff::SignedDuration::from_hours(1), Some("Asia/Bangkok"))
}

#[test]
fn a_series_made_to_happen_once_happens_when_the_occurrence_it_was_said_of_does() {
    let series = mondays("FREQ=WEEKLY;BYDAY=MO");
    let once = EventChanges { recurrence: Some(RecurrenceChange::Once), ..EventChanges::default() };
    let made = changed(&series, "2026-12-21T02:00:00Z", once.clone());
    assert_eq!(made.time, Some(an_hour_from("2026-12-21T02:00:00Z")));
    let later = EventChanges { time: Some(an_hour_from("2026-12-21T05:00:00Z")), ..once };
    assert_eq!(changed(&series, "2026-12-21T02:00:00Z", later).time, Some(an_hour_from("2026-12-21T05:00:00Z")));
}

#[test]
fn a_repeat_picked_for_an_occurrence_puts_an_event_there() {
    let series = mondays("FREQ=WEEKLY;BYDAY=MO");
    let repeats = |rule| EventChanges { recurrence: Some(repeating(rule)), ..EventChanges::default() };
    let first = |from, rule| changed(&series, from, repeats(rule)).time;
    let every_other = "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO";
    assert_eq!(first("2026-12-21T02:00:00Z", every_other), None, "every other Monday from the first is there");
    let second = Some(an_hour_from("2026-12-14T02:00:00Z"));
    assert_eq!(first("2026-12-14T02:00:00Z", every_other), second, "from the second on");
    assert_eq!(first("2026-12-28T02:00:00Z", every_other), second);
    assert_eq!(first("2026-12-28T02:00:00Z", "FREQ=WEEKLY;COUNT=2;BYDAY=MO"), None, "it is said to end before");
    assert_eq!(first("2026-12-14T02:00:00Z", "FREQ=YEARLY"), second, "on its own day of the year");
    let other_months = "FREQ=MONTHLY;INTERVAL=2;BYDAY=1MO";
    let january = Some(an_hour_from("2027-01-04T02:00:00Z"));
    assert_eq!(first("2027-01-04T02:00:00Z", other_months), january, "sooner in its month than the first was");
    assert_eq!(first("2027-03-01T02:00:00Z", other_months), january);
}

#[test]
fn a_series_carried_on_starts_where_the_series_put_the_instance_it_carries_on_from() {
    let away = Kind::OutOfOffice(KindDetails::default());
    let series = Event { kind: away.clone(), status: Status::Tentative, ..mondays("FREQ=WEEKLY") };
    let rest = Recurrence::of(&"FREQ=WEEKLY".parse().unwrap());
    let third = InstanceStart::At(at("2026-12-21T02:00:00Z"));
    let following = following_series(&series, third, rest.clone(), &calendar(false), &bangkok(), &mut counter());
    assert_eq!(following.time.window(&bangkok()).start, at("2026-12-21T02:00:00Z"));
    assert_eq!(following.series, Series::Recurring(rest));
    assert_eq!((following.title.as_str(), following.kind, following.status), ("Planning", away, Status::Tentative));
    assert_ne!(following.remote, series.remote);
}

#[test]
fn a_new_event_is_the_persons_own_reminded_as_its_calendar_reminds() {
    let time = EventTime::day(date(2026, 12, 9));
    let primary = Calendar { primary: true, ..calendar(false) };
    let event = new_event(&primary, time.clone(), &mut counter());
    let me = Person { email: Some("me@example.com".to_owned()), name: None, is_self: true };
    assert_eq!((event.organizer.as_ref(), event.creator.as_ref()), (Some(&me), Some(&me)));
    assert!(event.is_organizer() && event.reminders == Reminders::CalendarDefault);
    assert_eq!((event.calendar, &event.time, event.remote.len()), (CalendarId(1), &time, 26));
    let shared = new_event(&calendar(false), time, &mut counter());
    assert_eq!(shared.organizer.and_then(|organizer| organizer.email), None, "a shared calendar names no one");
}
