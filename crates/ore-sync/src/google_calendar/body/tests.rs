use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;
use jiff::civil::date;
use ore_calendar::change::GuestChanges;
use ore_calendar::{CalendarId, Recurrence};
use serde_json::json;

use super::*;

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn review() -> Event {
    let time = EventTime::timed(at("2026-12-07T02:00:00Z"), at("2026-12-07T03:00:00Z"), Some("Asia/Bangkok"));
    let mut event = Event::new(CalendarId(1), "0123456789abcdefghijklmnop", time);
    event.title = "Design review".to_owned();
    event.location = "Room 4".to_owned();
    event
}

#[test]
fn an_event_to_make_is_written_whole() {
    let mut event = review();
    event.details = "<b>Agenda</b>".to_owned();
    event.status = Status::Tentative;
    event.color = Some("11".into());
    event.availability = Availability::Free;
    event.visibility = Visibility::Private;
    event.series = Series::Recurring(Recurrence { lines: vec!["RRULE:FREQ=WEEKLY;BYDAY=MO".to_owned()] });
    event.attendees = vec![
        Attendee { name: Some("Ploy".into()), ..Attendee::new("ploy@example.com") },
        Attendee { optional: true, ..Attendee::new("anan@example.com") },
    ];
    event.reminders =
        Reminders::Own(vec![Reminder::popup(10), Reminder { method: ReminderMethod::Email, minutes: 60 }]);
    event.conference = Some(Box::new(Conference::new_google_meet("req-1")));
    event.uid = Some("from-elsewhere@example.com".into());
    assert_eq!(
        super::event(&event),
        json!({
            "id": "0123456789abcdefghijklmnop",
            "status": "tentative",
            "summary": "Design review",
            "description": "<b>Agenda</b>",
            "location": "Room 4",
            "start": { "date": null, "dateTime": "2026-12-07T02:00:00Z", "timeZone": "Asia/Bangkok" },
            "end": { "date": null, "dateTime": "2026-12-07T03:00:00Z", "timeZone": "Asia/Bangkok" },
            "recurrence": ["RRULE:FREQ=WEEKLY;BYDAY=MO"],
            "colorId": "11",
            "transparency": "transparent",
            "visibility": "private",
            "attendees": [
                { "email": "ploy@example.com", "displayName": "Ploy", "responseStatus": "needsAction" },
                { "email": "anan@example.com", "optional": true, "responseStatus": "needsAction" },
            ],
            "guestsCanModify": false,
            "guestsCanInviteOthers": true,
            "guestsCanSeeOtherGuests": true,
            "reminders": { "useDefault": false, "overrides": [{ "method": "popup", "minutes": 10 }, { "method": "email", "minutes": 60 }] },
            "conferenceData": { "createRequest": { "requestId": "req-1", "conferenceSolutionKey": { "type": "hangoutsMeet" } } },
        })
    );
}

#[test]
fn whole_days_are_written_as_dates() {
    let event =
        Event::new(CalendarId(1), "off", EventTime::AllDay { start: date(2026, 12, 24), end: date(2026, 12, 27) });
    let body = super::event(&event);
    assert_eq!(body["start"], json!({ "date": "2026-12-24", "dateTime": null, "timeZone": null }));
    assert_eq!(body["end"], json!({ "date": "2026-12-27", "dateTime": null, "timeZone": null }));
    assert_eq!(body["reminders"], json!({ "useDefault": true, "overrides": null }));
    assert_eq!(body["status"], "confirmed");
    assert!(body.get("summary").is_none() && body.get("attendees").is_none() && body.get("eventType").is_none());
}

#[test]
fn a_call_from_elsewhere_isnt_asked_for_again() {
    let mut event = review();
    event.conference = Some(Box::new(Conference {
        solution_type: Some(Conference::GOOGLE_MEET.into()),
        status: Some(ConferenceStatus::Made),
        request_id: Some("theirs".to_owned()),
        ..Conference::default()
    }));
    assert!(super::event(&event).get("conferenceData").is_none());
}

#[test]
fn kinds_say_what_they_do() {
    let kind = |kind: Kind| {
        let mut event = review();
        event.kind = kind;
        super::event(&event)
    };
    let away = kind(Kind::OutOfOffice(KindDetails {
        auto_decline: AutoDecline::All,
        decline_message: Some("Away".to_owned()),
        chat_status: Some(ChatStatus::DoNotDisturb),
    }));
    assert_eq!(away["eventType"], "outOfOffice");
    assert_eq!(
        away["outOfOfficeProperties"],
        json!({ "autoDeclineMode": "declineAllConflictingInvitations", "declineMessage": "Away" }),
        "only focus time sets how chat shows the person"
    );
    let focus =
        kind(Kind::FocusTime(KindDetails { chat_status: Some(ChatStatus::DoNotDisturb), ..KindDetails::default() }));
    assert_eq!(focus["focusTimeProperties"], json!({ "autoDeclineMode": "declineNone", "chatStatus": "doNotDisturb" }));
    let home = kind(Kind::WorkingLocation(WorkPlace::Home));
    assert_eq!(home["workingLocationProperties"], json!({ "type": "homeOffice", "homeOffice": {} }));
    assert_eq!((&home["visibility"], &home["transparency"]), (&json!("public"), &json!("transparent")));
    let office = kind(Kind::WorkingLocation(WorkPlace::Office { label: Some("HQ".to_owned()) }));
    assert_eq!(
        office["workingLocationProperties"],
        json!({ "type": "officeLocation", "officeLocation": { "label": "HQ" } })
    );
    assert_eq!(kind(Kind::Birthday)["birthdayProperties"], json!({ "type": "birthday" }));
    assert_eq!(kind(Kind::Other("appointmentSchedule".to_owned()))["eventType"], "appointmentSchedule");
}

#[test]
fn an_edit_names_only_what_it_changes() {
    let edit = EventChanges { title: Some("Review".to_owned()), ..EventChanges::default() };
    assert_eq!(changes(&edit, None, false), json!({ "summary": "Review" }));

    let edit = EventChanges {
        time: Some(EventTime::day(date(2026, 12, 8))),
        color: Some(ColorChange::Calendar),
        conference: Some(ConferenceChange::Remove),
        availability: Some(Availability::Busy),
        visibility: Some(Visibility::Default),
        reminders: Some(Reminders::Own(Vec::new())),
        ..EventChanges::default()
    };
    assert_eq!(
        changes(&edit, None, false),
        json!({
            "start": { "date": "2026-12-08", "dateTime": null, "timeZone": null },
            "end": { "date": "2026-12-09", "dateTime": null, "timeZone": null },
            "endTimeUnspecified": false,
            "colorId": null,
            "conferenceData": null,
            "transparency": "opaque",
            "visibility": "default",
            "reminders": { "useDefault": false, "overrides": [] },
        })
    );

    let edit = EventChanges { reminders: Some(Reminders::CalendarDefault), ..EventChanges::default() };
    assert_eq!(
        changes(&edit, None, false),
        json!({ "reminders": { "useDefault": true, "overrides": null } }),
        "a patch merges into the reminders there: the event's own are to go"
    );
}

#[test]
fn an_edit_writes_the_guest_list_it_is_given_and_the_recurrence_of_a_series_only() {
    let edit = EventChanges {
        guests: Some(GuestChanges {
            added: vec![Attendee::new("anan@example.com")],
            removed: BTreeSet::new(),
            optional: BTreeMap::new(),
        }),
        guest_permissions: Some(GuestPermissions {
            can_modify: true,
            can_invite_others: false,
            can_see_other_guests: true,
        }),
        recurrence: Some(RecurrenceChange::Once),
        conference: Some(ConferenceChange::AddGoogleMeet { request_id: "req-2".to_owned() }),
        ..EventChanges::default()
    };
    let guests = [
        Attendee { response: Response::Accepted, ..Attendee::new("ploy@example.com") },
        Attendee::new("anan@example.com"),
    ];
    let body = changes(&edit, Some(&guests), false);
    assert_eq!(
        body["attendees"],
        json!([{ "email": "ploy@example.com", "responseStatus": "accepted" }, { "email": "anan@example.com", "responseStatus": "needsAction" }])
    );
    assert_eq!((&body["guestsCanModify"], &body["guestsCanInviteOthers"]), (&json!(true), &json!(false)));
    assert_eq!(body["recurrence"], json!([]));
    assert_eq!(body["conferenceData"]["createRequest"]["requestId"], "req-2");
    assert!(
        changes(&edit, Some(&guests), true).get("recurrence").is_none(),
        "an instance keeps its series' recurrence"
    );
}

#[test]
fn an_answer_is_the_calendars_guests_alone() {
    assert_eq!(
        response("me@gmail.com", Response::Declined, Some("Away")),
        json!({ "attendeesOmitted": true, "attendees": [{ "email": "me@gmail.com", "responseStatus": "declined", "comment": "Away" }] })
    );
    assert_eq!(response("me@gmail.com", Response::Accepted, None)["attendees"][0]["comment"], "");
}

#[test]
fn a_calendars_settings_in_the_list() {
    assert_eq!(calendar_change(&CalendarListChange::Selected(false)), json!({ "selected": false }));
    assert_eq!(
        calendar_change(&CalendarListChange::Color {
            background: "#16a765".to_owned(),
            foreground: "#000000".to_owned()
        }),
        json!({ "backgroundColor": "#16a765", "foregroundColor": "#000000" })
    );
    assert_eq!(
        calendar_change(&CalendarListChange::Name(Some("Team".to_owned()))),
        json!({ "summaryOverride": "Team" })
    );
    assert_eq!(calendar_change(&CalendarListChange::Name(None)), json!({ "summaryOverride": null }));
    assert_eq!(calendar_change(&CalendarListChange::Hidden(true)), json!({ "hidden": true, "selected": false }));
    assert_eq!(
        calendar_change(&CalendarListChange::DefaultReminders(vec![Reminder::popup(30)])),
        json!({ "defaultReminders": [{ "method": "popup", "minutes": 30 }] })
    );
}
