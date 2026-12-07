//! Finding a time for an event and its guests: whom to ask about and over which day, how long a
//! time to look for and in which hours, when the person themselves is busy, and the event moved to
//! the time chosen. The person's own time comes from their calendars here; the guests' from their
//! calendar services ([`BusyQuery`]), which count the event's own time as busy until it moves.

use std::ops::Range;

use jiff::SignedDuration;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::Draft;
use crate::busy::{BusyQuery, FreeBusy, busy_times};
use crate::event::Attendee;
use crate::occurrence::Occurrence;
use crate::store::CalendarStore;
use crate::time::{EventTime, Window};

/// The shortest time looked for: a quarter of an hour.
const SHORTEST: SignedDuration = SignedDuration::from_mins(15);

impl Draft {
    /// The guests whose calendar services are asked when they are busy: everyone listed but the
    /// person and the rooms.
    pub fn guests_to_ask(&self) -> impl Iterator<Item = &Attendee> {
        self.guests().filter(|guest| !guest.resource)
    }

    /// Asking when the guests to ask are busy on `day`, read in `zone`.
    pub fn busy_query(&self, day: Date, zone: &TimeZone) -> BusyQuery {
        BusyQuery {
            people: self.guests_to_ask().map(|guest| guest.email.clone()).collect(),
            window: Window::days(day, day, zone),
        }
    }

    /// The time the event was saved at, which its guests' calendars show them busy with: moving it
    /// frees that time. None for a new event.
    pub fn saved_window(&self, zone: &TimeZone) -> Option<Window> {
        self.occurrence.as_ref().map(|_| self.original.time.window(zone))
    }

    /// When the person is busy within `window`, as their own calendars here say ([`own
    /// occurrences`](CalendarStore::own_occurrences)): everything that takes their time but this
    /// event, wherever it is copied.
    pub fn my_busy(&self, store: &CalendarStore, window: Window, zone: &TimeZone) -> FreeBusy {
        let others: Vec<Occurrence> =
            store.own_occurrences(window, zone).into_iter().filter(|occurrence| !self.is_edited(occurrence)).collect();
        FreeBusy::Busy(busy_times(&others, window, zone))
    }

    /// How long a time to look for: the event's own length, at least a quarter of an hour; for an
    /// all-day event, as long as its account's events usually are, as it is given a time once one
    /// is chosen.
    pub fn length_to_find(&self, store: &CalendarStore) -> SignedDuration {
        match &self.event.time {
            EventTime::AllDay { .. } => {
                let settings =
                    self.calendar(store).map(|calendar| store.settings(calendar.account)).unwrap_or_default();
                SignedDuration::from_mins(settings.default_event_minutes.into()).max(SHORTEST)
            }
            EventTime::Timed { start, end, .. } => end.duration_since(*start).max(SHORTEST),
        }
    }

    /// The hours of `day` to show, read in `zone`: the `working` ones (from 9 to 17, say), widened
    /// to take in the part of `day` a timed event takes, to midnight at either end when it runs on
    /// from the day before or into the next.
    pub fn hours_on(&self, day: Date, working: Range<i8>, zone: &TimeZone) -> Range<i8> {
        let (mut first, mut last) = (working.start, working.end);
        if let EventTime::Timed { start, end, .. } = &self.event.time {
            let (from, to) = (zone.to_datetime(*start), zone.to_datetime(*end));
            let takes_part = from.date() <= day && to.date() >= day && Window::days(day, day, zone).start < *end;
            if takes_part {
                first = first.min(if from.date() < day { 0 } else { from.hour() });
                let past = i8::from(to.minute() > 0 || to.second() > 0);
                last = last.max(if to.date() > day { 24 } else { to.hour() + past });
            }
        }
        let first = first.clamp(0, 23);
        first..last.clamp(first + 1, 24)
    }

    /// Moves the event to `slot`: a timed event keeps the zones it was written in; an all-day one
    /// is given that time, written in `zone`.
    pub fn move_to(&mut self, slot: Window, zone: &TimeZone) {
        let time = match &self.event.time {
            EventTime::Timed { zone: start_zone, end_zone, .. } => EventTime::Timed {
                start: slot.start,
                end: slot.end,
                zone: start_zone.clone(),
                end_zone: end_zone.clone(),
            },
            EventTime::AllDay { .. } => EventTime::timed(slot.start, slot.end, zone.iana_name()),
        };
        self.set_time(time, zone);
    }

    /// Whether the event is at `slot`, a time found for it.
    pub fn is_at(&self, slot: Window) -> bool {
        matches!(self.event.time, EventTime::Timed { start, end, .. } if start == slot.start && end == slot.end)
    }

    /// Whether `occurrence` is the one this draft edits, or a copy of it on another of the
    /// person's calendars: the same event, by its UID, at the same place in its series.
    fn is_edited(&self, occurrence: &Occurrence) -> bool {
        let Some(id) = &self.occurrence else { return false };
        if occurrence.is(id) {
            return true;
        }
        let Some(uid) = self.original.uid.as_deref().filter(|uid| !uid.is_empty()) else { return false };
        let place = id.instance.unwrap_or_else(|| self.original.time.instance_start());
        occurrence.event.uid.as_deref() == Some(uid)
            && occurrence.instance.unwrap_or_else(|| occurrence.time.instance_start()) == place
    }
}

#[cfg(test)]
mod tests;
