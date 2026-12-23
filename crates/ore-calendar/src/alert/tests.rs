use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_core::AccountId;

use super::{DueReminder, Lead, Look, lead, look};
use crate::calendar::{Calendar, CalendarId, Settings};
use crate::event::{Attendee, Event, EventId, Person, Reminder, ReminderMethod, Reminders, Response, Status};
use crate::occurrence::Occurrence;
use crate::store::{CalendarList, CalendarStore, EventPage};
use crate::time::{EventTime, Window};

const WORK: CalendarId = CalendarId(1);
const ACCOUNT: AccountId = AccountId(7);

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn work(shown: bool) -> Calendar {
    Calendar {
        selected: shown,
        default_reminders: vec![Reminder::popup(10), Reminder { method: ReminderMethod::Email, minutes: 30 }],
        ..Calendar::new(WORK, ACCOUNT, "work", "Work")
    }
}

/// A store with `calendars` listed, their ids counting from 1, and `events` on them.
fn store_with(calendars: Vec<Calendar>, events: Vec<Event>) -> CalendarStore {
    let mut store = CalendarStore::new();
    let ids: Vec<CalendarId> = calendars.iter().map(|calendar| calendar.id).collect();
    let list = CalendarList { calendars, removed: Vec::new(), complete: true, token: None };
    store.apply_calendar_list(ACCOUNT, list);
    for calendar in ids {
        let events = events.iter().filter(|event| event.calendar == calendar).cloned().collect();
        store.apply_events(EventPage { calendar, events, removed: Vec::new(), listing: None });
    }
    store
}

/// The reminders of `events` on `calendar` that go off on the 7th.
fn reminders_of(events: Vec<Event>, calendar: Calendar, settings: Settings) -> Vec<DueReminder> {
    let mut store = store_with(vec![calendar], events);
    store.set_settings(ACCOUNT, settings);
    store.reminders(day(), &TimeZone::UTC)
}

fn occurrence(event: Event) -> Occurrence {
    let time = event.time.clone();
    Occurrence::new(Arc::new(event), time, None)
}

fn meeting(remote: &str, start: &str) -> Event {
    let start = at(start);
    let end = start + jiff::SignedDuration::from_hours(1);
    Event::new(WORK, remote, EventTime::timed(start, end, None))
}

fn all_day(remote: &str, first: jiff::civil::Date) -> Event {
    Event::new(WORK, remote, EventTime::day(first))
}

fn invitation(response: Response) -> Event {
    Event {
        organizer: Some(Person { email: Some("ploy@example.com".to_owned()), ..Person::default() }),
        attendees: vec![Attendee { is_self: true, response, ..Attendee::new("me@example.com") }],
        ..meeting("invite", "2026-12-07T11:00:00Z")
    }
}

fn day() -> Window {
    Window::days(date(2026, 12, 7), date(2026, 12, 7), &TimeZone::UTC)
}

fn found(due: &[DueReminder]) -> Vec<(&str, u32, Timestamp)> {
    due.iter().map(|d| (d.occurrence.event.remote.as_str(), d.minutes, d.at)).collect()
}

#[test]
fn each_occurrence_reminds_by_its_own_pop_ups_or_its_calendars_soonest_first() {
    let own = Event {
        reminders: Reminders::Own(vec![Reminder::popup(60), Reminder::popup(60), Reminder::popup(5)]),
        ..meeting("own", "2026-12-07T10:00:00Z")
    };
    let due = reminders_of(vec![own, meeting("default", "2026-12-07T09:30:00Z")], work(true), Settings::default());
    assert_eq!(
        found(&due),
        [
            ("own", 60, at("2026-12-07T09:00:00Z")),
            ("default", 10, at("2026-12-07T09:20:00Z")),
            ("own", 5, at("2026-12-07T09:55:00Z")),
        ],
        "an email reminder is its calendar's to send; the same lead twice goes off once"
    );
}

#[test]
fn nothing_reminds_of_what_wont_be_attended_or_isnt_shown() {
    let none =
        |events: Vec<Event>, shown: bool, settings: Settings| reminders_of(events, work(shown), settings).is_empty();
    let cancelled = Event { status: Status::Cancelled, ..meeting("c", "2026-12-07T10:00:00Z") };
    assert!(none(vec![cancelled, invitation(Response::Declined)], true, Settings::default()));
    assert!(none(vec![meeting("hidden", "2026-12-07T10:00:00Z")], false, Settings::default()));
    let answered_only = Settings { reminds_answered_only: true, ..Settings::default() };
    assert!(none(vec![invitation(Response::NeedsAction)], true, answered_only));
    assert!(!none(vec![invitation(Response::Tentative)], true, answered_only));
    assert!(!none(vec![invitation(Response::NeedsAction)], true, Settings::default()));
    let tomorrow = meeting("later", "2026-12-08T09:00:00Z");
    assert!(none(vec![tomorrow], true, Settings::default()), "it goes off tomorrow, past the window");
}

#[test]
fn a_look_tells_what_went_off_since_the_last_and_says_when_the_next_goes_off() {
    let own = Event {
        reminders: Reminders::Own(vec![Reminder::popup(60), Reminder::popup(10)]),
        ..meeting("standup", "2026-12-07T10:00:00Z")
    };
    let reminders = reminders_of(vec![own, meeting("review", "2026-12-07T11:00:00Z")], work(true), Settings::default());
    let Look { due, next } = look(reminders.clone(), at("2026-12-07T09:00:30Z"), &TimeZone::UTC);
    assert_eq!(found(&due), [("standup", 60, at("2026-12-07T09:00:00Z"))]);
    assert_eq!(next, Some(at("2026-12-07T09:50:00Z")), "the stand-up's second reminder");
    let at_the_next = look(reminders[1..].to_vec(), at("2026-12-07T09:50:00Z"), &TimeZone::UTC);
    assert!(at_the_next.due.is_empty(), "a reminder goes off once the clock has passed it");
    assert_eq!(at_the_next.next, Some(at("2026-12-07T09:50:00Z")));
}

#[test]
fn a_late_look_tells_each_occurrence_once_and_nothing_of_what_has_ended() {
    let own = Event {
        reminders: Reminders::Own(vec![Reminder::popup(60), Reminder::popup(10)]),
        ..meeting("standup", "2026-12-07T10:00:00Z")
    };
    let early = meeting("early", "2026-12-07T07:00:00Z");
    let reminders = reminders_of(vec![own, early], work(true), Settings::default());
    // The computer slept from 06:00 until 10:30.
    let Look { due, next } = look(reminders, at("2026-12-07T10:30:00Z"), &TimeZone::UTC);
    assert_eq!(
        found(&due),
        [("standup", 10, at("2026-12-07T09:50:00Z"))],
        "the stand-up, still on, alerts once, by its reminder nearest its start; the early meeting is over"
    );
    assert_eq!(next, None);
}

#[test]
fn an_alert_says_how_soon_its_occurrence_starts_as_of_when_it_shows() {
    let standup = occurrence(meeting("standup", "2026-12-07T10:00:00Z"));
    let lead_at = |now: &str| lead(&standup, at(now), &TimeZone::UTC);
    assert_eq!(lead_at("2026-12-07T09:50:00Z"), Lead::Minutes(10));
    assert_eq!(lead_at("2026-12-07T09:50:20Z"), Lead::Minutes(10), "to the nearest minute");
    assert_eq!(lead_at("2026-12-07T09:59:45Z"), Lead::Minutes(0));
    assert_eq!(lead_at("2026-12-07T10:05:00Z"), Lead::Minutes(-5), "a snoozed alert of a meeting under way");
    let holiday = occurrence(all_day("holiday", date(2026, 12, 10)));
    let days_at = |now: &str| lead(&holiday, at(now), &TimeZone::UTC);
    assert_eq!(days_at("2026-12-09T09:00:00Z"), Lead::Days(1));
    assert_eq!(days_at("2026-12-10T00:00:00Z"), Lead::Days(0));
    assert_eq!(days_at("2026-12-07T00:00:00Z"), Lead::Days(3));
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    assert_eq!(lead(&holiday, at("2026-12-09T18:00:00Z"), &bangkok), Lead::Days(0), "already the 10th in Bangkok");
}

#[test]
fn the_store_finds_reminders_going_off_weeks_before_their_events() {
    let far = Event {
        reminders: Reminders::Own(vec![Reminder::popup(Reminder::LONGEST_MINUTES)]),
        ..meeting("far", "2027-01-04T09:00:00Z")
    };
    let store = store_with(vec![work(true)], vec![far, meeting("soon", "2026-12-07T10:00:00Z")]);
    let due = store.reminders(day(), &TimeZone::UTC);
    assert_eq!(
        found(&due),
        [("far", Reminder::LONGEST_MINUTES, at("2026-12-07T09:00:00Z")), ("soon", 10, at("2026-12-07T09:50:00Z"))]
    );
}

#[test]
fn an_occurrence_stops_alerting_once_declined_deleted_or_its_calendar_hidden() {
    let id = |remote: &str| EventId { calendar: WORK, event: remote.to_owned(), instance: None };
    let store =
        store_with(vec![work(true)], vec![meeting("standup", "2026-12-07T10:00:00Z"), invitation(Response::Declined)]);
    assert!(store.alerting(&id("standup"), &TimeZone::UTC).is_some());
    assert!(store.alerting(&id("invite"), &TimeZone::UTC).is_none(), "declined");
    assert!(store.alerting(&id("gone"), &TimeZone::UTC).is_none());
    let mut hidden = store.clone();
    let list = CalendarList { calendars: vec![work(false)], removed: Vec::new(), complete: true, token: None };
    hidden.apply_calendar_list(ACCOUNT, list);
    assert!(hidden.alerting(&id("standup"), &TimeZone::UTC).is_none(), "its calendar isn't shown");
}

#[test]
fn an_all_day_reminder_goes_off_at_its_hour_though_the_clocks_change_that_night() {
    let new_york = TimeZone::get("America/New_York").unwrap();
    // Monday 9 March 2026 in New York, reminded two days before at 09:00: on the Saturday, the
    // clocks going forward on the Sunday between.
    let holiday = Event { reminders: Reminders::Own(vec![Reminder::popup(39 * 60)]), ..all_day("h", date(2026, 3, 9)) };
    let window = Window::days(date(2026, 3, 1), date(2026, 3, 9), &new_york);
    let due = store_with(vec![work(true)], vec![holiday]).reminders(window, &new_york);
    assert_eq!(found(&due), [("h", 39 * 60, at("2026-03-07T14:00:00Z"))], "09:00, still in winter time");
}

#[test]
fn a_moment_with_no_length_is_alerted_of_as_it_comes_and_not_long_after() {
    let deadline = Event {
        reminders: Reminders::Own(vec![Reminder::popup(0)]),
        ..Event::new(WORK, "deadline", EventTime::timed(at("2026-12-07T10:00:00Z"), at("2026-12-07T10:00:00Z"), None))
    };
    let reminders = reminders_of(vec![deadline], work(true), Settings::default());
    let told = |now: &str| look(reminders.clone(), at(now), &TimeZone::UTC).due.len();
    assert_eq!(told("2026-12-07T10:00:00Z"), 0, "it goes off once the clock has passed it");
    assert_eq!(told("2026-12-07T10:00:01Z"), 1);
    assert_eq!(told("2026-12-07T11:00:00Z"), 0, "over long ago");
}

#[test]
fn a_meeting_on_two_calendars_alerts_once_by_the_reminders_of_each_copy_that_calls_for_them() {
    const TEAM: CalendarId = CalendarId(2);
    // Made on the team's calendar, which reminds of nothing; the person is invited on their own.
    let team = Calendar::new(TEAM, ACCOUNT, "team", "Team");
    let made = Event {
        calendar: TEAM,
        organizer: Some(Person { is_self: true, ..Person::default() }),
        ..meeting("invite", "2026-12-07T11:00:00Z")
    };
    let copies = |response: Response| -> Vec<Event> {
        let uid = Some("invite@example.com".to_owned());
        vec![Event { uid: uid.clone(), ..made.clone() }, Event { uid, ..invitation(response) }]
    };
    let store = store_with(vec![work(true), team.clone()], copies(Response::Accepted));
    let due = store.reminders(day(), &TimeZone::UTC);
    assert_eq!(found(&due), [("invite", 10, at("2026-12-07T10:50:00Z"))]);
    assert_eq!(due[0].occurrence.event.calendar, TEAM, "under the copy the calendar shows");
    let told = due[0].occurrence.id();
    assert_eq!(store.alerting(&told, &TimeZone::UTC).as_ref(), Some(&due[0].occurrence));
    let other = EventId { calendar: WORK, ..told };
    assert!(store.alerting(&other, &TimeZone::UTC).is_none(), "one copy alerts for both");

    let store = store_with(vec![work(true), team], copies(Response::Declined));
    assert!(store.reminders(day(), &TimeZone::UTC).is_empty(), "the copy that reminds was declined");
}
