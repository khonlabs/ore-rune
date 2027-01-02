//! What an event carries besides its time and people: reminders, a video call, attached files.

use std::sync::Arc;

use ore_core::document::{Destination, Href};

/// How a reminder reaches the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReminderMethod {
    /// An alert on the person's devices: the ones Ore shows.
    Popup,
    /// An email the calendar sends.
    Email,
}

/// One reminder of an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Reminder {
    pub method: ReminderMethod,
    /// How long before the start: up to [`Reminder::LONGEST_MINUTES`].
    pub minutes: u32,
}

impl Reminder {
    /// The most minutes ahead a reminder can be: four weeks.
    pub const LONGEST_MINUTES: u32 = 40_320;

    /// An alert `minutes` before the start.
    pub fn popup(minutes: u32) -> Self {
        Self { method: ReminderMethod::Popup, minutes: minutes.min(Self::LONGEST_MINUTES) }
    }

    /// How long before the start each alert among `reminders` comes, in minutes: an email the
    /// calendar sends isn't one.
    pub fn alerts(reminders: &[Reminder]) -> impl Iterator<Item = u32> {
        reminders.iter().filter(|reminder| reminder.method == ReminderMethod::Popup).map(|reminder| reminder.minutes)
    }
}

/// The reminders an event has: its calendar's, or its own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Reminders {
    CalendarDefault,
    /// Its own, at most [`Reminders::MOST`]; none at all when empty.
    Own(Vec<Reminder>),
}

impl Reminders {
    /// The most reminders an event can have of its own.
    pub const MOST: usize = 5;

    /// The reminders in effect, given its calendar's `defaults`. Those are for events at a time of
    /// day: an all-day event on its calendar's has the calendar's all-day ones, which calendars
    /// keep apart and don't give, so none are known.
    pub fn effective<'a>(&'a self, defaults: &'a [Reminder], all_day: bool) -> &'a [Reminder] {
        match self {
            Self::Own(own) => own,
            Self::CalendarDefault if all_day => &[],
            Self::CalendarDefault => defaults,
        }
    }
}

/// A video call or phone conference on the event (Google Meet, or an add-on's).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Conference {
    pub solution_name: Option<Arc<str>>,
    /// `hangoutsMeet` for Google Meet.
    pub solution_type: Option<Arc<str>>,
    pub icon: Option<Arc<str>>,
    pub conference_id: Option<String>,
    pub status: Option<ConferenceStatus>,
    pub entry_points: Vec<EntryPoint>,
    pub notes: Option<String>,
    /// The id the call was asked for under. A calendar makes one call per request id, so a request
    /// sent again gets the call the first one made.
    pub request_id: Option<String>,
}

impl Conference {
    /// Google Meet's `solution_type`.
    pub const GOOGLE_MEET: &str = "hangoutsMeet";

    /// A Google Meet call asked for under `request_id`, shown as on its way until the calendar has
    /// made it and given its link.
    pub fn new_google_meet(request_id: impl Into<String>) -> Self {
        Self {
            solution_name: Some("Google Meet".into()),
            solution_type: Some(Self::GOOGLE_MEET.into()),
            status: Some(ConferenceStatus::Pending),
            request_id: Some(request_id.into()),
            ..Self::default()
        }
    }

    /// Where to join by video: the call's web address. Whoever wrote the event chose it, so an
    /// app's own scheme (`zoommtg:`), a file or a network share, which could open or run something
    /// on this machine, is no way to join.
    pub fn video_link(&self) -> Option<Href> {
        let entry = self.entry_points.iter().find(|entry| entry.kind == EntryKind::Video)?;
        Href::parse(&entry.uri).filter(|link| link.destination() == Destination::Web)
    }

    pub fn phone_entry_points(&self) -> impl Iterator<Item = &EntryPoint> {
        self.entry_points.iter().filter(|entry| entry.kind == EntryKind::Phone)
    }
}

/// Whether a call asked for has been made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConferenceStatus {
    /// Asked for; the calendar is still making it.
    Pending,
    Made,
    Failed,
}

/// One way into a call.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EntryPoint {
    pub kind: EntryKind,
    pub uri: String,
    pub label: Option<String>,
    /// The PIN, passcode or access code to give when joining, whichever the call uses.
    pub code: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryKind {
    Video,
    Phone,
    Sip,
    More,
}

/// A file attached to an event, kept where its calendar keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Attachment {
    pub title: String,
    pub link: String,
    pub mime_type: Option<String>,
    pub icon: Option<String>,
}
