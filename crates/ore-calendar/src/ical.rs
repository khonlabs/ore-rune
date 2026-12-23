//! The iCalendar format (RFC 5545) as text: components (`BEGIN:VEVENT` … `END:VEVENT`) holding
//! properties (`DTSTART;TZID=Asia/Bangkok:20261207T090000`) and other components. Reading unfolds
//! long lines and keeps what it doesn't know; writing escapes text and folds lines at 75 octets,
//! as every calendar expects. A line inside a component that isn't a property is passed over, as
//! mail carries invitations from every kind of calendar. What a property's value means is read by
//! those who use it.

use std::fmt;

use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

use crate::time::{basic_date, basic_time};

pub mod windows;
mod zone;

pub use zone::defined_zone;

/// The deepest components nest: a calendar, an event, an alarm within it, and room to spare.
const DEEPEST: usize = 8;

/// The most lines a calendar may have: an invitation has a few dozen; a calendar of a few thousand
/// events, some tens of thousands.
const MOST_LINES: usize = 200_000;

/// A component and what it holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Component {
    /// Its name, in capitals: `VCALENDAR`, `VEVENT`, `VALARM`.
    pub name: String,
    pub properties: Vec<Property>,
    pub components: Vec<Component>,
}

/// One property: `NAME;PARAM=value:value`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Property {
    /// Its name, in capitals.
    pub name: String,
    /// Its parameters, names in capitals, values as they read: without their quotes, and with the
    /// characters RFC 6868 writes for others put back; several values of one parameter joined by
    /// commas.
    pub params: Vec<(String, String)>,
    /// Its value as written: text still escaped.
    pub value: String,
}

/// Why text isn't an iCalendar object, in a few words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadCalendar(pub String);

impl fmt::Display for BadCalendar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BadCalendar {}

fn bad(why: impl Into<String>) -> BadCalendar {
    BadCalendar(why.into())
}

/// When a property says something happens, as iCalendar writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moment {
    /// A whole day: `VALUE=DATE`.
    Date(Date),
    /// An instant, written in UTC.
    At(Timestamp),
    /// A wall-clock time in the zone `zone` names (`TZID`), or wherever the reader is when it names
    /// none.
    Local { at: DateTime, zone: Option<String> },
}

impl Component {
    /// A component called `name`, holding nothing yet.
    pub fn new(name: &str) -> Self {
        Self { name: name.to_ascii_uppercase(), ..Self::default() }
    }

    /// Its first property called `name`.
    pub fn property(&self, name: &str) -> Option<&Property> {
        self.properties.iter().find(|property| property.name.eq_ignore_ascii_case(name))
    }

    /// Its properties called `name`.
    pub fn properties_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Property> {
        self.properties.iter().filter(move |property| property.name.eq_ignore_ascii_case(name))
    }

    /// The text of its first property called `name`, unescaped.
    pub fn text(&self, name: &str) -> Option<String> {
        self.property(name).map(Property::text)
    }

    /// The components it holds called `name`.
    pub fn components_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Component> {
        self.components.iter().filter(move |component| component.name.eq_ignore_ascii_case(name))
    }

    /// Adds a property.
    pub fn push(&mut self, property: Property) {
        self.properties.push(property);
    }

    /// The component as iCalendar text: CRLF line ends, lines folded at 75 octets.
    pub fn write(&self) -> String {
        let mut out = String::new();
        self.write_into(&mut out);
        out
    }

    fn write_into(&self, out: &mut String) {
        write_line(out, &format!("BEGIN:{}", self.name));
        for property in &self.properties {
            write_line(out, &property.line());
        }
        for component in &self.components {
            component.write_into(out);
        }
        write_line(out, &format!("END:{}", self.name));
    }
}

impl Property {
    /// `name:value`, `value` written as given.
    pub fn new(name: &str, value: impl Into<String>) -> Self {
        Self { name: name.to_ascii_uppercase(), params: Vec::new(), value: value.into() }
    }

    /// Reads one unfolded line: `NAME;PARAM=value:value`.
    pub fn read(line: &str) -> Result<Self, BadCalendar> {
        read_line(line)
    }

    /// `name:text`, `text` escaped as iCalendar text is.
    pub fn text_of(name: &str, text: &str) -> Self {
        Self::new(name, escape(text))
    }

    /// With parameter `name=value`.
    pub fn param(mut self, name: &str, value: impl Into<String>) -> Self {
        self.params.push((name.to_ascii_uppercase(), value.into()));
        self
    }

    /// The value of its parameter `name`.
    pub fn param_value(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|(param, _)| param.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    /// Its value as text, unescaped.
    pub fn text(&self) -> String {
        unescape(&self.value)
    }

    /// Its value as a moment: a date, an instant or a wall-clock time. None when it's none of them.
    pub fn moment(&self) -> Option<Moment> {
        let value = self.value.trim();
        let is_date = self.param_value("VALUE").is_some_and(|kind| kind.eq_ignore_ascii_case("DATE"));
        if is_date || !value.contains(['T', 't']) {
            // Some calendars write a time after the date all the same.
            return basic_date(value.split(['T', 't']).next()?).map(Moment::Date);
        }
        let (local, utc) = match value.strip_suffix(['Z', 'z']) {
            Some(local) => (local, true),
            None => (value, false),
        };
        let (day, time) = local.split_once(['T', 't'])?;
        // Some calendars leave the seconds out.
        let time = if time.len() == 4 { format!("{time}00") } else { time.to_owned() };
        let at = basic_date(day)?.to_datetime(basic_time(&time)?);
        if utc {
            return TimeZone::UTC.to_timestamp(at).ok().map(Moment::At);
        }
        Some(Moment::Local { at, zone: self.param_value("TZID").map(str::to_owned) })
    }

    /// The property as one unfolded line.
    pub(crate) fn line(&self) -> String {
        let mut line = self.name.clone();
        for (name, value) in &self.params {
            let value = escape_param(value);
            if value.contains([':', ';', ',']) {
                line.push_str(&format!(";{name}=\"{value}\""));
            } else {
                line.push_str(&format!(";{name}={value}"));
            }
        }
        line.push(':');
        // A stray line break would start a line of its own.
        line.extend(self.value.chars().filter(|c| !c.is_control() || *c == '\t'));
        line
    }
}

/// A calendar file's `bytes` as text. Lines are unfolded as octets, as RFC 5545 folds them, so a
/// character a fold split in two is whole again; the text is UTF-8, whatever a sender cut short
/// in it lost, or Latin-1 when none of it is, as older calendars wrote it.
pub fn text_of(bytes: &[u8]) -> String {
    let mut unfolded = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some((&byte, after)) = rest.split_first() {
        let fold = match (byte, after) {
            (b'\r', [b'\n', b' ' | b'\t', ..]) => 3,
            (b'\n', [b' ' | b'\t', ..]) => 2,
            _ => 0,
        };
        if fold > 0 {
            rest = &rest[fold..];
            continue;
        }
        unfolded.push(byte);
        rest = after;
    }
    String::from_utf8(unfolded).unwrap_or_else(|not_utf8| {
        let bytes = not_utf8.into_bytes();
        let is_utf8 = bytes.utf8_chunks().any(|chunk| !chunk.valid().is_ascii());
        match is_utf8 {
            true => String::from_utf8_lossy(&bytes).into_owned(),
            false => bytes.into_iter().map(char::from).collect(),
        }
    })
}

/// Reads `text`, one iCalendar object: the outermost component, usually `VCALENDAR`. A byte order
/// mark before it, as some calendars write, is passed over.
pub fn parse(text: &str) -> Result<Component, BadCalendar> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut open: Vec<Component> = Vec::new();
    let mut lines = unfolded(text);
    let mut count = 0;
    for line in lines.by_ref() {
        count += 1;
        if count > MOST_LINES {
            return Err(bad("it is too long"));
        }
        if line.trim().is_empty() {
            continue;
        }
        let property = match read_line(&line) {
            Ok(property) => property,
            Err(_) if !open.is_empty() => continue,
            Err(unreadable) => return Err(unreadable),
        };
        match property.name.as_str() {
            "BEGIN" => {
                if open.len() == DEEPEST {
                    return Err(bad("its parts nest too deep"));
                }
                open.push(Component::new(property.value.trim()));
            }
            "END" => {
                let done = open.pop().ok_or_else(|| bad("a part ends that never began"))?;
                if !done.name.eq_ignore_ascii_case(property.value.trim()) {
                    return Err(bad(format!("{} ends where {} should", property.value.trim(), done.name)));
                }
                match open.last_mut() {
                    Some(parent) => parent.components.push(done),
                    None => return Ok(done),
                }
            }
            _ => match open.last_mut() {
                Some(component) => component.properties.push(property),
                None => return Err(bad("it says something outside any part")),
            },
        }
    }
    Err(bad(if open.is_empty() { "it is empty" } else { "it ends before its parts do" }))
}

/// The lines of `text`, each folded line joined back together: a line break followed by a space or
/// a tab continues the line before it.
fn unfolded(text: &str) -> impl Iterator<Item = String> + '_ {
    let mut physical = text.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).peekable();
    std::iter::from_fn(move || {
        let mut line = physical.next()?.to_owned();
        while let Some(next) = physical.peek() {
            let Some(rest) = next.strip_prefix([' ', '\t']) else { break };
            line.push_str(rest);
            physical.next();
        }
        Some(line)
    })
}

/// One unfolded line: its name, its parameters and its value.
fn read_line(line: &str) -> Result<Property, BadCalendar> {
    let unreadable = || bad(format!("“{}” isn’t a property", line.chars().take(40).collect::<String>()));
    let name_end = line.find([';', ':']).ok_or_else(unreadable)?;
    let name = &line[..name_end];
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(unreadable());
    }
    let mut property = Property::new(name, "");
    let mut rest = &line[name_end..];
    while let Some(after) = rest.strip_prefix(';') {
        let equals = after.find('=').ok_or_else(unreadable)?;
        let param = after[..equals].to_ascii_uppercase();
        // One value or several, each quoted or not, between commas.
        let mut values = Vec::new();
        let mut value_part = &after[equals + 1..];
        loop {
            let (value, remaining) = if let Some(quoted) = value_part.strip_prefix('"') {
                let close = quoted.find('"').ok_or_else(unreadable)?;
                (&quoted[..close], &quoted[close + 1..])
            } else {
                let end = value_part.find([',', ';', ':']).ok_or_else(unreadable)?;
                (&value_part[..end], &value_part[end..])
            };
            values.push(value);
            match remaining.strip_prefix(',') {
                Some(next) => value_part = next,
                None => {
                    rest = remaining;
                    break;
                }
            }
        }
        property.params.push((param, unescape_param(&values.join(","))));
    }
    property.value = rest.strip_prefix(':').ok_or_else(unreadable)?.to_owned();
    Ok(property)
}

/// `text` as an iCalendar text value: backslashes, semicolons, commas and line breaks escaped.
pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => escaped.push_str("\\\\"),
            ';' => escaped.push_str("\\;"),
            ',' => escaped.push_str("\\,"),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => escaped.push_str("\\n"),
            c if c.is_control() && c != '\t' => {}
            c => escaped.push(c),
        }
    }
    escaped
}

/// An iCalendar text value as the text it stands for.
pub fn unescape(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            text.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => text.push('\n'),
            Some(other) => text.push(other),
            None => text.push('\\'),
        }
    }
    text
}

/// `value` as a parameter writes it (RFC 6868), which has no backslashes: a caret, a quote and a
/// line break each as a caret and another character.
fn escape_param(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '^' => escaped.push_str("^^"),
            '"' => escaped.push_str("^'"),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => escaped.push_str("^n"),
            c if c.is_control() => {}
            c => escaped.push(c),
        }
    }
    escaped
}

/// A parameter's value as the text it stands for: a caret before anything else is itself.
fn unescape_param(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(caret) = rest.find('^') {
        text.push_str(&rest[..caret]);
        let (stands_for, length) = match rest.as_bytes().get(caret + 1) {
            Some(b'^') => ('^', 2),
            Some(b'\'') => ('"', 2),
            Some(b'n') => ('\n', 2),
            _ => ('^', 1),
        };
        text.push(stands_for);
        rest = &rest[caret + length..];
    }
    text.push_str(rest);
    text
}

/// Writes `line` folded at 75 octets, never inside a character, then a CRLF.
fn write_line(out: &mut String, line: &str) {
    let mut width = 0;
    for c in line.chars() {
        let octets = c.len_utf8();
        if width + octets > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += octets;
    }
    out.push_str("\r\n");
}

#[cfg(test)]
mod tests;
