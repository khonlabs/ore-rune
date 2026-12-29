//! What Ore asks of an account's calendar service, whatever it is: a [`CalendarSession`]. The
//! account's calendar list is read whole, with the service's colours and the account's settings,
//! now and then ([`WHOLE_EVERY`]), and by what changed in it otherwise; a calendar's events a page
//! at a time, by an [`EventRead`]: the weeks around today first, then everything from a year back
//! on, then only what changed since. What is short to read of many calendars is asked for together
//! ([`CalendarSession::events_of`]), so that an account with dozens is in step as soon as one with
//! two. Changes made here reach the service one call at a time
//! ([`CalendarSession::perform`]). A calendar the person adds by its id is put on the list at once,
//! the person waiting on the answer ([`CalendarSession::subscribe`]), as they wait on when the
//! people an event invites are busy ([`CalendarSession::busy`]).
//!
//! The account's worker holds its calendar session and does one [`Job`] at a time ([`run`]);
//! [`Syncing`] stands between the account's calendar state machine ([`ore_calendar::sync`]) and
//! the store: what each job takes from the store, and what its result does to it.

use ore_calendar::busy::{BusyQuery, BusyTimes};
use ore_calendar::request::Answer;
use ore_calendar::store::{CalendarList, Call};
use ore_calendar::sync::EventRead;
use ore_calendar::{Calendar, Event, EventId, Palette, Settings};
use ore_core::ServerError;

mod job;
mod syncing;

pub use job::{AccountRead, Done, Job, Performed, Read, Reading, run};
pub use syncing::{Syncing, WHOLE_EVERY};

/// A connection to an account's calendar service, held by the account's worker: each call is made
/// on it, one at a time.
pub trait CalendarSession: Send {
    /// The account's calendar list: what changed in it since `token`, or all of it for none, or for
    /// a token the service no longer takes. The calendars carry no ids of the store's: it gives
    /// them their ids and account.
    fn calendars(&mut self, token: Option<&str>) -> Result<CalendarList, ServerError>;

    /// The service's colours for events and calendars.
    fn palette(&mut self) -> Result<Palette, ServerError>;

    /// The account's settings that the calendar follows.
    fn settings(&mut self) -> Result<Settings, ServerError>;

    /// A page of `calendar`'s events by `read`: the first for no `page`, else the one `page` names.
    fn events(&mut self, calendar: &Calendar, read: &EventRead, page: Option<&str>) -> Result<EventsRead, ServerError>;

    /// The first page of each of `reads`, as [`events`](Self::events) gives it, in their order: at
    /// once, where the service can be asked so. One that fails alone fails in its place; it all fails
    /// when the asking did.
    fn events_of(&mut self, reads: &[Reading]) -> Result<Vec<Result<EventsRead, ServerError>>, ServerError> {
        Ok(reads.iter().map(|Reading { calendar, read }| self.events(calendar, read, None)).collect())
    }

    /// Asks the service to do what `call` asks: its copies of what it changed.
    fn perform(&mut self, call: &Call) -> Result<Answer, CallError>;

    /// Puts the calendar the service knows by `remote` on the account's list, shown with its events:
    /// the calendar as listed, with no ids of the store's. One the service has none by, or none the
    /// account may see, is refused ([`NOT_FOUND`]); one on the list already is shown again.
    fn subscribe(&mut self, remote: &str) -> Result<Calendar, ServerError>;

    /// When each of the people `query` asks about is busy over its window, by the id they were asked
    /// by: someone whose time the service doesn't show the account is
    /// [`Unknown`](ore_calendar::busy::FreeBusy::Unknown). Refused, rather than stopping the
    /// calendars, when the person didn't let Ore see it.
    fn busy(&mut self, query: &BusyQuery) -> Result<BusyTimes, ServerError>;
}

/// Why a calendar asked for by its id isn't added, when the service has none the account may see by
/// it: the same whatever the service, said to the person.
pub const NOT_FOUND: &str = "There’s no calendar with that ID, or it isn’t shared with you.";

/// What a read of a calendar's events gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventsRead {
    Page {
        events: Vec<Event>,
        /// Rows the service deleted: a single event, a whole series, or one instance's own row.
        removed: Vec<EventId>,
        next: Next,
    },
    /// The token of an [`EventRead::Changes`] no longer works: the calendar is to be read whole
    /// again.
    Expired,
}

/// Where a read goes after a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// On to the page this names.
    Page(String),
    /// Nowhere: that was the last page. A read of [`EventRead::Since`] or [`EventRead::Changes`]
    /// ends with the token what changes next is read from.
    End { token: Option<String> },
}

/// Why a call wasn't carried out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallError {
    /// The event, or its calendar, isn't there any more: someone deleted it elsewhere.
    Gone,
    /// The service had trouble with it for now: it is asked again later.
    Trouble(String),
    Server(ServerError),
}

impl From<ServerError> for CallError {
    fn from(error: ServerError) -> Self {
        Self::Server(error)
    }
}
