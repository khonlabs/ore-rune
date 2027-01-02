//! Events as calendars keep them: a single event, a repeating series, or one instance of a series
//! changed or cancelled on its own. Shaped after Google Calendar's events, which carry the most of
//! the calendars Ore talks to; what another calendar lacks stays at its default.
//!
//! What a person writes of an event is a `String`; what it is told apart, named or reached by, and
//! never edited a letter at a time, is an `Arc<str>`: to say it again costs nothing, and the store
//! keeps once what events by the thousand say alike.

use std::iter;
use std::sync::Arc;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::calendar::CalendarId;
use crate::recurrence::{Recurrence, SeriesMove};
use crate::time::{EventTime, InstanceStart, add_days, start_of};

mod extras;
mod people;

pub use extras::{
    Attachment, Conference, ConferenceStatus, EntryKind, EntryPoint, Reminder, ReminderMethod, Reminders,
};
pub use people::{Attendee, GuestPermissions, Person, Response};

/// Which event a row or an occurrence is: its calendar, the calendar's id for the single event or
/// for the series, and for an instance its place in the series. An instance's id is the same
/// whether the series makes it or it has a row of its own, so changing one instance of a series
/// doesn't change which one it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EventId {
    pub calendar: CalendarId,
    /// The calendar's id for the single event, or for the series an instance belongs to.
    pub event: Arc<str>,
    /// Where the series puts the instance; None for a single event or a series as a whole.
    pub instance: Option<InstanceStart>,
}

impl EventId {
    /// The single event, or the series as a whole: an instance's series. A series and its
    /// instances changed on their own are one family under it, changed together.
    pub fn whole(&self) -> EventId {
        EventId { calendar: self.calendar, event: self.event.clone(), instance: None }
    }
}

/// An event row.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Event {
    pub calendar: CalendarId,
    /// The calendar's id for it: made here for an event made here, so it can be named before its
    /// calendar has seen it. Empty for an instance changed here that its calendar hasn't named yet.
    pub remote: Arc<str>,
    /// RFC 5545 UID, shared by a series and its instances and by every guest's copy: how an
    /// invitation in mail finds it.
    pub uid: Option<Arc<str>>,
    /// The calendar's version of it, for changes made only if nobody changed it meanwhile.
    pub etag: Option<Arc<str>>,
    pub status: Status,
    pub series: Series,
    pub time: EventTime,
    /// Its calendar was given no end; `time` holds the length it assumed.
    pub end_unspecified: bool,
    pub title: String,
    /// HTML, as Google Calendar writes it.
    pub details: String,
    pub location: String,
    /// One of the calendar's event colours; None for the calendar's own.
    pub color: Option<Arc<str>>,
    pub availability: Availability,
    pub visibility: Visibility,
    pub kind: Kind,
    pub organizer: Option<Person>,
    pub creator: Option<Person>,
    pub attendees: Vec<Attendee>,
    /// Some guests were left out of what the calendar sent: the list isn't the whole guest list
    /// and must never be written back as if it were.
    pub attendees_omitted: bool,
    pub guest_permissions: GuestPermissions,
    /// A copy only this calendar has: changes to it reach nobody else.
    pub private_copy: bool,
    /// Its calendar allows only some changes (an event made from an email, say).
    pub locked: bool,
    pub reminders: Reminders,
    pub conference: Option<Box<Conference>>,
    pub attachments: Vec<Attachment>,
    /// The event in its calendar's own web pages.
    pub link: Option<Arc<str>>,
    pub updated: Option<Timestamp>,
}

impl Event {
    /// A confirmed single event at `time`, with nothing else said about it.
    pub fn new(calendar: CalendarId, remote: impl Into<Arc<str>>, time: EventTime) -> Self {
        Self {
            calendar,
            remote: remote.into(),
            uid: None,
            etag: None,
            status: Status::Confirmed,
            series: Series::Single,
            time,
            end_unspecified: false,
            title: String::new(),
            details: String::new(),
            location: String::new(),
            color: None,
            availability: Availability::Busy,
            visibility: Visibility::Default,
            kind: Kind::Standard,
            organizer: None,
            creator: None,
            attendees: Vec::new(),
            attendees_omitted: false,
            guest_permissions: GuestPermissions::default(),
            private_copy: false,
            locked: false,
            reminders: Reminders::CalendarDefault,
            conference: None,
            attachments: Vec::new(),
            link: None,
            updated: None,
        }
    }

    pub fn id(&self) -> EventId {
        match &self.series {
            Series::Instance { series, start } => {
                EventId { calendar: self.calendar, event: series.clone(), instance: Some(*start) }
            }
            Series::Single | Series::Recurring(_) => {
                EventId { calendar: self.calendar, event: self.remote.clone(), instance: None }
            }
        }
    }

    /// The calendar's owner among the guests: who answers the invitation on this copy.
    pub fn self_attendee(&self) -> Option<&Attendee> {
        self.attendees.iter().find(|attendee| attendee.is_self)
    }

    /// The calendar's own answer, when someone else invited it.
    pub fn my_response(&self) -> Option<Response> {
        if self.is_organizer() { None } else { self.self_attendee().map(|attendee| attendee.response) }
    }

    /// The calendar is the organizer: an event with no organizer is the calendar's own.
    pub fn is_organizer(&self) -> bool {
        self.organizer.as_ref().is_none_or(|organizer| organizer.is_self)
    }

    /// The guests besides the calendar itself, rooms left out.
    pub fn guests(&self) -> impl Iterator<Item = &Attendee> {
        self.attendees.iter().filter(|attendee| !attendee.is_self && !attendee.resource)
    }

    pub fn is_recurring(&self) -> bool {
        !matches!(self.series, Series::Single)
    }

    /// The series' id for a series or one of its instances.
    pub fn series_remote(&self) -> Option<&str> {
        match &self.series {
            Series::Single => None,
            Series::Recurring(_) => Some(&self.remote),
            Series::Instance { series, .. } => Some(series),
        }
    }

    /// This copy with the calendar's own answer changed.
    pub fn responding(&self, response: Response, comment: Option<String>) -> Event {
        let mut changed = self.clone();
        if let Some(attendee) = changed.attendees.iter_mut().find(|attendee| attendee.is_self) {
            attendee.response = response;
            attendee.comment = comment;
        }
        changed
    }

    /// This event as its calendar can have it, counted in `zone`. One that repeats says the zone it
    /// counts its instances in: a calendar asks to be told, even where it would count in its own. And
    /// whole days of a kind that can't be all-day over them go from midnight to midnight.
    pub(crate) fn counting_in(self, zone: &TimeZone) -> Event {
        let time = match &self.time {
            EventTime::AllDay { start, end } if !self.kind.can_be_all_day(*end <= add_days(*start, 1)) => {
                EventTime::timed(start_of(*start, zone), start_of(*end, zone), zone.iana_name())
            }
            time if matches!(self.series, Series::Recurring(_)) => time.clone().written_in(zone),
            _ => return self,
        };
        let series = match &self.series {
            Series::Recurring(recurrence) => {
                let by = SeriesMove::new(&self.time, recurrence, &self.time, &time, zone);
                Series::Recurring(by.recurrence())
            }
            other => other.clone(),
        };
        Event { time, series, ..self }
    }

    /// Whether this is a series that makes an instance at `start` by its own rule and dates, counted
    /// in `zone`: not one it leaves out, nor one past its end.
    pub fn makes(&self, start: InstanceStart, zone: &TimeZone) -> bool {
        let Series::Recurring(recurrence) = &self.series else { return false };
        recurrence.makes(self.time.instance_start(), start, zone)
    }

    /// The id of the occurrence that starts at `start`, counted in `zone`: this event's own when it
    /// doesn't repeat; none when it is a series that makes none there.
    pub(crate) fn occurrence_at(&self, start: InstanceStart, zone: &TimeZone) -> Option<EventId> {
        match self.series {
            Series::Recurring(_) => self.makes(start, zone).then(|| EventId { instance: Some(start), ..self.id() }),
            Series::Single | Series::Instance { .. } => Some(self.id()),
        }
    }

    /// Where the instance of this series someone found at `at` is now, counted in `zone`: there while
    /// the series makes one there, else, the series moved since, at its time on that day.
    pub(crate) fn found_at(&self, at: InstanceStart, zone: &TimeZone) -> InstanceStart {
        let Series::Recurring(recurrence) = &self.series else { return at };
        recurrence.found_at(self.time.instance_start(), at, zone)
    }

    /// The row an instance of this series gets when it changes on its own: the series' copy,
    /// moved to `start`, which `zone` (the zone the series counts in) places.
    pub fn instance_row(&self, start: InstanceStart, zone: &TimeZone) -> Event {
        Event {
            series: Series::Instance { series: self.remote.clone(), start },
            time: self.time.moved_to(start, zone),
            ..self.clone().unnamed()
        }
    }

    /// The names it says that other events say as well: the zones it is written in, its colour, its
    /// people's names and addresses, and whose call it is on.
    pub(crate) fn shared_names(&mut self) -> impl Iterator<Item = &mut Arc<str>> {
        let zones = match &mut self.time {
            EventTime::Timed { zone, end_zone, .. } => [zone.as_mut(), end_zone.as_mut()],
            EventTime::AllDay { .. } => [None, None],
        };
        let people = [&mut self.organizer, &mut self.creator].into_iter().flatten();
        let people = people.flat_map(|person| person.email.iter_mut().chain(&mut person.name));
        let guests = self.attendees.iter_mut().flat_map(|guest| iter::once(&mut guest.email).chain(&mut guest.name));
        let call = self
            .conference
            .iter_mut()
            .flat_map(|call| [&mut call.solution_name, &mut call.solution_type, &mut call.icon].into_iter().flatten());
        zones.into_iter().flatten().chain(&mut self.color).chain(people).chain(guests).chain(call)
    }

    /// This row without what its calendar alone says of it: its id for it, and the version it is.
    pub(crate) fn unnamed(self) -> Event {
        Event { remote: Arc::default(), etag: None, updated: None, ..self }
    }
}

/// Whether an event stands alone, repeats, or is one instance of a series.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Series {
    Single,
    /// A repeating series: its recurrence makes its instances, and the event's time is the first
    /// one's.
    Recurring(Recurrence),
    /// One instance of the series `series` (its calendar's id), changed or cancelled on its own;
    /// `start` is where the series put it.
    Instance {
        series: Arc<str>,
        start: InstanceStart,
    },
}

impl Series {
    /// Where an instance's series put it; None for a single event or a series as a whole.
    pub fn instance_start(&self) -> Option<InstanceStart> {
        match self {
            Self::Instance { start, .. } => Some(*start),
            Self::Single | Self::Recurring(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Confirmed,
    Tentative,
    /// Gone: for an instance of a series, the mark that keeps the series from making it.
    Cancelled,
}

/// Whether the time shows as taken to people looking for a free slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Availability {
    Busy,
    Free,
}

/// Who sees the event's details.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Visibility {
    /// As its calendar is shared.
    Default,
    Public,
    /// Only people with full access to the calendar; others see a busy block.
    Private,
    Confidential,
}

/// What kind of event it is. Kinds other than `Standard` come from a calendar's own features and
/// allow only some changes; one this crate doesn't know is kept as it was written.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Standard,
    OutOfOffice(KindDetails),
    FocusTime(KindDetails),
    WorkingLocation(WorkPlace),
    Birthday,
    /// Made from an email: a flight, a booking.
    FromMail,
    Other(String),
}

impl Kind {
    /// Its name as Google Calendar writes it (`eventType`), without what it carries: how an
    /// account keeps the kinds its calendars can't have.
    pub fn name(&self) -> &str {
        match self {
            Self::Standard => "default",
            Self::OutOfOffice(_) => "outOfOffice",
            Self::FocusTime(_) => "focusTime",
            Self::WorkingLocation(_) => "workingLocation",
            Self::Birthday => "birthday",
            Self::FromMail => "fromGmail",
            Self::Other(name) => name,
        }
    }

    /// Whether an event of the kind can be all-day, for one day or for more: time out of the office and
    /// time to focus are at a time of day, and where someone works all day is said a day at a time.
    fn can_be_all_day(&self, for_one_day: bool) -> bool {
        match self {
            Self::OutOfOffice(_) | Self::FocusTime(_) => false,
            Self::WorkingLocation(_) => for_one_day,
            Self::Standard | Self::Birthday | Self::FromMail | Self::Other(_) => true,
        }
    }
}

/// What an out-of-office or focus-time event does besides taking the time.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct KindDetails {
    pub auto_decline: AutoDecline,
    /// What declined invitations are answered with.
    pub decline_message: Option<String>,
    /// For focus time: how chat shows the person.
    pub chat_status: Option<ChatStatus>,
}

/// Which invitations an out-of-office or focus-time event declines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AutoDecline {
    #[default]
    None,
    All,
    NewOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChatStatus {
    Available,
    DoNotDisturb,
}

/// Where a working-location event says the person works.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum WorkPlace {
    Home,
    Office { label: Option<String> },
    Elsewhere { label: Option<String> },
}

/// Event ids a calendar takes from the app, so later changes can name an event before its calendar
/// has answered, and a create whose answer was lost can be looked up rather than sent twice:
/// base32hex (`0-9`, `a-v`), as Google Calendar asks, 26 of them for 128 random bits.
pub fn new_event_id(random: u128) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789abcdefghijklmnopqrstuv";
    // 26 digits of five bits hold 130 bits: the top two are always zero.
    (0..26).rev().map(|digit| char::from(ALPHABET[((random >> (digit * 5)) & 31) as usize])).collect()
}

#[cfg(test)]
mod tests;
