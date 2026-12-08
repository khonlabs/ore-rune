//! Invitations that come by mail: an iCalendar object (RFC 5545) sent with an iTIP method (RFC
//! 5546) saying what it asks. Read for the card that shows one in its message, and answered by a
//! REPLY written to send back by mail, for calendars that take answers that way.

use std::collections::HashMap;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Span, Timestamp};

use crate::event::{Attendee, Person, Response};
use crate::ical::{self, BadCalendar, Component, Moment, Property, defined_zone};
use crate::recurrence::Recurrence;
use crate::time::{EventTime, InstanceStart, add_days, instant, zone_named};

mod standing;

pub use standing::{OnCalendar, Standing};

/// The event an invitation is about, and what it asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invitation {
    pub method: Method,
    /// The event's UID, shared by every copy of it: how a calendar's copy is found.
    pub uid: String,
    /// Which instance of a series it is about; None for a single event or a whole series.
    pub instance: Option<InstanceStart>,
    /// The organizer's version of it: a later invitation has a higher one.
    pub sequence: u32,
    pub title: String,
    pub location: String,
    pub details: String,
    pub time: EventTime,
    pub organizer: Option<Person>,
    pub attendees: Vec<Attendee>,
    /// How the series repeats; None for an event that happens once.
    pub recurrence: Option<Recurrence>,
    /// The organizer called it off: the invitation cancels it, or the event says it's cancelled.
    pub cancelled: bool,
}

/// What an invitation asks of whoever gets it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Method {
    /// To come: an invitation, new or changed.
    Request,
    Cancel,
    /// A guest's answer, sent to the organizer.
    Reply,
    /// Only to know of it. A calendar object sent with no method does no more.
    Publish,
    /// A guest proposing another time.
    Counter,
    Other(String),
}

impl Method {
    fn named(name: &str) -> Self {
        match name.to_ascii_uppercase().as_str() {
            "REQUEST" => Self::Request,
            "CANCEL" => Self::Cancel,
            "REPLY" => Self::Reply,
            "PUBLISH" => Self::Publish,
            "COUNTER" => Self::Counter,
            _ => Self::Other(name.to_owned()),
        }
    }
}

impl Invitation {
    /// Reads the invitation in `text`, an iCalendar object. Times written without a zone are read
    /// in `here`, the zone the person is in.
    pub fn read(text: &str, here: &TimeZone) -> Result<Self, BadCalendar> {
        let calendar = ical::parse(text)?;
        let method = calendar.text("METHOD").map_or(Method::Publish, |name| Method::named(name.trim()));
        let events: Vec<&Component> = calendar.components_named("VEVENT").collect();
        // A series sent with instances changed on their own may list the instances first.
        let event = events
            .iter()
            .find(|event| event.property("RECURRENCE-ID").is_none())
            .or(events.first())
            .ok_or_else(|| BadCalendar("it holds no event".to_owned()))?;
        let uid = event
            .text("UID")
            .map(|uid| uid.trim().to_owned())
            .filter(|uid| !uid.is_empty())
            .ok_or_else(|| BadCalendar("its event has no UID".to_owned()))?;
        let zones = Zones::of(&calendar, here);
        let time = zones.time_of(event).ok_or_else(|| BadCalendar("its event's time can't be read".to_owned()))?;
        let instance =
            event.property("RECURRENCE-ID").and_then(Property::moment).map(|moment| match zones.place(moment) {
                Placed::Day(day) => InstanceStart::Day(day),
                Placed::At { at, .. } => InstanceStart::At(at),
            });
        let organizer = event.property("ORGANIZER").and_then(|organizer| {
            Some(Person { email: Some(address(organizer)?), name: common_name(organizer), is_self: false })
        });
        let organizer_email = organizer.as_ref().and_then(|organizer| organizer.email.as_deref());
        let attendees = event
            .properties_named("ATTENDEE")
            .filter_map(|attendee| read_attendee(attendee, organizer_email))
            .collect();
        let lines: Vec<String> = event
            .properties
            .iter()
            .filter(|property| ["RRULE", "RDATE", "EXDATE", "EXRULE"].contains(&property.name.as_str()))
            .map(Property::line)
            .collect();
        let status_cancelled =
            event.text("STATUS").is_some_and(|status| status.trim().eq_ignore_ascii_case("CANCELLED"));
        Ok(Self {
            cancelled: method == Method::Cancel || status_cancelled,
            method,
            uid,
            instance,
            sequence: event.text("SEQUENCE").and_then(|sequence| sequence.trim().parse().ok()).unwrap_or(0),
            title: event.text("SUMMARY").unwrap_or_default(),
            location: event.text("LOCATION").unwrap_or_default(),
            details: event.text("DESCRIPTION").unwrap_or_default(),
            time,
            organizer,
            attendees,
            recurrence: (!lines.is_empty()).then_some(Recurrence { lines }),
        })
    }

    /// Whether it is about a whole series rather than one of its instances: answering it answers
    /// every instance.
    pub fn is_series(&self) -> bool {
        self.instance.is_none() && self.recurrence.is_some()
    }

    /// The guest at one of `addresses`: the person reading it, by the addresses they get mail at.
    pub fn guest<'a>(&self, addresses: impl IntoIterator<Item = &'a str>) -> Option<&Attendee> {
        let addresses: Vec<&str> = addresses.into_iter().collect();
        self.attendees.iter().find(|attendee| addresses.iter().any(|address| attendee.is(address)))
    }

    /// `guest`'s answer, written at `now` as an iTIP REPLY to send its organizer by mail; None
    /// when there is no answer to give or no organizer to give it to.
    pub fn reply(&self, guest: &Attendee, response: Response, comment: Option<&str>, now: Timestamp) -> Option<String> {
        let answer = match response {
            Response::Accepted => "ACCEPTED",
            Response::Tentative => "TENTATIVE",
            Response::Declined => "DECLINED",
            Response::NeedsAction => return None,
        };
        let organizer = self.organizer.as_ref()?;
        let mut event = Component::new("VEVENT");
        event.push(Property::text_of("UID", &self.uid));
        match self.instance {
            Some(day @ InstanceStart::Day(_)) => {
                event.push(Property::new("RECURRENCE-ID", day.to_string()).param("VALUE", "DATE"));
            }
            Some(at @ InstanceStart::At(_)) => event.push(Property::new("RECURRENCE-ID", at.to_string())),
            None => {}
        }
        event.push(Property::new("SEQUENCE", self.sequence.to_string()));
        event.push(Property::new("DTSTAMP", utc(now)));
        // Said again, as calendars do, for an organizer's calendar to show which time was answered.
        match &self.time {
            EventTime::AllDay { start, end } => {
                event.push(Property::new("DTSTART", start.strftime("%Y%m%d").to_string()).param("VALUE", "DATE"));
                event.push(Property::new("DTEND", end.strftime("%Y%m%d").to_string()).param("VALUE", "DATE"));
            }
            EventTime::Timed { start, end, .. } => {
                event.push(Property::new("DTSTART", utc(*start)));
                event.push(Property::new("DTEND", utc(*end)));
            }
        }
        event.push(person_property("ORGANIZER", organizer.email.as_deref()?, organizer.name.as_deref()));
        event.push(person_property("ATTENDEE", &guest.email, guest.name.as_deref()).param("PARTSTAT", answer));
        if !self.title.is_empty() {
            event.push(Property::text_of("SUMMARY", &self.title));
        }
        if let Some(comment) = comment.map(str::trim).filter(|comment| !comment.is_empty()) {
            event.push(Property::text_of("COMMENT", comment));
        }
        let mut calendar = Component::new("VCALENDAR");
        calendar.push(Property::new("PRODID", "-//Ore//Ore Calendar//EN"));
        calendar.push(Property::new("VERSION", "2.0"));
        calendar.push(Property::new("CALSCALE", "GREGORIAN"));
        calendar.push(Property::new("METHOD", "REPLY"));
        calendar.components.push(event);
        Some(calendar.write())
    }
}

/// An instant as iCalendar writes one in UTC: `20261207T020000Z`.
fn utc(at: Timestamp) -> String {
    at.strftime("%Y%m%dT%H%M%SZ").to_string()
}

/// `NAME;CN=name:mailto:email`.
fn person_property(name: &str, email: &str, common_name: Option<&str>) -> Property {
    let property = Property::new(name, format!("mailto:{email}"));
    match common_name.filter(|name| !name.is_empty()) {
        Some(common_name) => property.param("CN", common_name),
        None => property,
    }
}

/// The email address a person property names: `mailto:` taken off.
fn address(property: &Property) -> Option<String> {
    let value = property.value.trim();
    let email = match value.get(..7) {
        Some(scheme) if scheme.eq_ignore_ascii_case("mailto:") => &value[7..],
        _ => value,
    };
    let email = email.trim();
    email.contains('@').then(|| email.to_owned())
}

fn common_name(property: &Property) -> Option<String> {
    property.param_value("CN").map(str::trim).filter(|name| !name.is_empty()).map(str::to_owned)
}

fn read_attendee(property: &Property, organizer: Option<&str>) -> Option<Attendee> {
    let email = address(property)?;
    let is = |param: &str, values: &[&str]| {
        property.param_value(param).is_some_and(|value| values.iter().any(|v| value.trim().eq_ignore_ascii_case(v)))
    };
    let response = if is("PARTSTAT", &["ACCEPTED"]) {
        Response::Accepted
    } else if is("PARTSTAT", &["TENTATIVE"]) {
        Response::Tentative
    } else if is("PARTSTAT", &["DECLINED"]) {
        Response::Declined
    } else {
        Response::NeedsAction
    };
    Some(Attendee {
        name: common_name(property),
        response,
        optional: is("ROLE", &["OPT-PARTICIPANT"]),
        resource: is("CUTYPE", &["RESOURCE", "ROOM"]),
        organizer: organizer.is_some_and(|organizer| organizer.eq_ignore_ascii_case(&email)),
        additional_guests: property.param_value("X-NUM-GUESTS").and_then(|n| n.trim().parse().ok()).unwrap_or(0),
        ..Attendee::new(email)
    })
}

/// Where the times an invitation writes are placed: zones by name, those it defines itself, and
/// the person's own for times written without one.
struct Zones<'a> {
    defined: HashMap<String, TimeZone>,
    here: &'a TimeZone,
}

/// A moment placed: a whole day, or an instant in the zone it was written in.
enum Placed {
    Day(Date),
    At {
        at: Timestamp,
        zone: TimeZone,
        /// The zone's IANA name; None for UTC, a zone the invitation defined, or the reader's own.
        name: Option<String>,
    },
}

impl<'a> Zones<'a> {
    fn of(calendar: &Component, here: &'a TimeZone) -> Self {
        let defined = calendar
            .components_named("VTIMEZONE")
            .filter_map(|definition| Some((definition.text("TZID")?, defined_zone(definition)?)))
            .collect();
        Self { defined, here }
    }

    fn place(&self, moment: Moment) -> Placed {
        match moment {
            Moment::Date(day) => Placed::Day(day),
            Moment::At(at) => Placed::At { at, zone: TimeZone::UTC, name: None },
            Moment::Local { at, zone: name } => {
                let named = name.as_deref().and_then(|name| zone_named(name).map(|zone| (zone, name.to_owned())));
                let (zone, name) = match named {
                    Some((zone, name)) => (zone, Some(name)),
                    // A zone neither known nor defined leaves the time as if it named none.
                    None => (name.and_then(|name| self.defined.get(&name).cloned()).unwrap_or(self.here.clone()), None),
                };
                Placed::At { at: instant(at, &zone), zone, name }
            }
        }
    }

    /// When `event` happens. An end before the start is read as the start; an end of another
    /// kind than the start (a day against a time), or one further on than the longest length, is
    /// passed over; a length wins over an end.
    fn time_of(&self, event: &Component) -> Option<EventTime> {
        let moment = |name: &str| event.property(name).and_then(Property::moment).map(|moment| self.place(moment));
        let length = event.property("DURATION").and_then(|duration| Length::read(&duration.value));
        Some(match moment("DTSTART")? {
            Placed::Day(start) => {
                let days = match (length, moment("DTEND")) {
                    (Some(length), _) => length.whole_days(),
                    (None, Some(Placed::Day(end))) => {
                        let days = start.until(end).map_or(1, |span| span.get_days());
                        if i64::from(days) > Length::LONGEST_DAYS { 1 } else { days }
                    }
                    (None, _) => 1,
                };
                EventTime::AllDay { start, end: add_days(start, days.max(1)) }
            }
            Placed::At { at, zone, name } => {
                let (end, end_zone) = match (length.and_then(|length| length.after(at, &zone)), moment("DTEND")) {
                    (Some(end), _) => (end, name.clone()),
                    // A flight lands in another zone than it leaves.
                    (None, Some(Placed::At { at: end, name: end_zone, .. })) if Length::reaches(at, end) => {
                        (end.max(at), end_zone)
                    }
                    (None, _) => (at, name.clone()),
                };
                EventTime::Timed { start: at, end, zone: name, end_zone }
            }
        })
    }
}

/// A length as iCalendar writes it (`DURATION:PT1H30M`): days on the calendar, then time on the
/// clock, so a day across a change of clocks is 23 or 25 hours.
#[derive(Clone, Copy)]
struct Length {
    days: i32,
    seconds: i64,
}

impl Length {
    /// The longest length read, about ten years: one longer is a mistake, or written to harm. An
    /// end further on is too.
    const LONGEST_DAYS: i64 = 3_660;

    /// Whether `end` is no further from `start` than the longest length.
    fn reaches(start: Timestamp, end: Timestamp) -> bool {
        end.duration_since(start) <= SignedDuration::from_hours(24 * Self::LONGEST_DAYS)
    }

    fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let span: Span = text.strip_prefix('+').unwrap_or(text).parse().ok()?;
        if span.is_negative() || span.get_years() != 0 || span.get_months() != 0 {
            return None;
        }
        let days = i64::from(span.get_weeks()) * 7 + i64::from(span.get_days());
        let seconds = i64::from(span.get_hours()) * 3_600 + span.get_minutes() * 60 + span.get_seconds();
        if days * 86_400 + seconds > Self::LONGEST_DAYS * 86_400 {
            return None;
        }
        Some(Self { days: i32::try_from(days).ok()?, seconds })
    }

    /// Whole days, as an all-day event lasts.
    fn whole_days(self) -> i32 {
        self.days + i32::try_from(self.seconds / 86_400).unwrap_or(0)
    }

    /// The end of this length from `start` on the clocks of `zone`.
    fn after(self, start: Timestamp, zone: &TimeZone) -> Option<Timestamp> {
        let days = start.to_zoned(zone.clone()).checked_add(Span::new().days(self.days)).ok()?;
        days.timestamp().checked_add(SignedDuration::from_secs(self.seconds)).ok()
    }
}

#[cfg(test)]
mod tests;
