//! What Ore writes to Google Calendar: a whole event to make, the fields an edit changes, an answer
//! to an invitation, a calendar's settings in the account's list, a calendar to add to it, a
//! question of when people are busy. An edit is a patch: it names only what it changes, and `null`
//! takes a field back to its default (an event's colour back to its calendar's, a call off it).
//! Times are written as moments with the zone they were written in, and a time that changes kind
//! clears the other kind's field.

use ore_calendar::change::{CalendarListChange, ColorChange, ConferenceChange, EventChanges, RecurrenceChange};
use ore_calendar::event::{
    Attachment, AutoDecline, Availability, ChatStatus, Conference, ConferenceStatus, GuestPermissions, Kind,
    KindDetails, Reminder, ReminderMethod, Reminders, Visibility, WorkPlace,
};
use ore_calendar::{Attendee, Event, EventTime, Response, Series, Status, Window};
use serde_json::{Map, Value, json};

/// The whole of `event`, for Google Calendar to make it under Ore's id for it. Who organizes it
/// is the calendar it is made on; its UID, Google Calendar's to give.
pub(super) fn event(event: &Event) -> Value {
    let mut body = whole(event);
    body["id"] = event.remote.clone().into();
    body
}

/// Everything of `event` but the id it goes by.
fn whole(event: &Event) -> Value {
    let mut body = Map::new();
    body.insert("status".to_owned(), standing(event.status).into());
    put_text(&mut body, "summary", &event.title);
    put_text(&mut body, "description", &event.details);
    put_text(&mut body, "location", &event.location);
    put_time(&mut body, &event.time);
    if let Series::Recurring(recurrence) = &event.series {
        body.insert("recurrence".to_owned(), recurrence.lines.clone().into());
    }
    if let Some(color) = &event.color {
        body.insert("colorId".to_owned(), color.clone().into());
    }
    body.insert("transparency".to_owned(), transparency(event.availability).into());
    body.insert("visibility".to_owned(), visibility(event.visibility).into());
    if !event.attendees.is_empty() {
        body.insert("attendees".to_owned(), attendees(&event.attendees));
    }
    put_guest_permissions(&mut body, event.guest_permissions);
    body.insert("reminders".to_owned(), reminders(&event.reminders));
    if let Some(request) = event.conference.as_ref().and_then(asked_for) {
        body.insert("conferenceData".to_owned(), request);
    }
    if !event.attachments.is_empty() {
        body.insert("attachments".to_owned(), event.attachments.iter().map(attachment).collect());
    }
    put_kind(&mut body, &event.kind);
    Value::Object(body)
}

/// The fields `changes` changes, the guest list as `guests` when it changes: Google Calendar keeps
/// a list whole, so the caller makes the change over the list it holds now. `instance` says the
/// edit is to an instance of a series, which keeps its series' recurrence.
pub(super) fn changes(changes: &EventChanges, guests: Option<&[Attendee]>, instance: bool) -> Value {
    let mut body = Map::new();
    if let Some(title) = &changes.title {
        body.insert("summary".to_owned(), title.clone().into());
    }
    if let Some(details) = &changes.details {
        body.insert("description".to_owned(), details.clone().into());
    }
    if let Some(location) = &changes.location {
        body.insert("location".to_owned(), location.clone().into());
    }
    if let Some(time) = &changes.time {
        put_time(&mut body, time);
        body.insert("endTimeUnspecified".to_owned(), false.into());
    }
    if let Some(availability) = changes.availability {
        body.insert("transparency".to_owned(), transparency(availability).into());
    }
    if let Some(visibility) = changes.visibility {
        body.insert("visibility".to_owned(), self::visibility(visibility).into());
    }
    if let Some(color) = &changes.color {
        let color = match color {
            ColorChange::Calendar => Value::Null,
            ColorChange::Palette(id) => id.clone().into(),
        };
        body.insert("colorId".to_owned(), color);
    }
    if let Some(reminders) = &changes.reminders {
        body.insert("reminders".to_owned(), self::reminders(reminders));
    }
    if let Some(conference) = &changes.conference {
        let data = match conference {
            ConferenceChange::AddGoogleMeet { request_id } => google_meet(request_id),
            ConferenceChange::Remove => Value::Null,
        };
        body.insert("conferenceData".to_owned(), data);
    }
    if let Some(guests) = guests {
        body.insert("attendees".to_owned(), attendees(guests));
    }
    if let Some(permissions) = changes.guest_permissions {
        put_guest_permissions(&mut body, permissions);
    }
    if let Some(recurrence) = changes.recurrence.as_ref().filter(|_| !instance) {
        let lines = match recurrence {
            RecurrenceChange::Repeats(recurrence) => recurrence.lines.clone(),
            RecurrenceChange::Once => Vec::new(),
        };
        body.insert("recurrence".to_owned(), lines.into());
    }
    Value::Object(body)
}

/// The calendar's answer to an invitation, as the guest at `email`: Google Calendar takes it as
/// that guest's alone, the rest of the guest list left as it is.
pub(super) fn response(email: &str, response: Response, comment: Option<&str>) -> Value {
    json!({
        "attendeesOmitted": true,
        "attendees": [{ "email": email, "responseStatus": response_status(response), "comment": comment.unwrap_or_default() }],
    })
}

/// A series' recurrence, ending where a split ends it.
pub(super) fn recurrence(lines: &[String]) -> Value {
    json!({ "recurrence": lines })
}

/// `event`, deleted, put back as it was. Google Calendar keeps all of an event deleted, with what
/// was changed elsewhere before it was, so that needs only its status; of an instance of a series it
/// keeps no more than where its series put it.
pub(super) fn restored(event: &Event) -> Value {
    match event.series {
        Series::Instance { .. } => whole(event),
        Series::Single | Series::Recurring(_) => json!({ "status": standing(event.status) }),
    }
}

/// A change to how a calendar shows in the account's list. Colours are written as themselves, which
/// Google Calendar takes only when asked to read them so (`colorRgbFormat`).
pub(super) fn calendar_change(change: &CalendarListChange) -> Value {
    match change {
        CalendarListChange::Selected(selected) => json!({ "selected": selected }),
        CalendarListChange::Color { background, foreground } => {
            json!({ "backgroundColor": background, "foregroundColor": foreground })
        }
        CalendarListChange::Name(name) => json!({ "summaryOverride": name }),
        CalendarListChange::Hidden(hidden) => json!({ "hidden": hidden, "selected": !hidden }),
        CalendarListChange::DefaultReminders(reminders) => {
            json!({ "defaultReminders": reminders.iter().map(reminder).collect::<Vec<_>>() })
        }
    }
}

/// The calendar `id`, to put on the account's list. It shows there with its events, as the person
/// adding it expects: Google Calendar would add it with them hidden.
pub(super) fn subscription(id: &str) -> Value {
    let mut body = shown();
    body["id"] = id.into();
    body
}

/// Asking when the calendars of `people` are busy over `window`.
pub(super) fn free_busy(people: &[String], window: Window) -> Value {
    let items: Vec<Value> = people.iter().map(|id| json!({ "id": id })).collect();
    json!({ "timeMin": window.start.to_string(), "timeMax": window.end.to_string(), "items": items })
}

/// A calendar shown in the account's list, with its events.
pub(super) fn shown() -> Value {
    json!({ "selected": true, "hidden": false })
}

fn put_text(body: &mut Map<String, Value>, name: &str, text: &str) {
    if !text.is_empty() {
        body.insert(name.to_owned(), text.into());
    }
}

/// `time` as `start` and `end`: dates for whole days, else moments with their zones.
fn put_time(body: &mut Map<String, Value>, time: &EventTime) {
    let (start, end) = match time {
        EventTime::AllDay { start, end } => (day(*start), day(*end)),
        EventTime::Timed { start, end, zone, end_zone } => {
            (moment(*start, zone.as_deref()), moment(*end, end_zone.as_deref().or(zone.as_deref())))
        }
    };
    body.insert("start".to_owned(), start);
    body.insert("end".to_owned(), end);
}

fn day(day: jiff::civil::Date) -> Value {
    json!({ "date": day.to_string(), "dateTime": null, "timeZone": null })
}

/// A moment, with the zone a series repeats in when there is one: without, Google Calendar keeps
/// the zone it has.
fn moment(at: jiff::Timestamp, zone: Option<&str>) -> Value {
    let mut moment = json!({ "date": null, "dateTime": at.to_string() });
    if let Some(zone) = zone {
        moment["timeZone"] = zone.into();
    }
    moment
}

/// The status of an event that is on: deleting one is asked for in its own way.
fn standing(status: Status) -> &'static str {
    match status {
        Status::Tentative => "tentative",
        Status::Confirmed | Status::Cancelled => "confirmed",
    }
}

fn transparency(availability: Availability) -> &'static str {
    match availability {
        Availability::Busy => "opaque",
        Availability::Free => "transparent",
    }
}

fn visibility(visibility: Visibility) -> &'static str {
    match visibility {
        Visibility::Default => "default",
        Visibility::Public => "public",
        Visibility::Private => "private",
        Visibility::Confidential => "confidential",
    }
}

fn response_status(response: Response) -> &'static str {
    match response {
        Response::NeedsAction => "needsAction",
        Response::Accepted => "accepted",
        Response::Tentative => "tentative",
        Response::Declined => "declined",
    }
}

fn attendees(guests: &[Attendee]) -> Value {
    guests
        .iter()
        .map(|guest| {
            let mut written = json!({ "email": guest.email, "responseStatus": response_status(guest.response) });
            if let Some(name) = &guest.name {
                written["displayName"] = name.clone().into();
            }
            if guest.optional {
                written["optional"] = true.into();
            }
            if guest.resource {
                written["resource"] = true.into();
            }
            if let Some(comment) = &guest.comment {
                written["comment"] = comment.clone().into();
            }
            if guest.additional_guests > 0 {
                written["additionalGuests"] = guest.additional_guests.into();
            }
            written
        })
        .collect()
}

fn put_guest_permissions(body: &mut Map<String, Value>, permissions: GuestPermissions) {
    body.insert("guestsCanModify".to_owned(), permissions.can_modify.into());
    body.insert("guestsCanInviteOthers".to_owned(), permissions.can_invite_others.into());
    body.insert("guestsCanSeeOtherGuests".to_owned(), permissions.can_see_other_guests.into());
}

/// The calendar's own reminders take the event's away: Google Calendar takes one or the other.
fn reminders(reminders: &Reminders) -> Value {
    match reminders {
        Reminders::CalendarDefault => json!({ "useDefault": true, "overrides": null }),
        Reminders::Own(own) => {
            json!({ "useDefault": false, "overrides": own.iter().map(reminder).collect::<Vec<_>>() })
        }
    }
}

fn reminder(reminder: &Reminder) -> Value {
    let method = match reminder.method {
        ReminderMethod::Popup => "popup",
        ReminderMethod::Email => "email",
    };
    json!({ "method": method, "minutes": reminder.minutes })
}

/// The call an event made here asks for: a Google Meet call not made yet. A call the event carries
/// from elsewhere is the calendar's to keep, not Ore's to ask for again.
fn asked_for(conference: &Conference) -> Option<Value> {
    let asked = conference.status == Some(ConferenceStatus::Pending)
        && conference.solution_type.as_deref() == Some(Conference::GOOGLE_MEET);
    conference.request_id.as_deref().filter(|_| asked).map(google_meet)
}

/// A Google Meet call asked for under `request_id`: asked again, the same call.
fn google_meet(request_id: &str) -> Value {
    json!({ "createRequest": { "requestId": request_id, "conferenceSolutionKey": { "type": Conference::GOOGLE_MEET } } })
}

fn attachment(file: &Attachment) -> Value {
    let mut written = json!({ "fileUrl": file.link, "title": file.title });
    if let Some(mime_type) = &file.mime_type {
        written["mimeType"] = mime_type.clone().into();
    }
    if let Some(icon) = &file.icon {
        written["iconLink"] = icon.clone().into();
    }
    written
}

/// What kind of event it is, with what that kind does. A working location is shown to anyone and
/// takes no time, as Google Calendar asks of one.
fn put_kind(body: &mut Map<String, Value>, kind: &Kind) {
    let (properties, written) = match kind {
        Kind::Standard => return,
        Kind::OutOfOffice(details) => ("outOfOfficeProperties", declining(details, false)),
        Kind::FocusTime(details) => ("focusTimeProperties", declining(details, true)),
        Kind::WorkingLocation(place) => {
            body.insert("visibility".to_owned(), "public".into());
            body.insert("transparency".to_owned(), "transparent".into());
            ("workingLocationProperties", working_location(place))
        }
        Kind::Birthday => ("birthdayProperties", json!({ "type": "birthday" })),
        Kind::FromMail | Kind::Other(_) => {
            body.insert("eventType".to_owned(), kind.name().into());
            return;
        }
    };
    body.insert("eventType".to_owned(), kind.name().into());
    body.insert(properties.to_owned(), written);
}

fn declining(details: &KindDetails, focus: bool) -> Value {
    let mode = match details.auto_decline {
        AutoDecline::None => "declineNone",
        AutoDecline::All => "declineAllConflictingInvitations",
        AutoDecline::NewOnly => "declineOnlyNewConflictingInvitations",
    };
    let mut written = json!({ "autoDeclineMode": mode });
    if let Some(message) = &details.decline_message {
        written["declineMessage"] = message.clone().into();
    }
    if let Some(status) = details.chat_status.filter(|_| focus) {
        written["chatStatus"] = match status {
            ChatStatus::Available => "available",
            ChatStatus::DoNotDisturb => "doNotDisturb",
        }
        .into();
    }
    written
}

fn working_location(place: &WorkPlace) -> Value {
    match place {
        WorkPlace::Home => json!({ "type": "homeOffice", "homeOffice": {} }),
        WorkPlace::Office { label } => json!({ "type": "officeLocation", "officeLocation": { "label": label } }),
        WorkPlace::Elsewhere { label } => json!({ "type": "customLocation", "customLocation": { "label": label } }),
    }
}

#[cfg(test)]
mod tests;
