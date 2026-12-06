//! Calendar records as JSON, each in one column: the parts of a calendar, an event or a change on
//! its way that the database never looks into. Written and read by hand, field by field, so the
//! file's shape is fixed here rather than by how the domain's types are laid out: a field renamed
//! in the code still reads what was written before.
//!
//! A field at its zero value (none, false, 0, an empty text or list) is left out, and a field left
//! out reads as that zero value: a record stays small, and a field added later reads from what was
//! written before it without a migration. A kind is a fixed tag ([`Tagged`]), always written; a
//! kind carrying more is an object that names its kind in `type`. What no Ore writes, a tag or a
//! shape, is [`Error::Corrupt`], never a guess.

use jiff::Timestamp;
use jiff::civil::Date;
use ore_calendar::calendar::{AccessRole, CalendarId};
use ore_calendar::event::{
    AutoDecline, Availability, ChatStatus, ConferenceStatus, EntryKind, EventId, ReminderMethod, Response, Status,
    Visibility,
};
use ore_calendar::time::InstanceStart;
use serde_json::{Map, Value};

use crate::Error;
use crate::codec::{Tagged, tagged};

mod event;
mod work;

#[cfg(test)]
mod tests;

pub(super) use event::{event, event_of};
pub(super) use work::{calendar, calendar_of, palette, palette_of, work, work_of};

/// `value` as its column holds it.
pub(super) fn text(value: &Value) -> String {
    value.to_string()
}

/// A column's JSON read back, `what` naming what it holds for what [`Error::Corrupt`] says.
pub(super) fn parse(column: &str, what: &str) -> Result<Value, Error> {
    serde_json::from_str(column).map_err(|err| Error::Corrupt(format!("a {what} that can’t be read: {err}")))
}

/// A JSON object being written, leaving out each field at its zero value.
#[derive(Default)]
pub(super) struct Object(Map<String, Value>);

impl Object {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// An object for a kind that carries more than its tag, naming the kind in `type`.
    pub(super) fn of_type(kind: &str) -> Self {
        Self::new().put("type", kind)
    }

    /// `value` as it is, at its zero value too: for a field whose zero value isn't what reads
    /// back when it is left out.
    pub(super) fn put(mut self, name: &str, value: impl Into<Value>) -> Self {
        self.0.insert(name.to_owned(), value.into());
        self
    }

    pub(super) fn text(self, name: &str, value: &str) -> Self {
        if value.is_empty() { self } else { self.put(name, value) }
    }

    /// `value` when there is one, an empty text included.
    pub(super) fn some_text(self, name: &str, value: Option<&str>) -> Self {
        self.some(name, value.map(Value::from))
    }

    pub(super) fn flag(self, name: &str, value: bool) -> Self {
        if value { self.put(name, true) } else { self }
    }

    pub(super) fn number(self, name: &str, value: impl Into<u64>) -> Self {
        let value = value.into();
        if value == 0 { self } else { self.put(name, value) }
    }

    pub(super) fn tag(self, name: &str, value: &impl Tagged) -> Self {
        self.put(name, value.tag())
    }

    pub(super) fn some_tag(self, name: &str, value: Option<&impl Tagged>) -> Self {
        self.some(name, value.map(|value| Value::from(value.tag())))
    }

    pub(super) fn some(self, name: &str, value: Option<Value>) -> Self {
        match value {
            Some(value) => self.put(name, value),
            None => self,
        }
    }

    pub(super) fn list<T>(self, name: &str, items: &[T], each: impl Fn(&T) -> Value) -> Self {
        if items.is_empty() { self } else { self.put(name, Value::Array(items.iter().map(each).collect())) }
    }

    pub(super) fn texts<'a>(self, name: &str, items: impl IntoIterator<Item = &'a String>) -> Self {
        let items: Vec<Value> = items.into_iter().map(|item| Value::from(item.as_str())).collect();
        if items.is_empty() { self } else { self.put(name, Value::Array(items)) }
    }

    pub(super) fn done(self) -> Value {
        Value::Object(self.0)
    }
}

/// A JSON object being read: a field left out, or null, reads as its zero value. `what` names
/// what the object is, for what [`Error::Corrupt`] says.
pub(super) struct Fields<'a> {
    what: &'static str,
    map: &'a Map<String, Value>,
}

impl<'a> Fields<'a> {
    pub(super) fn of(value: &'a Value, what: &'static str) -> Result<Self, Error> {
        match value {
            Value::Object(map) => Ok(Self { what, map }),
            _ => Err(Error::Corrupt(format!("a {what} that isn’t an object"))),
        }
    }

    fn get(&self, name: &str) -> Option<&'a Value> {
        self.map.get(name).filter(|value| !value.is_null())
    }

    fn wrong(&self, name: &str) -> Error {
        Error::Corrupt(format!("a {} whose {name} can’t be read", self.what))
    }

    fn missing(&self, name: &str) -> Error {
        Error::Corrupt(format!("a {} without its {name}", self.what))
    }

    pub(super) fn text(&self, name: &str) -> Result<String, Error> {
        Ok(self.some_text(name)?.unwrap_or_default())
    }

    pub(super) fn some_text(&self, name: &str) -> Result<Option<String>, Error> {
        self.get(name).map(|value| value.as_str().map(str::to_owned).ok_or_else(|| self.wrong(name))).transpose()
    }

    pub(super) fn flag(&self, name: &str) -> Result<bool, Error> {
        self.get(name).map_or(Ok(false), |value| value.as_bool().ok_or_else(|| self.wrong(name)))
    }

    pub(super) fn number<T: TryFrom<u64>>(&self, name: &str) -> Result<T, Error> {
        let number = match self.get(name) {
            None => 0,
            Some(value) => value.as_u64().ok_or_else(|| self.wrong(name))?,
        };
        T::try_from(number).map_err(|_| self.wrong(name))
    }

    /// A kind, which is always written.
    pub(super) fn tag<T: Tagged>(&self, name: &str) -> Result<T, Error> {
        let tag = self.get(name).ok_or_else(|| self.missing(name))?;
        tagged(tag.as_str().ok_or_else(|| self.wrong(name))?)
    }

    pub(super) fn some_tag<T: Tagged>(&self, name: &str) -> Result<Option<T>, Error> {
        self.some_text(name)?.map(|tag| tagged(&tag)).transpose()
    }

    /// The kind an object [`of_type`](Object::of_type) names.
    pub(super) fn kind(&self) -> Result<&'a str, Error> {
        let kind = self.get("type").ok_or_else(|| self.missing("type"))?;
        kind.as_str().ok_or_else(|| self.wrong("type"))
    }

    /// Why an object of a kind no Ore writes can't be read.
    pub(super) fn unknown(&self, kind: &str) -> Error {
        Error::Corrupt(format!("an unknown kind of {} “{kind}”", self.what))
    }

    /// A field without a zero value, which is always written.
    pub(super) fn required<T>(&self, name: &str, read: impl FnOnce(&'a Value) -> Result<T, Error>) -> Result<T, Error> {
        read(self.get(name).ok_or_else(|| self.missing(name))?)
    }

    pub(super) fn some<T>(
        &self,
        name: &str,
        read: impl FnOnce(&'a Value) -> Result<T, Error>,
    ) -> Result<Option<T>, Error> {
        self.get(name).map(read).transpose()
    }

    pub(super) fn list<T>(&self, name: &str, read: impl FnMut(&'a Value) -> Result<T, Error>) -> Result<Vec<T>, Error> {
        match self.get(name) {
            None => Ok(Vec::new()),
            Some(Value::Array(items)) => items.iter().map(read).collect(),
            Some(_) => Err(self.wrong(name)),
        }
    }

    pub(super) fn texts(&self, name: &str) -> Result<Vec<String>, Error> {
        self.list(name, |item| item.as_str().map(str::to_owned).ok_or_else(|| self.wrong(name)))
    }
}

/// A moment as RFC 3339 text, in UTC: whole, to the nanosecond.
pub(super) fn moment(at: Timestamp) -> Value {
    Value::from(at.to_string())
}

pub(super) fn moment_of(value: &Value) -> Result<Timestamp, Error> {
    let read = value.as_str().and_then(|text| text.parse().ok());
    read.ok_or_else(|| Error::Corrupt(format!("a moment {value}")))
}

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
