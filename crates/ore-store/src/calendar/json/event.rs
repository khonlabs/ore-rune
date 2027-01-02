//! An event row and its parts as JSON: when it happens, whether it repeats, its kind, its people,
//! its reminders, its video call and its files.

use ore_calendar::calendar::CalendarId;
use ore_calendar::event::{
    Attachment, Attendee, Conference, EntryPoint, Event, GuestPermissions, Kind, KindDetails, Person, Reminder,
    Reminders, Series, WorkPlace,
};
use ore_calendar::recurrence::Recurrence;
use ore_calendar::time::EventTime;
use serde_json::Value;

use super::{Fields, Object, day, day_of, instance, instance_of, moment, moment_of};
use crate::Error;

pub(in crate::calendar) fn event(event: &Event) -> Value {
    Object::new()
        .number("calendar", event.calendar.0)
        .text("remote", &event.remote)
        .some_text("uid", event.uid.as_deref())
        .some_text("etag", event.etag.as_deref())
        .tag("status", &event.status)
        .some("series", series(&event.series))
        .put("time", time(&event.time))
        .flag("end_unspecified", event.end_unspecified)
        .text("title", &event.title)
        .text("details", &event.details)
        .text("location", &event.location)
        .some_text("color", event.color.as_deref())
        .tag("availability", &event.availability)
        .tag("visibility", &event.visibility)
        .put("kind", kind(&event.kind))
        .some("organizer", event.organizer.as_ref().map(person))
        .some("creator", event.creator.as_ref().map(person))
        .list("attendees", &event.attendees, attendee)
        .flag("attendees_omitted", event.attendees_omitted)
        .put("guest_permissions", guest_permissions(event.guest_permissions))
        .flag("private_copy", event.private_copy)
        .flag("locked", event.locked)
        .put("reminders", reminders(&event.reminders))
        .some("conference", event.conference.as_deref().map(conference))
        .list("attachments", &event.attachments, attachment)
        .some_text("link", event.link.as_deref())
        .some("updated", event.updated.map(moment))
        .done()
}

pub(in crate::calendar) fn event_of(value: &Value) -> Result<Event, Error> {
    let fields = Fields::of(value, "calendar event")?;
    Ok(Event {
        calendar: CalendarId(fields.number("calendar")?),
        remote: fields.shared_text("remote")?,
        uid: fields.some_shared_text("uid")?,
        etag: fields.some_shared_text("etag")?,
        status: fields.tag("status")?,
        series: fields.some("series", series_of)?.unwrap_or(Series::Single),
        time: fields.required("time", time_of)?,
        end_unspecified: fields.flag("end_unspecified")?,
        title: fields.text("title")?,
        details: fields.text("details")?,
        location: fields.text("location")?,
        color: fields.some_shared_text("color")?,
        availability: fields.tag("availability")?,
        visibility: fields.tag("visibility")?,
        kind: fields.required("kind", kind_of)?,
        organizer: fields.some("organizer", person_of)?,
        creator: fields.some("creator", person_of)?,
        attendees: fields.list("attendees", attendee_of)?,
        attendees_omitted: fields.flag("attendees_omitted")?,
        guest_permissions: fields.required("guest_permissions", guest_permissions_of)?,
        private_copy: fields.flag("private_copy")?,
        locked: fields.flag("locked")?,
        reminders: fields.required("reminders", reminders_of)?,
        conference: fields.some("conference", conference_of)?.map(Box::new),
        attachments: fields.list("attachments", attachment_of)?,
        link: fields.some_shared_text("link")?,
        updated: fields.some("updated", moment_of)?,
    })
}

/// Whether the event repeats or is one instance of a series that does; none for a single event.
fn series(series: &Series) -> Option<Value> {
    match series {
        Series::Single => None,
        Series::Recurring(recurrence) => Some(Object::of_type("recurring").texts("lines", &recurrence.lines).done()),
        Series::Instance { series, start } => {
            Some(Object::of_type("instance").text("series", series).text("start", &instance(Some(*start))).done())
        }
    }
}

fn series_of(value: &Value) -> Result<Series, Error> {
    let fields = Fields::of(value, "series")?;
    match fields.kind()? {
        "recurring" => Ok(Series::Recurring(Recurrence { lines: fields.texts("lines")? })),
        "instance" => {
            let start = instance_of(&fields.text("start")?)?;
            let start = start.ok_or_else(|| Error::Corrupt("an instance of a series without its start".to_owned()))?;
            Ok(Series::Instance { series: fields.shared_text("series")?, start })
        }
        kind => Err(fields.unknown(kind)),
    }
}

pub(super) fn time(time: &EventTime) -> Value {
    match time {
        EventTime::AllDay { start, end } => {
            Object::of_type("all_day").put("start", day(*start)).put("end", day(*end)).done()
        }
        EventTime::Timed { start, end, zone, end_zone } => Object::of_type("timed")
            .put("start", moment(*start))
            .put("end", moment(*end))
            .some_text("zone", zone.as_deref())
            .some_text("end_zone", end_zone.as_deref())
            .done(),
    }
}

pub(super) fn time_of(value: &Value) -> Result<EventTime, Error> {
    let fields = Fields::of(value, "time of an event")?;
    match fields.kind()? {
        "all_day" => {
            Ok(EventTime::AllDay { start: fields.required("start", day_of)?, end: fields.required("end", day_of)? })
        }
        "timed" => Ok(EventTime::Timed {
            start: fields.required("start", moment_of)?,
            end: fields.required("end", moment_of)?,
            zone: fields.some_shared_text("zone")?,
            end_zone: fields.some_shared_text("end_zone")?,
        }),
        kind => Err(fields.unknown(kind)),
    }
}

fn kind(kind: &Kind) -> Value {
    match kind {
        Kind::Standard => Object::of_type("standard").done(),
        Kind::OutOfOffice(details) => kind_details(Object::of_type("out_of_office"), details),
        Kind::FocusTime(details) => kind_details(Object::of_type("focus_time"), details),
        Kind::WorkingLocation(place) => Object::of_type("working_location").put("place", work_place(place)).done(),
        Kind::Birthday => Object::of_type("birthday").done(),
        Kind::FromMail => Object::of_type("from_mail").done(),
        Kind::Other(name) => Object::of_type("other").text("name", name).done(),
    }
}

fn kind_details(object: Object, details: &KindDetails) -> Value {
    object
        .tag("auto_decline", &details.auto_decline)
        .some_text("decline_message", details.decline_message.as_deref())
        .some_tag("chat_status", details.chat_status.as_ref())
        .done()
}

fn kind_of(value: &Value) -> Result<Kind, Error> {
    let fields = Fields::of(value, "kind of event")?;
    let details = || -> Result<KindDetails, Error> {
        Ok(KindDetails {
            auto_decline: fields.tag("auto_decline")?,
            decline_message: fields.some_text("decline_message")?,
            chat_status: fields.some_tag("chat_status")?,
        })
    };
    match fields.kind()? {
        "standard" => Ok(Kind::Standard),
        "out_of_office" => Ok(Kind::OutOfOffice(details()?)),
        "focus_time" => Ok(Kind::FocusTime(details()?)),
        "working_location" => Ok(Kind::WorkingLocation(fields.required("place", work_place_of)?)),
        "birthday" => Ok(Kind::Birthday),
        "from_mail" => Ok(Kind::FromMail),
        "other" => Ok(Kind::Other(fields.text("name")?)),
        kind => Err(fields.unknown(kind)),
    }
}

fn work_place(place: &WorkPlace) -> Value {
    match place {
        WorkPlace::Home => Object::of_type("home").done(),
        WorkPlace::Office { label } => Object::of_type("office").some_text("label", label.as_deref()).done(),
        WorkPlace::Elsewhere { label } => Object::of_type("elsewhere").some_text("label", label.as_deref()).done(),
    }
}

fn work_place_of(value: &Value) -> Result<WorkPlace, Error> {
    let fields = Fields::of(value, "place of work")?;
    match fields.kind()? {
        "home" => Ok(WorkPlace::Home),
        "office" => Ok(WorkPlace::Office { label: fields.some_text("label")? }),
        "elsewhere" => Ok(WorkPlace::Elsewhere { label: fields.some_text("label")? }),
        kind => Err(fields.unknown(kind)),
    }
}

fn person(person: &Person) -> Value {
    Object::new()
        .some_text("email", person.email.as_deref())
        .some_text("name", person.name.as_deref())
        .flag("is_self", person.is_self)
        .done()
}

fn person_of(value: &Value) -> Result<Person, Error> {
    let fields = Fields::of(value, "person")?;
    Ok(Person {
        email: fields.some_shared_text("email")?,
        name: fields.some_shared_text("name")?,
        is_self: fields.flag("is_self")?,
    })
}

pub(super) fn attendee(attendee: &Attendee) -> Value {
    Object::new()
        .text("email", &attendee.email)
        .some_text("name", attendee.name.as_deref())
        .tag("response", &attendee.response)
        .flag("optional", attendee.optional)
        .flag("resource", attendee.resource)
        .flag("is_self", attendee.is_self)
        .flag("organizer", attendee.organizer)
        .some_text("comment", attendee.comment.as_deref())
        .number("additional_guests", attendee.additional_guests)
        .done()
}

pub(super) fn attendee_of(value: &Value) -> Result<Attendee, Error> {
    let fields = Fields::of(value, "guest")?;
    Ok(Attendee {
        email: fields.shared_text("email")?,
        name: fields.some_shared_text("name")?,
        response: fields.tag("response")?,
        optional: fields.flag("optional")?,
        resource: fields.flag("resource")?,
        is_self: fields.flag("is_self")?,
        organizer: fields.flag("organizer")?,
        comment: fields.some_text("comment")?,
        additional_guests: fields.number("additional_guests")?,
    })
}

/// What guests may do, each written: what a guest may do unless told isn't nothing.
pub(super) fn guest_permissions(permissions: GuestPermissions) -> Value {
    Object::new()
        .put("can_modify", permissions.can_modify)
        .put("can_invite_others", permissions.can_invite_others)
        .put("can_see_other_guests", permissions.can_see_other_guests)
        .done()
}

pub(super) fn guest_permissions_of(value: &Value) -> Result<GuestPermissions, Error> {
    let fields = Fields::of(value, "guests’ permissions")?;
    Ok(GuestPermissions {
        can_modify: fields.flag("can_modify")?,
        can_invite_others: fields.flag("can_invite_others")?,
        can_see_other_guests: fields.flag("can_see_other_guests")?,
    })
}

pub(super) fn reminders(reminders: &Reminders) -> Value {
    match reminders {
        Reminders::CalendarDefault => Object::of_type("calendar_default").done(),
        Reminders::Own(own) => Object::of_type("own").list("reminders", own, reminder).done(),
    }
}

pub(super) fn reminders_of(value: &Value) -> Result<Reminders, Error> {
    let fields = Fields::of(value, "event’s reminders")?;
    match fields.kind()? {
        "calendar_default" => Ok(Reminders::CalendarDefault),
        "own" => Ok(Reminders::Own(fields.list("reminders", reminder_of)?)),
        kind => Err(fields.unknown(kind)),
    }
}

pub(super) fn reminder(reminder: &Reminder) -> Value {
    Object::new().tag("method", &reminder.method).number("minutes", reminder.minutes).done()
}

pub(super) fn reminder_of(value: &Value) -> Result<Reminder, Error> {
    let fields = Fields::of(value, "reminder")?;
    Ok(Reminder { method: fields.tag("method")?, minutes: fields.number("minutes")? })
}

fn conference(conference: &Conference) -> Value {
    Object::new()
        .some_text("solution_name", conference.solution_name.as_deref())
        .some_text("solution_type", conference.solution_type.as_deref())
        .some_text("icon", conference.icon.as_deref())
        .some_text("conference_id", conference.conference_id.as_deref())
        .some_tag("status", conference.status.as_ref())
        .list("entry_points", &conference.entry_points, entry_point)
        .some_text("notes", conference.notes.as_deref())
        .some_text("request_id", conference.request_id.as_deref())
        .done()
}

fn conference_of(value: &Value) -> Result<Conference, Error> {
    let fields = Fields::of(value, "video call")?;
    Ok(Conference {
        solution_name: fields.some_shared_text("solution_name")?,
        solution_type: fields.some_shared_text("solution_type")?,
        icon: fields.some_shared_text("icon")?,
        conference_id: fields.some_text("conference_id")?,
        status: fields.some_tag("status")?,
        entry_points: fields.list("entry_points", entry_point_of)?,
        notes: fields.some_text("notes")?,
        request_id: fields.some_text("request_id")?,
    })
}

fn entry_point(entry: &EntryPoint) -> Value {
    Object::new()
        .tag("kind", &entry.kind)
        .text("uri", &entry.uri)
        .some_text("label", entry.label.as_deref())
        .some_text("code", entry.code.as_deref())
        .done()
}

fn entry_point_of(value: &Value) -> Result<EntryPoint, Error> {
    let fields = Fields::of(value, "way into a video call")?;
    Ok(EntryPoint {
        kind: fields.tag("kind")?,
        uri: fields.text("uri")?,
        label: fields.some_text("label")?,
        code: fields.some_text("code")?,
    })
}

fn attachment(attachment: &Attachment) -> Value {
    Object::new()
        .text("title", &attachment.title)
        .text("link", &attachment.link)
        .some_text("mime_type", attachment.mime_type.as_deref())
        .some_text("icon", attachment.icon.as_deref())
        .done()
}

fn attachment_of(value: &Value) -> Result<Attachment, Error> {
    let fields = Fields::of(value, "attached file")?;
    Ok(Attachment {
        title: fields.text("title")?,
        link: fields.text("link")?,
        mime_type: fields.some_text("mime_type")?,
        icon: fields.some_text("icon")?,
    })
}
