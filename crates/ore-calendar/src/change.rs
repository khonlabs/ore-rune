//! Edits to events and to calendars in an account's list, kept as what they change rather than as
//! where they leave them. An edit is sent as only the fields it names, so a field someone changed
//! elsewhere meanwhile keeps their change; and a guest added or taken off is a change to whatever
//! guest list the calendar holds by then, so guests someone else added stay.

use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::sync::Arc;

use crate::calendar::Calendar;
use crate::event::{
    Attendee, Availability, Conference, Event, GuestPermissions, Reminder, Reminders, Series, Visibility,
};
use crate::recurrence::Recurrence;
use crate::time::EventTime;

/// The fields an edit changes, each None when it leaves that field as it was.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventChanges {
    pub title: Option<String>,
    pub details: Option<String>,
    pub location: Option<String>,
    pub time: Option<EventTime>,
    pub availability: Option<Availability>,
    pub visibility: Option<Visibility>,
    pub color: Option<ColorChange>,
    pub reminders: Option<Reminders>,
    pub conference: Option<ConferenceChange>,
    pub guests: Option<GuestChanges>,
    pub guest_permissions: Option<GuestPermissions>,
    /// Only a single event or a series as a whole repeats or stops: an instance of a series
    /// ignores it.
    pub recurrence: Option<RecurrenceChange>,
}

/// The colour an event is drawn in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColorChange {
    /// Its calendar's.
    Calendar,
    /// One of the calendar's event colours, by its id in the [`Palette`](crate::Palette).
    Palette(Arc<str>),
}

/// The call an event carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConferenceChange {
    /// A Google Meet call, asked for under `request_id` so that asking again gets the same call.
    AddGoogleMeet {
        request_id: String,
    },
    Remove,
}

/// Whether an event repeats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecurrenceChange {
    Repeats(Recurrence),
    /// It happens once: a series stops repeating, and its instances changed on their own go.
    Once,
}

impl EventChanges {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Whether only the time changes: the event is moved, nothing else said about it changes.
    pub fn only_moves(&self) -> bool {
        self.time.is_some() && Self { time: None, ..self.clone() }.is_empty()
    }

    /// Whether the guests would want to hear of it: what they see of the event, when it is, how to
    /// join, or who else comes changes.
    pub fn concerns_guests(&self) -> bool {
        self.title.is_some()
            || self.details.is_some()
            || self.location.is_some()
            || self.time.is_some()
            || self.conference.is_some()
            || self.guests.is_some()
            || self.recurrence.is_some()
    }

    /// `event` with these changes made.
    pub fn applied_to(&self, event: &Event) -> Event {
        let mut changed = event.clone();
        if let Some(title) = &self.title {
            changed.title.clone_from(title);
        }
        if let Some(details) = &self.details {
            changed.details.clone_from(details);
        }
        if let Some(location) = &self.location {
            changed.location.clone_from(location);
        }
        if let Some(time) = &self.time {
            changed.time = time.clone();
            changed.end_unspecified = false;
        }
        if let Some(availability) = self.availability {
            changed.availability = availability;
        }
        if let Some(visibility) = self.visibility {
            changed.visibility = visibility;
        }
        if let Some(color) = &self.color {
            changed.color = match color {
                ColorChange::Calendar => None,
                ColorChange::Palette(id) => Some(id.clone()),
            };
        }
        if let Some(reminders) = &self.reminders {
            changed.reminders = reminders.clone();
        }
        if let Some(conference) = &self.conference {
            changed.conference = match conference {
                ConferenceChange::AddGoogleMeet { request_id } => {
                    Some(Box::new(Conference::new_google_meet(request_id)))
                }
                ConferenceChange::Remove => None,
            };
        }
        if let Some(guests) = &self.guests {
            changed.attendees = guests.applied_to(&event.attendees);
        }
        if let Some(permissions) = self.guest_permissions {
            changed.guest_permissions = permissions;
        }
        if let Some(recurrence) = &self.recurrence
            && !matches!(event.series, Series::Instance { .. })
        {
            changed.series = match recurrence {
                RecurrenceChange::Repeats(recurrence) => Series::Recurring(recurrence.clone()),
                RecurrenceChange::Once => Series::Single,
            };
        }
        changed
    }

    /// What turns `original` into `edited`. A call is only added or taken off: a call that changed
    /// its link isn't a change an edit makes, and only a call asked for under a request id can be
    /// added, since a calendar makes calls only when asked.
    pub fn between(original: &Event, edited: &Event) -> Self {
        let differs = |a: &str, b: &str| (a != b).then(|| b.to_owned());
        let color = (original.color != edited.color).then(|| match &edited.color {
            None => ColorChange::Calendar,
            Some(id) => ColorChange::Palette(id.clone()),
        });
        let conference = match (&original.conference, &edited.conference) {
            (None, Some(added)) => {
                added.request_id.clone().map(|request_id| ConferenceChange::AddGoogleMeet { request_id })
            }
            (Some(_), None) => Some(ConferenceChange::Remove),
            (None, None) | (Some(_), Some(_)) => None,
        };
        let guests = GuestChanges::between(&original.attendees, &edited.attendees);
        let recurrence = match (&original.series, &edited.series) {
            (Series::Recurring(before), Series::Recurring(after)) if before == after => None,
            (Series::Single | Series::Recurring(_), Series::Recurring(after)) => {
                Some(RecurrenceChange::Repeats(after.clone()))
            }
            (Series::Recurring(_), Series::Single) => Some(RecurrenceChange::Once),
            _ => None,
        };
        Self {
            title: differs(&original.title, &edited.title),
            details: differs(&original.details, &edited.details),
            location: differs(&original.location, &edited.location),
            time: (original.time != edited.time).then(|| edited.time.clone()),
            availability: (original.availability != edited.availability).then_some(edited.availability),
            visibility: (original.visibility != edited.visibility).then_some(edited.visibility),
            color,
            reminders: (original.reminders != edited.reminders).then(|| edited.reminders.clone()),
            conference,
            guests: (!guests.is_empty()).then_some(guests),
            guest_permissions: (original.guest_permissions != edited.guest_permissions)
                .then_some(edited.guest_permissions),
            recurrence,
        }
    }

    /// Whether nothing would put `event` back as it was once its calendar has these changes. Guests
    /// invited again lose their answers, a call taken off is gone for good, a call put over another
    /// loses the other, and a series that stopped repeating has lost its instances changed on their
    /// own.
    pub(crate) fn is_for_good(&self, event: &Event) -> bool {
        self.guests.is_some()
            || match &self.conference {
                Some(ConferenceChange::Remove) => true,
                Some(ConferenceChange::AddGoogleMeet { .. }) => event.conference.is_some(),
                None => false,
            }
            || (self.recurrence == Some(RecurrenceChange::Once) && matches!(event.series, Series::Recurring(_)))
    }

    /// The edit that takes these changes back off `event` once its calendar has them; None when
    /// nothing would put it back as it was ([`is_for_good`](Self::is_for_good)).
    pub fn reverting(&self, event: &Event) -> Option<Self> {
        if self.is_for_good(event) {
            return None;
        }
        let reverting = Self::between(&self.applied_to(event), event);
        (!reverting.is_empty()).then_some(reverting)
    }
}

/// Guests added and taken off, and guests who become optional or required. Emails are matched
/// without regard to case, as calendars match them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuestChanges {
    pub added: Vec<Attendee>,
    /// Lowercased emails.
    pub removed: BTreeSet<String>,
    /// Lowercased email → whether the guest is optional.
    pub optional: BTreeMap<String, bool>,
}

impl GuestChanges {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.optional.is_empty()
    }

    /// `attendees` with these changes made: a guest added who is already there stays as they were.
    pub fn applied_to(&self, attendees: &[Attendee]) -> Vec<Attendee> {
        let mut changed: Vec<Attendee> = attendees
            .iter()
            .filter(|attendee| !self.removed.contains(&attendee.email.to_lowercase()))
            .cloned()
            .collect();
        for added in &self.added {
            if !changed.iter().any(|attendee| attendee.is(&added.email)) {
                changed.push(added.clone());
            }
        }
        for attendee in &mut changed {
            if let Some(&optional) = self.optional.get(&attendee.email.to_lowercase()) {
                attendee.optional = optional;
            }
        }
        changed
    }

    /// What turns the guest list `original` into `edited`.
    pub fn between(original: &[Attendee], edited: &[Attendee]) -> Self {
        let find = |list: &[Attendee], email: &str| list.iter().find(|attendee| attendee.is(email)).cloned();
        let added = edited.iter().filter(|guest| find(original, &guest.email).is_none()).cloned().collect();
        let removed = original
            .iter()
            .filter(|guest| find(edited, &guest.email).is_none())
            .map(|guest| guest.email.to_lowercase())
            .collect();
        let optional = edited
            .iter()
            .filter_map(|guest| {
                let before = find(original, &guest.email)?;
                (before.optional != guest.optional).then(|| (guest.email.to_lowercase(), guest.optional))
            })
            .collect();
        Self { added, removed, optional }
    }
}

/// A change to how a calendar shows in its account's list: the account's own settings for it, the
/// same on every device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalendarListChange {
    Selected(bool),
    Color {
        background: String,
        foreground: String,
    },
    /// The person's own name for it; None goes back to the calendar's own.
    Name(Option<String>),
    /// Left out of the list, and so not shown either; or put back in it, shown.
    Hidden(bool),
    DefaultReminders(Vec<Reminder>),
}

impl CalendarListChange {
    /// Whether this, made after `earlier`, leaves nothing of it: a later change of the same
    /// setting replaces an earlier one not sent yet.
    pub fn replaces(&self, earlier: &Self) -> bool {
        mem::discriminant(self) == mem::discriminant(earlier)
    }

    pub fn applied_to(&self, calendar: &Calendar) -> Calendar {
        let mut changed = calendar.clone();
        match self {
            Self::Selected(selected) => changed.selected = *selected,
            Self::Color { background, foreground } => {
                changed.background = Some(background.clone());
                changed.foreground = Some(foreground.clone());
            }
            Self::Name(name) => changed.summary_override.clone_from(name),
            Self::Hidden(hidden) => {
                changed.hidden = *hidden;
                changed.selected = !hidden;
            }
            Self::DefaultReminders(reminders) => changed.default_reminders.clone_from(reminders),
        }
        changed
    }
}

#[cfg(test)]
mod tests;
