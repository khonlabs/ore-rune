use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;
use jiff::civil::date;
use ore_calendar::calendar::{AccessRole, Calendar, CalendarId, Palette, Swatch};
use ore_calendar::change::{
    CalendarListChange, ColorChange, ConferenceChange, EventChanges, GuestChanges, RecurrenceChange,
};
use ore_calendar::event::{
    Attachment, Attendee, AutoDecline, Availability, ChatStatus, Conference, ConferenceStatus, EntryKind, EntryPoint,
    Event, EventId, GuestPermissions, Kind, KindDetails, Person, Reminder, ReminderMethod, Reminders, Response, Series,
    Status, Visibility, WorkPlace,
};
use ore_calendar::recurrence::Recurrence;
use ore_calendar::request::Work;
use ore_calendar::time::{EventTime, InstanceStart};
use ore_core::AccountId;
use serde_json::{Value, json};

use super::{
    calendar, calendar_of, event, event_of, instance, instance_of, palette, palette_of, parse, text, work, work_of,
};
use crate::Error;

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

/// `value` written to its column and read back as `read` reads it.
fn through_column<T>(value: &Value, read: impl Fn(&Value) -> Result<T, Error>) -> T {
    read(&parse(&text(value), "test record").unwrap()).unwrap()
}

/// An event with every field away from its zero value.
fn everything() -> Event {
    Event {
        calendar: CalendarId(3),
        remote: "abc123".to_owned(),
        uid: Some("abc123@google.com".to_owned()),
        etag: Some("\"3378\"".to_owned()),
        status: Status::Tentative,
        series: Series::Recurring(Recurrence {
            lines: vec!["RRULE:FREQ=WEEKLY;BYDAY=MO".to_owned(), "EXDATE;TZID=Asia/Bangkok:20261214T090000".to_owned()],
        }),
        time: EventTime::Timed {
            start: at("2026-12-07T02:00:00Z"),
            end: at("2026-12-07T03:30:00Z"),
            zone: Some("Asia/Bangkok".to_owned()),
            end_zone: Some("Europe/London".to_owned()),
        },
        end_unspecified: true,
        title: "Planning ✨ “quarterly”\n".to_owned(),
        details: "<b>Agenda</b>\\n".to_owned(),
        location: "Room 4".to_owned(),
        color: Some("5".to_owned()),
        availability: Availability::Free,
        visibility: Visibility::Confidential,
        kind: Kind::OutOfOffice(KindDetails {
            auto_decline: AutoDecline::NewOnly,
            decline_message: Some("Away until Monday".to_owned()),
            chat_status: Some(ChatStatus::DoNotDisturb),
        }),
        organizer: Some(Person {
            email: Some("lead@example.com".to_owned()),
            name: Some("Lead".to_owned()),
            is_self: false,
        }),
        creator: Some(Person { email: Some(String::new()), name: None, is_self: true }),
        attendees: vec![
            Attendee {
                email: "ann@example.com".to_owned(),
                name: Some("Ann".to_owned()),
                response: Response::Tentative,
                optional: true,
                resource: false,
                is_self: true,
                organizer: false,
                comment: Some("Might be late".to_owned()),
                additional_guests: 2,
            },
            Attendee { resource: true, response: Response::Accepted, ..Attendee::new("room-4@example.com") },
        ],
        attendees_omitted: true,
        guest_permissions: GuestPermissions { can_modify: true, can_invite_others: false, can_see_other_guests: false },
        private_copy: true,
        locked: true,
        reminders: Reminders::Own(vec![Reminder { method: ReminderMethod::Email, minutes: 0 }, Reminder::popup(10)]),
        conference: Some(Conference {
            solution_name: Some("Google Meet".to_owned()),
            solution_type: Some("hangoutsMeet".to_owned()),
            icon: Some("https://example.com/meet.png".to_owned()),
            conference_id: Some("abc-defg-hij".to_owned()),
            status: Some(ConferenceStatus::Made),
            entry_points: vec![
                EntryPoint {
                    kind: EntryKind::Video,
                    uri: "https://meet.google.com/abc-defg-hij".to_owned(),
                    label: Some("meet.google.com/abc-defg-hij".to_owned()),
                    code: None,
                },
                EntryPoint {
                    kind: EntryKind::Phone,
                    uri: "tel:+1-555-0100".to_owned(),
                    label: None,
                    code: Some("123456".to_owned()),
                },
            ],
            notes: Some("Join early".to_owned()),
            request_id: Some("req-1".to_owned()),
        }),
        attachments: vec![Attachment {
            title: "Plan.pdf".to_owned(),
            link: "https://drive.google.com/file/d/1".to_owned(),
            mime_type: Some("application/pdf".to_owned()),
            icon: None,
        }],
        link: Some("https://calendar.google.com/event?eid=1".to_owned()),
        updated: Some(at("2026-12-01T08:30:15.123456789Z")),
    }
}

fn day_event() -> Event {
    Event::new(CalendarId(1), "e1", EventTime::day(date(2026, 12, 7)))
}

#[test]
fn every_part_of_an_event_reads_back_as_written() {
    let written = everything();
    assert_eq!(through_column(&event(&written), event_of), written);
}

#[test]
fn a_plain_event_leaves_out_each_field_at_its_zero_value_and_reads_back_from_that() {
    let plain = json!({
        "calendar": 1,
        "remote": "e1",
        "status": "confirmed",
        "time": { "type": "all_day", "start": "2026-12-07", "end": "2026-12-08" },
        "availability": "busy",
        "visibility": "default",
        "kind": { "type": "standard" },
        "guest_permissions": { "can_modify": false, "can_invite_others": true, "can_see_other_guests": true },
        "reminders": { "type": "calendar_default" },
    });
    assert_eq!(event(&day_event()), plain);
    assert_eq!(event_of(&plain).unwrap(), day_event());
}

#[test]
fn each_kind_series_and_reminders_of_an_event_read_back() {
    let kinds = [
        Kind::Standard,
        Kind::FocusTime(KindDetails::default()),
        Kind::WorkingLocation(WorkPlace::Home),
        Kind::WorkingLocation(WorkPlace::Office { label: Some("HQ".to_owned()) }),
        Kind::WorkingLocation(WorkPlace::Elsewhere { label: None }),
        Kind::Birthday,
        Kind::FromMail,
        Kind::Other("someNewKind".to_owned()),
    ];
    for kind in kinds {
        let written = Event { kind, ..day_event() };
        assert_eq!(through_column(&event(&written), event_of), written);
    }
    let serieses = [
        Series::Recurring(Recurrence { lines: Vec::new() }),
        Series::Instance { series: "abc".to_owned(), start: InstanceStart::Day(date(2026, 12, 14)) },
        Series::Instance { series: "abc".to_owned(), start: InstanceStart::At(at("2026-12-14T02:00:00Z")) },
    ];
    for series in serieses {
        let written = Event { series, ..day_event() };
        assert_eq!(through_column(&event(&written), event_of), written);
    }
    let written = Event { reminders: Reminders::Own(Vec::new()), ..day_event() };
    assert_eq!(through_column(&event(&written), event_of), written, "no reminders isn't the calendar's");
}

fn target() -> EventId {
    EventId { calendar: CalendarId(3), event: "abc".to_owned(), instance: Some(InstanceStart::Day(date(2026, 12, 14))) }
}

/// An edit naming every field, each at a value that could pass for none.
fn every_change() -> EventChanges {
    EventChanges {
        title: Some("Renamed".to_owned()),
        details: Some(String::new()),
        location: Some(String::new()),
        time: Some(EventTime::timed(at("2026-12-08T02:00:00Z"), at("2026-12-08T03:00:00Z"), Some("UTC"))),
        availability: Some(Availability::Busy),
        visibility: Some(Visibility::Default),
        color: Some(ColorChange::Calendar),
        reminders: Some(Reminders::CalendarDefault),
        conference: Some(ConferenceChange::Remove),
        guests: Some(GuestChanges {
            added: vec![Attendee::new("new@example.com")],
            removed: BTreeSet::from(["gone@example.com".to_owned()]),
            optional: BTreeMap::from([("ann@example.com".to_owned(), false), ("bo@example.com".to_owned(), true)]),
        }),
        guest_permissions: Some(GuestPermissions::default()),
        recurrence: Some(RecurrenceChange::Once),
    }
}

#[test]
fn every_change_on_its_way_reads_back_as_written() {
    let others = EventChanges {
        color: Some(ColorChange::Palette("7".to_owned())),
        conference: Some(ConferenceChange::AddGoogleMeet { request_id: "req-2".to_owned() }),
        guests: Some(GuestChanges::default()),
        recurrence: Some(RecurrenceChange::Repeats(Recurrence { lines: vec!["RRULE:FREQ=DAILY".to_owned()] })),
        ..EventChanges::default()
    };
    let list_changes = [
        CalendarListChange::Selected(false),
        CalendarListChange::Selected(true),
        CalendarListChange::Color { background: "#16a765".to_owned(), foreground: "#000000".to_owned() },
        CalendarListChange::Name(None),
        CalendarListChange::Name(Some(String::new())),
        CalendarListChange::Hidden(true),
        CalendarListChange::DefaultReminders(Vec::new()),
        CalendarListChange::DefaultReminders(vec![Reminder::popup(30)]),
    ];
    let mut works = vec![
        Work::Create(everything()),
        Work::Update { target: target(), changes: every_change() },
        Work::Update { target: target(), changes: others },
        Work::Update { target: target(), changes: EventChanges::default() },
        Work::Delete { target: target() },
        Work::Respond { target: target(), response: Response::Declined, comment: Some("Away".to_owned()) },
        Work::Respond { target: target(), response: Response::NeedsAction, comment: None },
        Work::Move { event: target(), to: CalendarId(4) },
        Work::Split { series: target(), at: InstanceStart::At(at("2026-12-14T02:00:00Z")), following: None },
        Work::Split { series: target(), at: InstanceStart::Day(date(2026, 12, 14)), following: Some(day_event()) },
        Work::Restore(day_event()),
        Work::Unsubscribe { calendar: CalendarId(5) },
    ];
    works.extend(list_changes.into_iter().map(|change| Work::ChangeCalendar { calendar: CalendarId(3), change }));
    for written in works {
        assert_eq!(through_column(&work(&written), work_of), written);
    }
}

#[test]
fn a_calendar_and_its_account_s_colours_read_back_as_written() {
    let written = Calendar {
        summary_override: Some("Mine".to_owned()),
        details: Some("Team events".to_owned()),
        zone: Some("Asia/Bangkok".to_owned()),
        background: Some("#16a765".to_owned()),
        foreground: Some("#000000".to_owned()),
        access: AccessRole::Owner,
        primary: true,
        selected: false,
        hidden: true,
        default_reminders: vec![Reminder::popup(10), Reminder { method: ReminderMethod::Email, minutes: 1440 }],
        conference_types: vec!["hangoutsMeet".to_owned()],
        ..Calendar::new(CalendarId(3), AccountId(2), "team@group.calendar.google.com", "Team")
    };
    let read = through_column(&calendar(&written), |value| calendar_of(value, CalendarId(3), AccountId(2)));
    assert_eq!(read, written);
    let plain = Calendar::new(CalendarId(1), AccountId(1), "me@example.com", "Me");
    assert_eq!(through_column(&calendar(&plain), |value| calendar_of(value, CalendarId(1), AccountId(1))), plain);

    let swatch = |background: &str| Swatch { background: background.to_owned(), foreground: "#1d1d1d".to_owned() };
    let colours = Palette {
        events: BTreeMap::from([("1".to_owned(), swatch("#a4bdfc")), ("11".to_owned(), swatch("#dc2127"))]),
        calendars: BTreeMap::from([("1".to_owned(), swatch("#ac725e"))]),
    };
    assert_eq!(through_column(&palette(&colours), palette_of), colours);
    assert_eq!(through_column(&palette(&Palette::default()), palette_of), Palette::default());
}

#[test]
fn where_an_instance_begins_reads_back_from_its_text() {
    let starts = [
        (None, ""),
        (Some(InstanceStart::Day(date(2026, 12, 7))), "day:2026-12-07"),
        (Some(InstanceStart::At(at("2026-12-07T02:00:00Z"))), "at:2026-12-07T02:00:00Z"),
    ];
    for (start, text) in starts {
        assert_eq!(instance(start), text);
        assert_eq!(instance_of(text).unwrap(), start);
    }
}

#[test]
fn what_no_ore_writes_is_corrupt() {
    let plain = event(&day_event());
    let with = |name: &str, value: Value| {
        let mut changed = plain.clone();
        changed[name] = value;
        changed
    };
    let without = |name: &str| {
        let mut changed = plain.clone();
        changed.as_object_mut().unwrap().remove(name);
        changed
    };
    let events = [
        json!([1, 2]),
        with("status", json!("postponed")),
        with("status", json!(3)),
        without("status"),
        without("time"),
        with("time", json!({ "type": "fortnight" })),
        with("time", json!({ "type": "all_day", "start": "2026-13-01", "end": "2026-12-08" })),
        with("kind", json!({ "type": "holiday" })),
        with("calendar", json!(-1)),
        with("calendar", json!("1")),
        with("title", json!(["a"])),
        with("attendees", json!({ "email": "a@example.com" })),
        with("series", json!({ "type": "instance", "series": "abc", "start": "week:3" })),
        with("series", json!({ "type": "instance", "series": "abc" })),
        with("updated", json!("yesterday")),
    ];
    for written in events {
        assert!(matches!(event_of(&written), Err(Error::Corrupt(_))), "{written}");
    }
    let works = [
        json!({ "type": "archive" }),
        json!({ "type": "delete" }),
        json!({ "type": "split", "series": { "calendar": 1, "event": "abc" } }),
        json!({ "type": "update", "target": { "calendar": 1, "event": "abc" }, "changes": { "color": { "type": "red" } } }),
        json!({ "event": {} }),
    ];
    for written in works {
        assert!(matches!(work_of(&written), Err(Error::Corrupt(_))), "{written}");
    }
    assert!(matches!(parse("{\"remote\": ", "calendar event"), Err(Error::Corrupt(_))));
    assert!(matches!(instance_of("2026-12-07"), Err(Error::Corrupt(_))));
}
