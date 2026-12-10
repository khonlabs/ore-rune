//! Calendar records as JSON ([`crate::json`]): the parts of a calendar, an event or a change on
//! its way that the database never looks into, and the kinds they are tagged by.

use jiff::civil::Date;
use ore_calendar::calendar::{AccessRole, CalendarId};
use ore_calendar::event::{
    AutoDecline, Availability, ChatStatus, ConferenceStatus, EntryKind, EventId, ReminderMethod, Response, Status,
    Visibility,
};
use ore_calendar::time::InstanceStart;
use serde_json::Value;

use crate::Error;
use crate::codec::Tagged;

mod event;
mod work;

#[cfg(test)]
mod tests;

pub(super) use crate::json::{Fields, Object, moment, moment_of, parse, text};
pub(super) use event::{event, event_of};
pub(super) use work::{calendar, calendar_of, palette, palette_of, work, work_of};

/// A day as ISO 8601 text.
pub(super) fn day(day: Date) -> Value {
    Value::from(day.to_string())
}

pub(super) fn day_of(value: &Value) -> Result<Date, Error> {
    let read = value.as_str().and_then(|text| text.parse().ok());
    read.ok_or_else(|| Error::Corrupt(format!("a day {value}")))
}

/// What a text naming where an instance begins starts with, before its day.
const DAY: &str = "day:";
/// What a text naming where an instance begins starts with, before its moment.
const AT: &str = "at:";

/// Where an instance of a series begins as text, in an event row's key and in JSON: `day:` and
/// its day, or `at:` and its moment; empty for no instance.
pub(crate) fn instance(start: Option<InstanceStart>) -> String {
    match start {
        None => String::new(),
        Some(InstanceStart::Day(day)) => format!("{DAY}{day}"),
        Some(InstanceStart::At(at)) => format!("{AT}{at}"),
    }
}

/// An instance's start [`instance`] wrote, read back.
pub(crate) fn instance_of(text: &str) -> Result<Option<InstanceStart>, Error> {
    if text.is_empty() {
        return Ok(None);
    }
    let read = if let Some(day) = text.strip_prefix(DAY) {
        day.parse().ok().map(InstanceStart::Day)
    } else if let Some(at) = text.strip_prefix(AT) {
        at.parse().ok().map(InstanceStart::At)
    } else {
        None
    };
    read.map(Some).ok_or_else(|| Error::Corrupt(format!("an instance of a series starting “{text}”")))
}

/// An event's id: its calendar's, its service's for it, and where it begins when it is one
/// instance of a series.
pub(super) fn event_id(id: &EventId) -> Value {
    Object::new()
        .number("calendar", id.calendar.0)
        .text("event", &id.event)
        .text("instance", &instance(id.instance))
        .done()
}

pub(super) fn event_id_of(value: &Value) -> Result<EventId, Error> {
    let fields = Fields::of(value, "calendar event id")?;
    Ok(EventId {
        calendar: CalendarId(fields.number("calendar")?),
        event: fields.text("event")?,
        instance: instance_of(&fields.text("instance")?)?,
    })
}

/// Tags for kinds that carry nothing more. Each kind's tags are matched in full, so a kind added
/// to the domain doesn't compile until it has one.
macro_rules! tags {
    ($kind:literal, $type:ty { $($variant:ident => $tag:literal),+ $(,)? }) => {
        impl Tagged for $type {
            const KIND: &'static str = $kind;

            fn tag(&self) -> &'static str {
                match self {
                    $(Self::$variant => $tag,)+
                }
            }

            fn from_tag(tag: &str) -> Option<Self> {
                Some(match tag {
                    $($tag => Self::$variant,)+
                    _ => return None,
                })
            }
        }
    };
}

tags!("event status", Status { Confirmed => "confirmed", Tentative => "tentative", Cancelled => "cancelled" });
tags!("availability", Availability { Busy => "busy", Free => "free" });
tags!("visibility", Visibility {
    Default => "default",
    Public => "public",
    Private => "private",
    Confidential => "confidential",
});
tags!("response", Response {
    NeedsAction => "needs_action",
    Accepted => "accepted",
    Tentative => "tentative",
    Declined => "declined",
});
tags!("reminder method", ReminderMethod { Popup => "popup", Email => "email" });
tags!("video call status", ConferenceStatus { Pending => "pending", Made => "made", Failed => "failed" });
tags!("way into a video call", EntryKind { Video => "video", Phone => "phone", Sip => "sip", More => "more" });
tags!("auto-decline", AutoDecline { None => "none", All => "all", NewOnly => "new_only" });
tags!("chat status", ChatStatus { Available => "available", DoNotDisturb => "do_not_disturb" });
tags!("calendar access", AccessRole {
    None => "none",
    FreeBusyReader => "free_busy_reader",
    Reader => "reader",
    WriterWithoutPrivate => "writer_without_private",
    Writer => "writer",
    Owner => "owner",
});
