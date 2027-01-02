//! A calendar, an account's colours and a change on its way to a calendar's service, as JSON.

use std::collections::BTreeMap;

use ore_calendar::calendar::{Calendar, CalendarId, Palette, Swatch};
use ore_calendar::change::{
    CalendarListChange, ColorChange, ConferenceChange, EventChanges, GuestChanges, RecurrenceChange,
};
use ore_calendar::recurrence::Recurrence;
use ore_calendar::request::Work;
use ore_core::AccountId;
use serde_json::{Map, Value};

use super::event::{
    attendee, attendee_of, guest_permissions, guest_permissions_of, reminder, reminder_of, reminders, reminders_of,
    time, time_of,
};
use super::{Fields, Object, event, event_id, event_id_of, event_of, instance, instance_of};
use crate::Error;

/// A calendar but its id and account, which are columns of their own.
pub(in crate::calendar) fn calendar(calendar: &Calendar) -> Value {
    Object::new()
        .text("remote", &calendar.remote)
        .text("summary", &calendar.summary)
        .some_text("summary_override", calendar.summary_override.as_deref())
        .some_text("details", calendar.details.as_deref())
        .some_text("zone", calendar.zone.as_deref())
        .some_text("background", calendar.background.as_deref())
        .some_text("foreground", calendar.foreground.as_deref())
        .tag("access", &calendar.access)
        .flag("primary", calendar.primary)
        .flag("selected", calendar.selected)
        .flag("hidden", calendar.hidden)
        .list("default_reminders", &calendar.default_reminders, reminder)
        .texts("conference_types", &calendar.conference_types)
        .done()
}

/// The calendar [`calendar`] wrote, as `id` of `account`.
pub(in crate::calendar) fn calendar_of(value: &Value, id: CalendarId, account: AccountId) -> Result<Calendar, Error> {
    let fields = Fields::of(value, "calendar")?;
    Ok(Calendar {
        id,
        account,
        remote: fields.text("remote")?,
        summary: fields.text("summary")?,
        summary_override: fields.some_text("summary_override")?,
        details: fields.some_text("details")?,
        zone: fields.some_text("zone")?,
        background: fields.some_text("background")?,
        foreground: fields.some_text("foreground")?,
        access: fields.tag("access")?,
        primary: fields.flag("primary")?,
        selected: fields.flag("selected")?,
        hidden: fields.flag("hidden")?,
        default_reminders: fields.list("default_reminders", reminder_of)?,
        conference_types: fields.texts("conference_types")?,
    })
}

pub(in crate::calendar) fn palette(palette: &Palette) -> Value {
    Object::new().put("events", swatches(&palette.events)).put("calendars", swatches(&palette.calendars)).done()
}

pub(in crate::calendar) fn palette_of(value: &Value) -> Result<Palette, Error> {
    let fields = Fields::of(value, "palette")?;
    Ok(Palette {
        events: fields.some("events", swatches_of)?.unwrap_or_default(),
        calendars: fields.some("calendars", swatches_of)?.unwrap_or_default(),
    })
}

/// Colours by their ids, as an object.
fn swatches(swatches: &BTreeMap<String, Swatch>) -> Value {
    let swatches = swatches.iter().map(|(id, swatch)| {
        let swatch = Object::new().text("background", &swatch.background).text("foreground", &swatch.foreground);
        (id.clone(), swatch.done())
    });
    Value::Object(swatches.collect::<Map<String, Value>>())
}

fn swatches_of(value: &Value) -> Result<BTreeMap<String, Swatch>, Error> {
    let swatches =
        value.as_object().ok_or_else(|| Error::Corrupt("a palette’s colours that can’t be read".to_owned()))?;
    let swatch = |value: &Value| -> Result<Swatch, Error> {
        let fields = Fields::of(value, "colour")?;
        Ok(Swatch { background: fields.text("background")?, foreground: fields.text("foreground")? })
    };
    swatches.iter().map(|(id, value)| Ok((id.clone(), swatch(value)?))).collect()
}

pub(in crate::calendar) fn work(work: &Work) -> Value {
    match work {
        Work::Create(created) => Object::of_type("create").put("event", event(created)),
        Work::Update { target, changes } => {
            Object::of_type("update").put("target", event_id(target)).put("changes", event_changes(changes))
        }
        Work::Delete { target } => Object::of_type("delete").put("target", event_id(target)),
        Work::Respond { target, response, comment } => Object::of_type("respond")
            .put("target", event_id(target))
            .tag("response", response)
            .some_text("comment", comment.as_deref()),
        Work::Move { event, to } => Object::of_type("move").put("event", event_id(event)).number("to", to.0),
        Work::Split { series, at, following } => Object::of_type("split")
            .put("series", event_id(series))
            .text("at", &instance(Some(*at)))
            .some("following", following.as_ref().map(event)),
        Work::Restore(restored) => Object::of_type("restore").put("event", event(restored)),
        Work::ChangeCalendar { calendar, change } => {
            Object::of_type("change_calendar").number("calendar", calendar.0).put("change", list_change(change))
        }
        Work::Unsubscribe { calendar } => Object::of_type("unsubscribe").number("calendar", calendar.0),
    }
    .done()
}

pub(in crate::calendar) fn work_of(value: &Value) -> Result<Work, Error> {
    let fields = Fields::of(value, "change to a calendar")?;
    match fields.kind()? {
        "create" => Ok(Work::Create(fields.required("event", event_of)?)),
        "update" => Ok(Work::Update {
            target: fields.required("target", event_id_of)?,
            changes: fields.required("changes", event_changes_of)?,
        }),
        "delete" => Ok(Work::Delete { target: fields.required("target", event_id_of)? }),
        "respond" => Ok(Work::Respond {
            target: fields.required("target", event_id_of)?,
            response: fields.tag("response")?,
            comment: fields.some_text("comment")?,
        }),
        "move" => {
            Ok(Work::Move { event: fields.required("event", event_id_of)?, to: CalendarId(fields.number("to")?) })
        }
        "split" => {
            let at = instance_of(&fields.text("at")?)?;
            let at = at.ok_or_else(|| Error::Corrupt("a split of a series without where".to_owned()))?;
            Ok(Work::Split {
                series: fields.required("series", event_id_of)?,
                at,
                following: fields.some("following", event_of)?,
            })
        }
        "restore" => Ok(Work::Restore(fields.required("event", event_of)?)),
        "change_calendar" => Ok(Work::ChangeCalendar {
            calendar: CalendarId(fields.number("calendar")?),
            change: fields.required("change", list_change_of)?,
        }),
        "unsubscribe" => Ok(Work::Unsubscribe { calendar: CalendarId(fields.number("calendar")?) }),
        kind => Err(fields.unknown(kind)),
    }
}

/// The fields an edit names; a field it leaves alone is left out.
fn event_changes(changes: &EventChanges) -> Value {
    Object::new()
        .some_text("title", changes.title.as_deref())
        .some_text("details", changes.details.as_deref())
        .some_text("location", changes.location.as_deref())
        .some("time", changes.time.as_ref().map(time))
        .some_tag("availability", changes.availability.as_ref())
        .some_tag("visibility", changes.visibility.as_ref())
        .some("color", changes.color.as_ref().map(color_change))
        .some("reminders", changes.reminders.as_ref().map(reminders))
        .some("conference", changes.conference.as_ref().map(conference_change))
        .some("guests", changes.guests.as_ref().map(guest_changes))
        .some("guest_permissions", changes.guest_permissions.map(guest_permissions))
        .some("recurrence", changes.recurrence.as_ref().map(recurrence_change))
        .done()
}

fn event_changes_of(value: &Value) -> Result<EventChanges, Error> {
    let fields = Fields::of(value, "edit to an event")?;
    Ok(EventChanges {
        title: fields.some_text("title")?,
        details: fields.some_text("details")?,
        location: fields.some_text("location")?,
        time: fields.some("time", time_of)?,
        availability: fields.some_tag("availability")?,
        visibility: fields.some_tag("visibility")?,
        color: fields.some("color", color_change_of)?,
        reminders: fields.some("reminders", reminders_of)?,
        conference: fields.some("conference", conference_change_of)?,
        guests: fields.some("guests", guest_changes_of)?,
        guest_permissions: fields.some("guest_permissions", guest_permissions_of)?,
        recurrence: fields.some("recurrence", recurrence_change_of)?,
    })
}

fn color_change(change: &ColorChange) -> Value {
    match change {
        ColorChange::Calendar => Object::of_type("calendar").done(),
        ColorChange::Palette(id) => Object::of_type("palette").text("id", id).done(),
    }
}

fn color_change_of(value: &Value) -> Result<ColorChange, Error> {
    let fields = Fields::of(value, "change of colour")?;
    match fields.kind()? {
        "calendar" => Ok(ColorChange::Calendar),
        "palette" => Ok(ColorChange::Palette(fields.shared_text("id")?)),
        kind => Err(fields.unknown(kind)),
    }
}

fn conference_change(change: &ConferenceChange) -> Value {
    match change {
        ConferenceChange::AddGoogleMeet { request_id } => {
            Object::of_type("add_google_meet").text("request_id", request_id).done()
        }
        ConferenceChange::Remove => Object::of_type("remove").done(),
    }
}

fn conference_change_of(value: &Value) -> Result<ConferenceChange, Error> {
    let fields = Fields::of(value, "change to a video call")?;
    match fields.kind()? {
        "add_google_meet" => Ok(ConferenceChange::AddGoogleMeet { request_id: fields.text("request_id")? }),
        "remove" => Ok(ConferenceChange::Remove),
        kind => Err(fields.unknown(kind)),
    }
}

/// Guests added and taken off, and who of those staying is made optional or not: each of those
/// written, as being made required isn't nothing.
fn guest_changes(changes: &GuestChanges) -> Value {
    let optional = changes.optional.iter().map(|(email, optional)| (email.clone(), Value::from(*optional)));
    Object::new()
        .list("added", &changes.added, attendee)
        .texts("removed", &changes.removed)
        .put("optional", Value::Object(optional.collect::<Map<String, Value>>()))
        .done()
}

fn guest_changes_of(value: &Value) -> Result<GuestChanges, Error> {
    let fields = Fields::of(value, "change to guests")?;
    let optional = fields.some("optional", |value| {
        let wrong = || Error::Corrupt("guests made optional that can’t be read".to_owned());
        let optional = value.as_object().ok_or_else(wrong)?;
        optional.iter().map(|(email, optional)| Ok((email.clone(), optional.as_bool().ok_or_else(wrong)?))).collect()
    })?;
    Ok(GuestChanges {
        added: fields.list("added", attendee_of)?,
        removed: fields.texts("removed")?.into_iter().collect(),
        optional: optional.unwrap_or_default(),
    })
}

fn recurrence_change(change: &RecurrenceChange) -> Value {
    match change {
        RecurrenceChange::Repeats(recurrence) => Object::of_type("repeats").texts("lines", &recurrence.lines).done(),
        RecurrenceChange::Once => Object::of_type("once").done(),
    }
}

fn recurrence_change_of(value: &Value) -> Result<RecurrenceChange, Error> {
    let fields = Fields::of(value, "change to how an event repeats")?;
    match fields.kind()? {
        "repeats" => Ok(RecurrenceChange::Repeats(Recurrence { lines: fields.texts("lines")? })),
        "once" => Ok(RecurrenceChange::Once),
        kind => Err(fields.unknown(kind)),
    }
}

fn list_change(change: &CalendarListChange) -> Value {
    match change {
        CalendarListChange::Selected(selected) => Object::of_type("selected").flag("on", *selected),
        CalendarListChange::Color { background, foreground } => {
            Object::of_type("color").text("background", background).text("foreground", foreground)
        }
        CalendarListChange::Name(name) => Object::of_type("name").some_text("name", name.as_deref()),
        CalendarListChange::Hidden(hidden) => Object::of_type("hidden").flag("on", *hidden),
        CalendarListChange::DefaultReminders(reminders) => {
            Object::of_type("default_reminders").list("reminders", reminders, reminder)
        }
    }
    .done()
}

fn list_change_of(value: &Value) -> Result<CalendarListChange, Error> {
    let fields = Fields::of(value, "change to a calendar in a list")?;
    match fields.kind()? {
        "selected" => Ok(CalendarListChange::Selected(fields.flag("on")?)),
        "color" => Ok(CalendarListChange::Color {
            background: fields.text("background")?,
            foreground: fields.text("foreground")?,
        }),
        "name" => Ok(CalendarListChange::Name(fields.some_text("name")?)),
        "hidden" => Ok(CalendarListChange::Hidden(fields.flag("on")?)),
        "default_reminders" => Ok(CalendarListChange::DefaultReminders(fields.list("reminders", reminder_of)?)),
        kind => Err(fields.unknown(kind)),
    }
}
