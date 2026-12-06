use std::collections::HashMap;
use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_core::AccountId;

use super::due_reminders;
use crate::calendar::{Calendar, CalendarId, Settings};
use crate::event::{Attendee, Event, Person, Reminder, ReminderMethod, Reminders, Response, Status};
use crate::occurrence::Occurrence;
use crate::time::{EventTime, Window};

const WORK: CalendarId = CalendarId(1);
const ACCOUNT: AccountId = AccountId(7);

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn calendars(shown: bool) -> HashMap<CalendarId, Calendar> {
    let calendar = Calendar {
        selected: shown,
        default_reminders: vec![Reminder::popup(10), Reminder { method: ReminderMethod::Email, minutes: 30 }],
        ..Calendar::new(WORK, ACCOUNT, "work", "Work")
    };
    HashMap::from([(WORK, calendar)])
}

fn occurrence(event: Event) -> Occurrence {
    let time = event.time.clone();
    Occurrence::new(Arc::new(event), time, None)
}

fn meeting(remote: &str, start: &str) -> Event {
    let start = at(start);
    Event::new(WORK, remote, EventTime::timed(start, start, None))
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

#[test]
fn each_occurrence_reminds_by_its_own_pop_ups_or_its_calendars_soonest_first() {
    let own = Event {
        reminders: Reminders::Own(vec![Reminder::popup(60), Reminder::popup(60), Reminder::popup(5)]),
        ..meeting("own", "2026-12-07T10:00:00Z")
    };
    let occurrences = [own, meeting("default", "2026-12-07T09:30:00Z")].map(occurrence);
    let due = due_reminders(&occurrences, &calendars(true), &HashMap::new(), day(), &TimeZone::UTC);
    let found: Vec<(&str, u32, Timestamp)> =
        due.iter().map(|d| (d.occurrence.event.remote.as_str(), d.minutes, d.at)).collect();
    assert_eq!(
        found,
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
    let none = |events: Vec<Event>, shown: bool, settings: HashMap<AccountId, Settings>| {
        let occurrences: Vec<Occurrence> = events.into_iter().map(occurrence).collect();
        due_reminders(&occurrences, &calendars(shown), &settings, day(), &TimeZone::UTC).is_empty()
    };
    let cancelled = Event { status: Status::Cancelled, ..meeting("c", "2026-12-07T10:00:00Z") };
    assert!(none(vec![cancelled, invitation(Response::Declined)], true, HashMap::new()));
    assert!(none(vec![meeting("hidden", "2026-12-07T10:00:00Z")], false, HashMap::new()));
    let answered_only = HashMap::from([(ACCOUNT, Settings { reminds_answered_only: true, ..Settings::default() })]);
    assert!(none(vec![invitation(Response::NeedsAction)], true, answered_only.clone()));
    assert!(!none(vec![invitation(Response::Tentative)], true, answered_only));
    assert!(!none(vec![invitation(Response::NeedsAction)], true, HashMap::new()));
    let tomorrow = meeting("later", "2026-12-08T09:00:00Z");
    assert!(none(vec![tomorrow], true, HashMap::new()), "it goes off tomorrow, past the window");
}
