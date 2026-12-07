//! The calendars in an account's list: the person's own, a colleague's they follow, a shared or a
//! holiday calendar; and the account's settings the calendar follows.

use std::collections::BTreeMap;

use jiff::tz::TimeZone;
use ore_core::AccountId;

use crate::event::{Conference, Reminder};
use crate::time::zone_named;

pub mod edit;

/// One calendar on this machine: a number the store hands out, stable for the calendar's life
/// here. Its calendar service's own id lives beside it ([`Calendar::remote`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CalendarId(pub u64);

/// A calendar in an account's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Calendar {
    pub id: CalendarId,
    pub account: AccountId,
    /// Its calendar service's id for it.
    pub remote: String,
    /// The calendar's own name.
    pub summary: String,
    /// The name the person gave it in their list, in place of `summary`.
    pub summary_override: Option<String>,
    pub details: Option<String>,
    /// The IANA zone its events without one of their own are read in.
    pub zone: Option<String>,
    /// `#9fe1e7`.
    pub background: Option<String>,
    pub foreground: Option<String>,
    pub access: AccessRole,
    pub primary: bool,
    /// Shown in the calendar. With Google this is the account's own setting, the same on the web
    /// and every device.
    pub selected: bool,
    /// Left out of the list itself.
    pub hidden: bool,
    /// The reminders its events at a time of day get when they use the calendar's.
    pub default_reminders: Vec<Reminder>,
    /// The kinds of call its events can carry ([`Conference::GOOGLE_MEET`]).
    pub conference_types: Vec<String>,
}

impl Calendar {
    /// A calendar the person can read, shown, with nothing else said about it.
    pub fn new(id: CalendarId, account: AccountId, remote: impl Into<String>, summary: impl Into<String>) -> Self {
        Self {
            id,
            account,
            remote: remote.into(),
            summary: summary.into(),
            summary_override: None,
            details: None,
            zone: None,
            background: None,
            foreground: None,
            access: AccessRole::Reader,
            primary: false,
            selected: true,
            hidden: false,
            default_reminders: Vec::new(),
            conference_types: Vec::new(),
        }
    }

    /// The name it shows under: the person's own for it, else its own.
    pub fn title(&self) -> &str {
        self.summary_override.as_deref().filter(|name| !name.trim().is_empty()).unwrap_or(&self.summary)
    }

    /// The zone its events without one of their own count their times and series in.
    pub fn time_zone(&self) -> Option<TimeZone> {
        self.zone.as_deref().and_then(zone_named)
    }

    /// Events can be added to it and changed on it.
    pub fn is_writable(&self) -> bool {
        self.access >= AccessRole::WriterWithoutPrivate
    }

    /// Shown in the calendar: picked, and in the list.
    pub fn is_shown(&self) -> bool {
        self.selected && !self.hidden
    }

    /// Can be taken off its account's list: someone else's calendar, a shared or a public one.
    /// The account's own calendars stay in it.
    pub fn is_removable(&self) -> bool {
        !self.primary && self.access != AccessRole::Owner
    }

    pub fn can_add_google_meet(&self) -> bool {
        self.conference_types.iter().any(|kind| kind == Conference::GOOGLE_MEET)
    }
}

/// What the person may do with a calendar, weakest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccessRole {
    None,
    /// Busy times only, no details.
    FreeBusyReader,
    Reader,
    /// Writes events but can't see private ones' details.
    WriterWithoutPrivate,
    Writer,
    Owner,
}

/// A calendar service's colours for events and calendars, by its ids for them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Palette {
    pub events: BTreeMap<String, Swatch>,
    pub calendars: BTreeMap<String, Swatch>,
}

/// A colour and the colour of text on it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Swatch {
    /// `#a4bdfc`.
    pub background: String,
    pub foreground: String,
}

impl Palette {
    /// Event colours in the service's order.
    pub fn event_colors(&self) -> Vec<(&str, &Swatch)> {
        in_order(&self.events)
    }

    /// Calendar colours in the service's order.
    pub fn calendar_colors(&self) -> Vec<(&str, &Swatch)> {
        in_order(&self.calendars)
    }

    /// The calendar colour `calendar` has, by its id, whatever its letters' case; none while it
    /// has one of its own this palette hasn't, or none at all.
    pub fn calendar_color(&self, calendar: &Calendar) -> Option<&str> {
        let background = calendar.background.as_deref()?;
        let mut colors = self.calendars.iter();
        colors.find(|(_, swatch)| swatch.background.eq_ignore_ascii_case(background)).map(|(id, _)| id.as_str())
    }
}

/// `colors` in the service's order: its ids are numbers.
fn in_order(colors: &BTreeMap<String, Swatch>) -> Vec<(&str, &Swatch)> {
    let mut colors: Vec<(&str, &Swatch)> = colors.iter().map(|(id, swatch)| (id.as_str(), swatch)).collect();
    colors.sort_by_key(|(id, _)| (id.parse::<u64>().unwrap_or(u64::MAX), *id));
    colors
}

/// An account's calendar settings that Ore follows. How the calendar looks (the first day of the
/// week, weekends, declined events) is this machine's own, in Ore's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Settings {
    /// How long an event made without an end lasts, in minutes.
    pub default_event_minutes: u32,
    /// Reminders only for events the person said yes or maybe to.
    pub reminds_answered_only: bool,
    /// A video call for each event the person makes with guests.
    pub adds_calls: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { default_event_minutes: 60, reminds_answered_only: false, adds_calls: false }
    }
}
