//! Records kept as JSON, each in one column: the parts of a calendar, an event, a change on its
//! way or a chat with the assistant that the database never looks into. Written and read by hand,
//! field by field, so the file's shape is fixed here rather than by how the domain's types are
//! laid out: a field renamed in the code still reads what was written before.
//!
//! A field at its zero value (none, false, 0, an empty text or list) is left out, and a field left
//! out reads as that zero value: a record stays small, and a field added later reads from what was
//! written before it without a migration. A kind is a fixed tag ([`Tagged`]), always written; a
//! kind carrying more is an object that names its kind in `type`. What no Ore writes, a tag or a
//! shape, is [`Error::Corrupt`], never a guess.

use std::sync::Arc;

use jiff::Timestamp;
use serde_json::{Map, Value};

use crate::Error;
use crate::codec::{Tagged, tagged};

/// `value` as its column holds it.
pub(crate) fn text(value: &Value) -> String {
    value.to_string()
}

/// A column's JSON read back, `what` naming what it holds for what [`Error::Corrupt`] says.
pub(crate) fn parse(column: &str, what: &str) -> Result<Value, Error> {
    serde_json::from_str(column).map_err(|err| Error::Corrupt(format!("a {what} that can’t be read: {err}")))
}

/// `items` as a column holding nothing else keeps them: a list of what `each` makes of them.
pub(crate) fn list_text<T>(items: &[T], each: impl Fn(&T) -> Value) -> String {
    text(&Value::Array(items.iter().map(each).collect()))
}

/// The items of the list a column holds, each as `read` reads it; `what` names one, for what
/// [`Error::Corrupt`] says.
pub(crate) fn list_of<T>(
    column: &str,
    what: &str,
    read: impl FnMut(&Value) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    match parse(column, &format!("list of {what}s"))? {
        Value::Array(items) => items.iter().map(read).collect(),
        _ => Err(Error::Corrupt(format!("a list of {what}s that isn’t a list"))),
    }
}

/// A JSON object being written, leaving out each field at its zero value.
#[derive(Default)]
pub(crate) struct Object(Map<String, Value>);

impl Object {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// An object for a kind that carries more than its tag, naming the kind in `type`.
    pub(crate) fn of_type(kind: &str) -> Self {
        Self::new().put("type", kind)
    }

    /// `value` as it is, at its zero value too: for a field whose zero value isn't what reads
    /// back when it is left out.
    pub(crate) fn put(mut self, name: &str, value: impl Into<Value>) -> Self {
        self.0.insert(name.to_owned(), value.into());
        self
    }

    pub(crate) fn text(self, name: &str, value: &str) -> Self {
        if value.is_empty() { self } else { self.put(name, value) }
    }

    /// `value` when there is one, an empty text included.
    pub(crate) fn some_text(self, name: &str, value: Option<&str>) -> Self {
        self.some(name, value.map(Value::from))
    }

    pub(crate) fn flag(self, name: &str, value: bool) -> Self {
        if value { self.put(name, true) } else { self }
    }

    pub(crate) fn number(self, name: &str, value: impl Into<u64>) -> Self {
        let value = value.into();
        if value == 0 { self } else { self.put(name, value) }
    }

    pub(crate) fn tag(self, name: &str, value: &impl Tagged) -> Self {
        self.put(name, value.tag())
    }

    pub(crate) fn some_tag(self, name: &str, value: Option<&impl Tagged>) -> Self {
        self.some(name, value.map(|value| Value::from(value.tag())))
    }

    pub(crate) fn some(self, name: &str, value: Option<Value>) -> Self {
        match value {
            Some(value) => self.put(name, value),
            None => self,
        }
    }

    pub(crate) fn list<T>(self, name: &str, items: &[T], each: impl Fn(&T) -> Value) -> Self {
        if items.is_empty() { self } else { self.put(name, Value::Array(items.iter().map(each).collect())) }
    }

    pub(crate) fn texts<'a>(self, name: &str, items: impl IntoIterator<Item = &'a String>) -> Self {
        let items: Vec<Value> = items.into_iter().map(|item| Value::from(item.as_str())).collect();
        if items.is_empty() { self } else { self.put(name, Value::Array(items)) }
    }

    pub(crate) fn done(self) -> Value {
        Value::Object(self.0)
    }
}

/// A JSON object being read: a field left out, or null, reads as its zero value. `what` names
/// what the object is, for what [`Error::Corrupt`] says.
pub(crate) struct Fields<'a> {
    what: &'static str,
    map: &'a Map<String, Value>,
}

impl<'a> Fields<'a> {
    pub(crate) fn of(value: &'a Value, what: &'static str) -> Result<Self, Error> {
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

    pub(crate) fn text(&self, name: &str) -> Result<String, Error> {
        Ok(self.some_text(name)?.unwrap_or_default())
    }

    pub(crate) fn some_text(&self, name: &str) -> Result<Option<String>, Error> {
        Ok(self.written(name)?.map(str::to_owned))
    }

    /// A text that is never edited, for its record and others to hold together.
    pub(crate) fn shared_text(&self, name: &str) -> Result<Arc<str>, Error> {
        Ok(self.some_shared_text(name)?.unwrap_or_default())
    }

    pub(crate) fn some_shared_text(&self, name: &str) -> Result<Option<Arc<str>>, Error> {
        Ok(self.written(name)?.map(Arc::from))
    }

    fn written(&self, name: &str) -> Result<Option<&'a str>, Error> {
        self.get(name).map(|value| value.as_str().ok_or_else(|| self.wrong(name))).transpose()
    }

    pub(crate) fn flag(&self, name: &str) -> Result<bool, Error> {
        self.get(name).map_or(Ok(false), |value| value.as_bool().ok_or_else(|| self.wrong(name)))
    }

    pub(crate) fn number<T: TryFrom<u64>>(&self, name: &str) -> Result<T, Error> {
        let number = match self.get(name) {
            None => 0,
            Some(value) => value.as_u64().ok_or_else(|| self.wrong(name))?,
        };
        T::try_from(number).map_err(|_| self.wrong(name))
    }

    /// A kind, which is always written.
    pub(crate) fn tag<T: Tagged>(&self, name: &str) -> Result<T, Error> {
        let tag = self.get(name).ok_or_else(|| self.missing(name))?;
        tagged(tag.as_str().ok_or_else(|| self.wrong(name))?)
    }

    pub(crate) fn some_tag<T: Tagged>(&self, name: &str) -> Result<Option<T>, Error> {
        self.written(name)?.map(tagged).transpose()
    }

    /// The kind an object [`of_type`](Object::of_type) names.
    pub(crate) fn kind(&self) -> Result<&'a str, Error> {
        let kind = self.get("type").ok_or_else(|| self.missing("type"))?;
        kind.as_str().ok_or_else(|| self.wrong("type"))
    }

    /// Why an object of a kind no Ore writes can't be read.
    pub(crate) fn unknown(&self, kind: &str) -> Error {
        Error::Corrupt(format!("an unknown kind of {} “{kind}”", self.what))
    }

    /// A field without a zero value, which is always written.
    pub(crate) fn required<T>(&self, name: &str, read: impl FnOnce(&'a Value) -> Result<T, Error>) -> Result<T, Error> {
        read(self.get(name).ok_or_else(|| self.missing(name))?)
    }

    pub(crate) fn some<T>(
        &self,
        name: &str,
        read: impl FnOnce(&'a Value) -> Result<T, Error>,
    ) -> Result<Option<T>, Error> {
        self.get(name).map(read).transpose()
    }

    pub(crate) fn list<T>(&self, name: &str, read: impl FnMut(&'a Value) -> Result<T, Error>) -> Result<Vec<T>, Error> {
        match self.get(name) {
            None => Ok(Vec::new()),
            Some(Value::Array(items)) => items.iter().map(read).collect(),
            Some(_) => Err(self.wrong(name)),
        }
    }

    pub(crate) fn texts(&self, name: &str) -> Result<Vec<String>, Error> {
        self.list(name, |item| item.as_str().map(str::to_owned).ok_or_else(|| self.wrong(name)))
    }
}

/// A moment as RFC 3339 text, in UTC: whole, to the nanosecond.
pub(crate) fn moment(at: Timestamp) -> Value {
    Value::from(at.to_string())
}

pub(crate) fn moment_of(value: &Value) -> Result<Timestamp, Error> {
    let read = value.as_str().and_then(|text| text.parse().ok());
    read.ok_or_else(|| Error::Corrupt(format!("a moment {value}")))
}
