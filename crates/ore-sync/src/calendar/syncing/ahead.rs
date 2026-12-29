//! Reading many calendars at once. A pass goes through an account's calendars one after another, and
//! most have nothing new: asked for one at a time, an account with dozens would wait for as many
//! answers. So the first of a pass's calendars that is short to read is asked for with those after
//! it ([`Job::ReadTogether`]), and their pages are held here until the pass comes to each, the state
//! machine none the wiser.
//!
//! A page held is let go once it may no longer be how things stand: before the calendars are listed
//! again or changes are handed over, and once the pass ends. When the asking fails as a whole there is
//! no telling at which calendar, so each is read on its own until a pass has come through.

use ore_calendar::store::Listing;
use ore_calendar::sync::{CalendarTask, EventRead, State};
use ore_calendar::{CalendarId, CalendarStore};
use ore_core::Timestamp;

use crate::calendar::{Job, Read, Reading};

/// How an account's calendars are read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Ahead {
    /// Those short to read together: `held` are the pages read of calendars the pass has yet to come to.
    Together { held: Vec<Read> },
    /// Each on its own.
    Apart,
}

impl Ahead {
    pub fn new() -> Self {
        Self::Together { held: Vec::new() }
    }

    /// The job that reads `first`, the calendar the pass in `state` is at, with those after it at
    /// `now` where they are short to read, too; `first` itself, when it is read alone.
    pub fn with_others(&self, first: Job, store: &CalendarStore, state: &State, now: Timestamp) -> Job {
        let (Self::Together { held }, Job::Read { calendar, read, page: None }) = (self, &first) else { return first };
        if !is_short(read) {
            return first;
        }
        let mut reads = vec![Reading { calendar: (**calendar).clone(), read: read.clone() }];
        for task in state.tasks() {
            let CalendarTask::Read { calendar, page: None } = task else { continue };
            let is_read = held.iter().any(|read| read.calendar == *calendar)
                || reads.iter().any(|reading| reading.calendar.id == *calendar);
            if let (false, Some(listing), Some(calendar)) =
                (is_read, store.listing(*calendar), store.calendar(*calendar))
            {
                let read = EventRead::of(listing, now);
                if is_short(&read) {
                    reads.push(Reading { calendar: calendar.clone(), read });
                }
            }
        }
        if reads.len() > 1 { Job::ReadTogether(reads) } else { first }
    }

    /// Holds `reads` until the pass comes to their calendars.
    pub fn hold(&mut self, reads: impl IntoIterator<Item = Read>) {
        if let Self::Together { held } = self {
            held.extend(reads);
        }
    }

    /// The page held of `calendar`, when it is the one its `listing` still calls for.
    pub fn take(&mut self, calendar: CalendarId, listing: Option<&Listing>) -> Option<Read> {
        let Self::Together { held } = self else { return None };
        let place = held.iter().position(|read| read.calendar == calendar)?;
        let read = held.swap_remove(place);
        let is_called_for = match (&read.read, listing) {
            (EventRead::Changes(token), Some(Listing::Read { token: now })) => token == now,
            (EventRead::Between(_), Some(Listing::Unread)) => true,
            _ => false,
        };
        is_called_for.then_some(read)
    }

    /// Lets go of the pages held.
    pub fn let_go(&mut self) {
        if let Self::Together { held } = self {
            held.clear();
        }
    }
}

/// Whether `read` is mostly of a page or less: the weeks around now, or what changed.
fn is_short(read: &EventRead) -> bool {
    matches!(read, EventRead::Between(_) | EventRead::Changes(_))
}
