//! The work an account's worker does for its calendars: one [`Job`] at a time through the account's
//! calendar session ([`run`]), what came of it handed back as [`Done`] for the store.

use ore_calendar::busy::{BusyQuery, BusyTimes};
use ore_calendar::request::{Answer, Outcome};
use ore_calendar::store::{CalendarList, Call};
use ore_calendar::sync::EventRead;
use ore_calendar::{Calendar, CalendarId, Palette, Settings};
use ore_core::ServerError;

use super::{CalendarSession, CallError, EventsRead};
use crate::reach::{Reach, in_turn};

/// One job for an account's worker, with what it needs from the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    /// Read the calendar list: what changed in it since the token `since`; or, for none, all the
    /// service has of the account beside its events, the list with its colours and settings.
    List { since: Option<String> },
    /// Hand these calls over, in turn, as the store claimed them.
    Perform(Vec<Call>),
    /// Read a page of `calendar`'s events by `read`: the one `page` names, or the first.
    Read { calendar: Box<Calendar>, read: EventRead, page: Option<String> },
    /// Read the first page of each of these, a calendar's each.
    ReadTogether(Vec<Reading>),
    /// Put the calendar the service knows by `remote` on the account's list.
    Subscribe { remote: String },
    /// Ask when the people of `query` are busy.
    Busy { query: BusyQuery },
}

/// A calendar's events to read, from the first page on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub calendar: Calendar,
    pub read: EventRead,
}

/// What reading the first page of `calendar`'s events by `read` came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub calendar: CalendarId,
    pub read: EventRead,
    pub result: Result<EventsRead, ServerError>,
}

/// What came of a job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    /// The calendar list, read `whole`, with the service's colours and the account's settings, or as
    /// far as it changed.
    Listed {
        whole: bool,
        result: Result<AccountRead, ServerError>,
    },
    Performed(Performed),
    /// A page of `calendar`'s events, read by `read`.
    Read {
        calendar: CalendarId,
        read: EventRead,
        result: Result<EventsRead, ServerError>,
    },
    /// The first pages of these calendars' events, in the order they were asked for: one that failed
    /// says why in its place. Failed when they couldn't be asked for together, all then unread.
    ReadTogether(Result<Vec<Read>, ServerError>),
    /// The calendar asked for by `remote`, as the account's list has it now.
    Subscribed {
        remote: String,
        result: Result<Box<Calendar>, ServerError>,
    },
    /// When the people `query` asked about are busy.
    Busy {
        query: BusyQuery,
        result: Result<BusyTimes, ServerError>,
    },
}

/// What the service has of the account beside its events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRead {
    pub calendars: CalendarList,
    /// None when not asked for, or when the service wouldn't say this time: the account's stay as
    /// they are.
    pub palette: Option<Palette>,
    /// As the palette.
    pub settings: Option<Settings>,
}

/// How the service answered the calls handed over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Performed {
    /// Every call, answered, in the order they were handed over.
    pub answers: Vec<(Call, Outcome)>,
    /// What stopped the job short, or may have: what it left undone is asked again later.
    pub failure: Option<ServerError>,
}

/// Does `job` through `session`.
pub fn run(session: &mut dyn CalendarSession, job: Job) -> Done {
    match job {
        Job::List { since } => Done::Listed { whole: since.is_none(), result: list(session, since.as_deref()) },
        Job::Perform(calls) => Done::Performed(perform(session, calls)),
        Job::Read { calendar, read, page } => {
            let result = session.events(&calendar, &read, page.as_deref());
            Done::Read { calendar: calendar.id, read, result }
        }
        Job::ReadTogether(reads) => {
            let results = session.events_of(&reads);
            let read =
                |(Reading { calendar, read }, result): (Reading, _)| Read { calendar: calendar.id, read, result };
            Done::ReadTogether(results.map(|results| reads.into_iter().zip(results).map(read).collect()))
        }
        Job::Subscribe { remote } => {
            let result = session.subscribe(&remote).map(Box::new);
            Done::Subscribed { remote, result }
        }
        Job::Busy { query } => {
            let result = session.busy(&query);
            Done::Busy { query, result }
        }
    }
}

/// What changed in the account's calendar list since the token `since`; for none, all of it, with
/// its colours and settings. A service that won't give those, but goes on serving, leaves the
/// account's as they are rather than failing the list.
fn list(session: &mut dyn CalendarSession, since: Option<&str>) -> Result<AccountRead, ServerError> {
    let calendars = session.calendars(since)?;
    if since.is_some() {
        return Ok(AccountRead { calendars, palette: None, settings: None });
    }
    let palette = unless_refused(session.palette())?;
    let settings = unless_refused(session.settings())?;
    Ok(AccountRead { calendars, palette, settings })
}

/// What `result` gave, None when the service wouldn't give it; a failure only when it stops
/// everything.
fn unless_refused<T>(result: Result<T, ServerError>) -> Result<Option<T>, ServerError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.stops_all() => Err(error),
        Err(_) => Ok(None),
    }
}

/// Hands `calls` over in turn, going on past one the service fails at alone ([`Reach`]).
fn perform(session: &mut dyn CalendarSession, calls: Vec<Call>) -> Performed {
    let mut reach = Reach::Held;
    let answers = in_turn(calls, &mut reach, || Outcome::Unreachable, |call| outcome(session.perform(call)));
    Performed { answers, failure: reach.failure() }
}

/// How the service answered a call; a failure only when it stops everything. An answer Ore
/// couldn't read is trouble: asked again, it may read.
fn outcome(answer: Result<Answer, CallError>) -> Result<Outcome, ServerError> {
    match answer {
        Ok(answer) => Ok(Outcome::Done(answer)),
        Err(CallError::Gone) => Ok(Outcome::Gone),
        Err(CallError::Trouble(why) | CallError::Server(ServerError::Garbled(why))) => Ok(Outcome::Trouble(why)),
        Err(CallError::Server(ServerError::Refused(why))) => Ok(Outcome::Refused(why)),
        Err(CallError::Server(error)) => Err(error),
    }
}

#[cfg(test)]
mod tests;
