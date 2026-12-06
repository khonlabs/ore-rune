//! What Ore asks of an account's calendar service, whatever it is: a [`CalendarSession`]. The
//! account's calendar list is read whole, with the service's colours and the account's settings;
//! a calendar's events a page at a time, by an [`EventRead`]: the weeks around today first, then
//! everything from a year back on, then only what changed since. Changes made here reach the
//! service one call at a time ([`CalendarSession::perform`]).

use jiff::Timestamp;
use ore_calendar::request::Answer;
use ore_calendar::store::{CalendarList, Call};
use ore_calendar::{Calendar, Event, EventId, Palette, Settings, Window};
use ore_core::ServerError;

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

    /// Asks the service to do what `call` asks: its copies of what it changed.
    fn perform(&mut self, call: &Call) -> Result<Answer, CallError>;
}

/// Which of a calendar's events a read asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventRead {
    /// Those that touch `Window`: a first look at the weeks the person sees, before the rest.
    Between(Window),
    /// Every one that ends after `Timestamp`, ending with a token for what changes next.
    Since(Timestamp),
    /// What changed since the token was given.
    Changes(String),
}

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
