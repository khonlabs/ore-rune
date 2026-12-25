use jiff::Timestamp;
use jiff::civil::date;
use ore_calendar::event::{EntryPoint, KindDetails};
use ore_core::document::Href;
use serde_json::{Value, json};

use super::*;

const WORK: CalendarId = CalendarId(3);

fn read(json: Value) -> Result<Mapped, ServerError> {
    event(WORK, serde_json::from_value(json).unwrap())
}

fn mapped(json: Value) -> Event {
    match read(json).unwrap() {
        Mapped::Event(event) => *event,
        Mapped::Removed(id) => panic!("removed {id:?}"),
    }
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

#[test]
fn an_event_reads_whole() {
    let event = mapped(json!({
        "id": "review", "etag": "\"31\"", "status": "confirmed", "iCalUID": "review@google.com",
        "htmlLink": "https://www.google.com/calendar/event?eid=cmV2aWV3", "updated": "2026-12-01T03:00:00.000Z",
        "summary": "Design review", "description": "<b>Agenda</b>", "location": "Room 4", "colorId": "11",
        "creator": { "email": "ploy@example.com", "displayName": "Ploy" },
        "organizer": { "email": "ploy@example.com", "displayName": "Ploy" },
        "start": { "dateTime": "2026-12-07T09:00:00+07:00", "timeZone": "Asia/Bangkok" },
        "end": { "dateTime": "2026-12-07T10:30:00+07:00", "timeZone": "Asia/Bangkok" },
        "transparency": "transparent", "visibility": "private",
        "attendees": [
            { "email": "ploy@example.com", "organizer": true, "responseStatus": "accepted" },
            { "email": "me@gmail.com", "self": true, "responseStatus": "tentative", "comment": "Late a bit" },
            { "email": "room-4@resource.calendar.google.com", "resource": true, "responseStatus": "accepted" },
            { "email": "anan@example.com", "optional": true, "additionalGuests": 1 },
            { "displayName": "No address" },
        ],
        "guestsCanModify": true, "guestsCanSeeOtherGuests": false,
        "reminders": { "useDefault": false, "overrides": [{ "method": "popup", "minutes": 15 }, { "method": "sms", "minutes": 5 }] },
        "conferenceData": {
            "createRequest": { "requestId": "req-1", "status": { "statusCode": "success" } },
            "entryPoints": [
                { "entryPointType": "video", "uri": "https://meet.google.com/abc-defg-hij", "label": "meet.google.com/abc-defg-hij" },
                { "entryPointType": "phone", "uri": "tel:+66-2-123-4567", "pin": "123456" },
            ],
            "conferenceSolution": { "key": { "type": "hangoutsMeet" }, "name": "Google Meet", "iconUri": "https://x/meet.png" },
            "conferenceId": "abc-defg-hij",
        },
        "attachments": [{ "fileUrl": "https://drive.google.com/open?id=1", "title": "Deck", "mimeType": "application/pdf" }, { "title": "No link" }],
        "eventType": "default",
    }));
    assert_eq!(event.calendar, WORK);
    assert_eq!(event.id(), EventId { calendar: WORK, event: "review".to_owned(), instance: None });
    assert_eq!((event.uid.as_deref(), event.etag.as_deref()), (Some("review@google.com"), Some("\"31\"")));
    assert_eq!(event.updated, Some(at("2026-12-01T03:00:00Z")));
    assert_eq!(
        event.time,
        EventTime::Timed {
            start: at("2026-12-07T02:00:00Z"),
            end: at("2026-12-07T03:30:00Z"),
            zone: Some("Asia/Bangkok".to_owned()),
            end_zone: Some("Asia/Bangkok".to_owned()),
        }
    );
    assert_eq!(
        (event.title.as_str(), event.details.as_str(), event.location.as_str()),
        ("Design review", "<b>Agenda</b>", "Room 4")
    );
    assert_eq!(event.color.as_deref(), Some("11"));
    assert_eq!((event.availability, event.visibility), (Availability::Free, Visibility::Private));
    assert_eq!(
        event.organizer,
        Some(Person { email: Some("ploy@example.com".to_owned()), name: Some("Ploy".to_owned()), is_self: false })
    );
    assert_eq!(event.attendees.len(), 4, "a guest without an address is no guest");
    let me = event.self_attendee().unwrap();
    assert_eq!((me.response, me.comment.as_deref()), (Response::Tentative, Some("Late a bit")));
    assert!(event.attendees[2].resource);
    assert_eq!((event.attendees[3].optional, event.attendees[3].additional_guests), (true, 1));
    assert_eq!(event.attendees[3].response, Response::NeedsAction);
    assert_eq!(
        event.guest_permissions,
        GuestPermissions { can_modify: true, can_invite_others: true, can_see_other_guests: false }
    );
    assert_eq!(event.reminders, Reminders::Own(vec![Reminder::popup(15)]), "text messages are no reminder Ore knows");
    let call = event.conference.unwrap();
    assert_eq!(call.status, Some(ConferenceStatus::Made));
    assert_eq!(call.solution_type.as_deref(), Some(Conference::GOOGLE_MEET));
    assert_eq!(call.video_link().as_ref().map(Href::as_str), Some("https://meet.google.com/abc-defg-hij"));
    assert_eq!(call.request_id.as_deref(), Some("req-1"));
    assert_eq!(
        call.entry_points[1],
        EntryPoint {
            kind: EntryKind::Phone,
            uri: "tel:+66-2-123-4567".to_owned(),
            label: None,
            code: Some("123456".to_owned())
        }
    );
    assert_eq!(event.attachments.len(), 1, "a file without a link is no file to open");
    assert_eq!(event.attachments[0].mime_type.as_deref(), Some("application/pdf"));
    assert_eq!(event.kind, Kind::Standard);
    assert_eq!(event.link.as_deref(), Some("https://www.google.com/calendar/event?eid=cmV2aWV3"));
}

#[test]
fn whole_days_end_the_day_after_their_last() {
    let day = |start: &str, end: Option<&str>| {
        let mut json = json!({ "id": "off", "start": { "date": start } });
        if let Some(end) = end {
            json["end"] = json!({ "date": end });
        }
        mapped(json).time
    };
    assert_eq!(
        day("2026-12-24", Some("2026-12-27")),
        EventTime::AllDay { start: date(2026, 12, 24), end: date(2026, 12, 27) }
    );
    assert_eq!(day("2026-12-24", None), EventTime::day(date(2026, 12, 24)));
    assert_eq!(day("2026-12-24", Some("2026-12-20")), EventTime::day(date(2026, 12, 24)));
}

#[test]
fn a_time_without_an_end_or_zone_is_the_shortest() {
    let event =
        mapped(json!({ "id": "x", "start": { "dateTime": "2026-12-07T02:00:00Z" }, "endTimeUnspecified": true }));
    assert_eq!(
        event.time,
        EventTime::Timed {
            start: at("2026-12-07T02:00:00Z"),
            end: at("2026-12-07T02:00:00Z"),
            zone: None,
            end_zone: None
        }
    );
    assert!(event.end_unspecified);
    let event = mapped(json!({
        "id": "flight",
        "start": { "dateTime": "2026-12-07T09:00:00+07:00", "timeZone": "Asia/Bangkok" },
        "end": { "dateTime": "2026-12-07T17:00:00+09:00", "timeZone": "Asia/Tokyo" },
    }));
    assert_eq!(
        event.time,
        EventTime::Timed {
            start: at("2026-12-07T02:00:00Z"),
            end: at("2026-12-07T08:00:00Z"),
            zone: Some("Asia/Bangkok".to_owned()),
            end_zone: Some("Asia/Tokyo".to_owned()),
        }
    );
}

#[test]
fn a_series_and_its_instances_changed_on_their_own() {
    let series = mapped(json!({
        "id": "standup", "summary": "Standup", "recurrence": ["RRULE:FREQ=WEEKLY;BYDAY=MO", "EXDATE;TZID=Asia/Bangkok:20261214T093000"],
        "start": { "dateTime": "2026-12-07T09:30:00+07:00", "timeZone": "Asia/Bangkok" },
        "end": { "dateTime": "2026-12-07T09:45:00+07:00", "timeZone": "Asia/Bangkok" },
    }));
    assert_eq!(
        series.series,
        Series::Recurring(Recurrence {
            lines: vec!["RRULE:FREQ=WEEKLY;BYDAY=MO".to_owned(), "EXDATE;TZID=Asia/Bangkok:20261214T093000".to_owned()]
        })
    );
    let moved = mapped(json!({
        "id": "standup_20261221T023000Z", "recurringEventId": "standup", "summary": "Standup",
        "originalStartTime": { "dateTime": "2026-12-21T09:30:00+07:00", "timeZone": "Asia/Bangkok" },
        "start": { "dateTime": "2026-12-21T10:00:00+07:00", "timeZone": "Asia/Bangkok" },
        "end": { "dateTime": "2026-12-21T10:15:00+07:00", "timeZone": "Asia/Bangkok" },
    }));
    let start = InstanceStart::At(at("2026-12-21T02:30:00Z"));
    assert_eq!(moved.series, Series::Instance { series: "standup".to_owned(), start });
    assert_eq!(moved.remote, "standup_20261221T023000Z");
    assert_eq!(moved.id(), EventId { calendar: WORK, event: "standup".to_owned(), instance: Some(start) });

    // A cancelled instance may say no more than where its series put it.
    let cancelled = mapped(json!({
        "id": "standup_20261228T023000Z", "recurringEventId": "standup", "status": "cancelled",
        "originalStartTime": { "dateTime": "2026-12-28T09:30:00+07:00", "timeZone": "Asia/Bangkok" },
    }));
    assert_eq!(cancelled.status, Status::Cancelled);
    let start = at("2026-12-28T02:30:00Z");
    assert_eq!(cancelled.time, EventTime::timed(start, start, None));
    let day = mapped(json!({
        "id": "birthdays_20261224", "recurringEventId": "birthdays", "status": "cancelled",
        "originalStartTime": { "date": "2026-12-24" },
    }));
    assert_eq!(
        day.series,
        Series::Instance { series: "birthdays".to_owned(), start: InstanceStart::Day(date(2026, 12, 24)) }
    );
    assert_eq!(day.time, EventTime::day(date(2026, 12, 24)));
}

#[test]
fn dates_added_to_a_series_under_a_rules_name_are_dates() {
    let series = mapped(json!({
        "id": "workshop", "summary": "Workshop",
        "recurrence": ["RRULE:DATE;TZID=Asia/Bangkok:20261209T093000,20261216T093000", "RRULE:FREQ=MONTHLY;COUNT=2"],
        "start": { "dateTime": "2026-12-07T09:30:00+07:00", "timeZone": "Asia/Bangkok" },
        "end": { "dateTime": "2026-12-07T10:30:00+07:00", "timeZone": "Asia/Bangkok" },
    }));
    let Series::Recurring(Recurrence { lines }) = series.series else { panic!("no series") };
    assert_eq!(lines, ["RDATE;TZID=Asia/Bangkok:20261209T093000,20261216T093000", "RRULE:FREQ=MONTHLY;COUNT=2"]);
}

#[test]
fn what_is_cancelled_with_no_place_in_a_series_is_gone() {
    for json in [
        json!({ "id": "lunch", "status": "cancelled" }),
        json!({ "id": "standup", "status": "cancelled", "recurrence": ["RRULE:FREQ=DAILY"] }),
        // An instance its series no longer makes.
        json!({ "id": "standup_20261214", "status": "cancelled" }),
        json!({ "id": "standup_20261221", "status": "cancelled", "recurringEventId": "standup" }),
    ] {
        let id = json["id"].as_str().unwrap().to_owned();
        assert_eq!(read(json).unwrap(), Mapped::Removed(EventId { calendar: WORK, event: id, instance: None }));
    }
}

#[test]
fn kinds_carry_what_they_do() {
    let kind = |json: Value| mapped(json!({ "id": "k", "start": { "date": "2026-12-07" } }).merged(json)).kind;
    assert_eq!(
        kind(
            json!({ "eventType": "outOfOffice", "outOfOfficeProperties": { "autoDeclineMode": "declineAllConflictingInvitations", "declineMessage": "Away" } })
        ),
        Kind::OutOfOffice(KindDetails {
            auto_decline: AutoDecline::All,
            decline_message: Some("Away".to_owned()),
            chat_status: None
        })
    );
    assert_eq!(
        kind(
            json!({ "eventType": "focusTime", "focusTimeProperties": { "autoDeclineMode": "declineOnlyNewConflictingInvitations", "chatStatus": "doNotDisturb" } })
        ),
        Kind::FocusTime(KindDetails {
            auto_decline: AutoDecline::NewOnly,
            decline_message: None,
            chat_status: Some(ChatStatus::DoNotDisturb)
        })
    );
    assert_eq!(
        kind(
            json!({ "eventType": "workingLocation", "workingLocationProperties": { "type": "homeOffice", "homeOffice": {} } })
        ),
        Kind::WorkingLocation(WorkPlace::Home)
    );
    assert_eq!(
        kind(
            json!({ "eventType": "workingLocation", "workingLocationProperties": { "type": "officeLocation", "officeLocation": { "label": "HQ" } } })
        ),
        Kind::WorkingLocation(WorkPlace::Office { label: Some("HQ".to_owned()) })
    );
    assert_eq!(
        kind(
            json!({ "eventType": "workingLocation", "workingLocationProperties": { "type": "customLocation", "customLocation": { "label": "Café" } } })
        ),
        Kind::WorkingLocation(WorkPlace::Elsewhere { label: Some("Café".to_owned()) })
    );
    assert_eq!(kind(json!({ "eventType": "birthday" })), Kind::Birthday);
    assert_eq!(kind(json!({ "eventType": "fromGmail" })), Kind::FromMail);
    assert_eq!(kind(json!({ "eventType": "appointmentSchedule" })), Kind::Other("appointmentSchedule".to_owned()));
    assert_eq!(kind(json!({})), Kind::Standard);
}

#[test]
fn a_call_asked_for_is_on_its_way_until_made() {
    let call = |status: &str| {
        let data = json!({ "createRequest": { "requestId": "r", "conferenceSolutionKey": { "type": "hangoutsMeet" }, "status": { "statusCode": status } } });
        mapped(json!({ "id": "c", "start": { "date": "2026-12-07" }, "conferenceData": data })).conference.unwrap()
    };
    assert_eq!(call("pending").status, Some(ConferenceStatus::Pending));
    assert_eq!(call("pending").solution_type.as_deref(), Some(Conference::GOOGLE_MEET));
    assert_eq!(call("failure").status, Some(ConferenceStatus::Failed));
    let added = mapped(json!({
        "id": "c", "start": { "date": "2026-12-07" },
        "conferenceData": { "entryPoints": [{ "entryPointType": "video", "uri": "https://zoom.us/j/1", "passcode": "42" }],
                            "conferenceSolution": { "key": { "type": "addOn" }, "name": "Zoom" } },
    }));
    let call = added.conference.unwrap();
    assert_eq!((call.status, call.entry_points[0].code.as_deref()), (Some(ConferenceStatus::Made), Some("42")));
}

#[test]
fn what_an_event_cant_be_without_must_be_readable() {
    let garbled = |json: Value| matches!(read(json), Err(ServerError::Garbled(_)));
    assert!(garbled(json!({ "id": "x" })), "no time");
    assert!(garbled(json!({ "id": "x", "start": { "dateTime": "next tuesday" } })));
    assert!(garbled(json!({ "id": "x", "start": { "date": "2026-13-40" } })));
    assert!(
        garbled(json!({ "id": "x", "recurringEventId": "s", "start": { "date": "2026-12-07" } })),
        "an instance must say where"
    );
    assert!(garbled(json!({ "id": "x", "start": { "date": "2026-12-07" }, "updated": "yesterday" })));
    // What Ore has no word for yet is its default.
    let event = mapped(
        json!({ "id": "x", "status": "draft", "visibility": "secret", "start": { "date": "2026-12-07" }, "attendees": [{ "email": "a@b", "responseStatus": "maybe" }] }),
    );
    assert_eq!(
        (event.status, event.visibility, event.attendees[0].response),
        (Status::Confirmed, Visibility::Default, Response::NeedsAction)
    );
    assert_eq!(event.reminders, Reminders::CalendarDefault);
}

#[test]
fn a_calendar_in_the_list() {
    let entry: CalendarListEntry = serde_json::from_value(json!({
        "id": "en.th#holiday@group.v.calendar.google.com", "summary": "Holidays in Thailand", "summaryOverride": " ",
        "description": "Public holidays", "timeZone": "Asia/Bangkok", "backgroundColor": "#16a765", "foregroundColor": "#000000",
        "accessRole": "reader", "selected": true, "hidden": false,
        "defaultReminders": [{ "method": "email", "minutes": 1440 }],
        "conferenceProperties": { "allowedConferenceSolutionTypes": ["hangoutsMeet"] },
    }))
    .unwrap();
    let mapped = calendar(entry);
    assert_eq!(mapped.remote, "en.th#holiday@group.v.calendar.google.com");
    assert_eq!(mapped.title(), "Holidays in Thailand", "a blank name of the person's own is none");
    assert_eq!((mapped.access, mapped.primary, mapped.is_shown()), (AccessRole::Reader, false, true));
    assert_eq!(mapped.default_reminders, vec![Reminder { method: ReminderMethod::Email, minutes: 1440 }]);
    assert!(mapped.can_add_google_meet());
    let roles: Vec<AccessRole> = ["owner", "writerWithoutPrivateAccess", "writer", "freeBusyReader", "none", "other"]
        .iter()
        .map(|role| calendar(serde_json::from_value(json!({ "id": "c", "accessRole": role })).unwrap()).access)
        .collect();
    assert_eq!(
        roles,
        [
            AccessRole::Owner,
            AccessRole::WriterWithoutPrivate,
            AccessRole::Writer,
            AccessRole::FreeBusyReader,
            AccessRole::None,
            AccessRole::None
        ]
    );
}

#[test]
fn colours_and_settings() {
    let colors: Colors = serde_json::from_value(json!({
        "calendar": { "1": { "background": "#ac725e", "foreground": "#1d1d1d" } },
        "event": { "11": { "background": "#dc2127", "foreground": "#1d1d1d" } },
    }))
    .unwrap();
    let palette = palette(colors);
    assert_eq!(palette.events["11"], Swatch { background: "#dc2127".to_owned(), foreground: "#1d1d1d".to_owned() });
    assert_eq!(palette.calendars.len(), 1);

    let setting = |id: &str, value: &str| Setting { id: id.to_owned(), value: value.to_owned() };
    let read = settings(&[
        setting("defaultEventLength", "30"),
        setting("remindOnRespondedEventsOnly", "true"),
        setting("autoAddHangouts", "true"),
        setting("weekStart", "1"),
    ]);
    assert_eq!(read, Settings { default_event_minutes: 30, reminds_answered_only: true, adds_calls: true });
    assert_eq!(settings(&[setting("defaultEventLength", "0")]), Settings::default());
}

/// A JSON object with another's fields over its own.
trait Merged {
    fn merged(self, other: Value) -> Value;
}

impl Merged for Value {
    fn merged(mut self, other: Value) -> Value {
        if let (Some(into), Value::Object(other)) = (self.as_object_mut(), other) {
            into.extend(other);
        }
        self
    }
}

#[test]
fn busy_times_are_matched_to_who_was_asked_and_those_google_wont_give_are_unknown() {
    let answer: resources::FreeBusy = serde_json::from_value(json!({ "calendars": {
        "ploy@example.com": { "busy": [{ "start": "2026-12-07T02:00:00Z", "end": "2026-12-07T03:00:00Z" }] },
        "anan@example.org": { "errors": [{ "domain": "global", "reason": "notFound" }], "busy": [] },
    } }))
    .unwrap();
    let asked = ["Ploy@Example.com", "anan@example.org", "mika@example.com"].map(str::to_owned);
    let busy = super::busy(&asked, &answer).unwrap();
    let dentist = Window::new(at("2026-12-07T02:00:00Z"), at("2026-12-07T03:00:00Z"));
    assert_eq!(busy["Ploy@Example.com"], FreeBusy::Busy(vec![dentist]), "an address by any case");
    assert_eq!(busy["anan@example.org"], FreeBusy::Unknown);
    assert_eq!(busy["mika@example.com"], FreeBusy::Unknown, "not answered for");

    let garbled: resources::FreeBusy =
        serde_json::from_value(json!({ "calendars": { "ploy@example.com": { "busy": [{ "start": "soon" }] } } }))
            .unwrap();
    assert!(matches!(super::busy(&asked, &garbled), Err(ServerError::Garbled(_))));
}
