//! Google Calendar, through its API: the calendar session of a Google account, which people sign
//! in to with the client Ore is at Google ([`crate::google::client`]), as they do to Gmail.
//!
//! The account's calendar list is read whole the first time, and then what changed in it since, by
//! the token the last read ended with ([`api`]). Each calendar's events are read a page at a time:
//! series whole, with the instances changed or cancelled on their own beside them, which is how the
//! calendar keeps them ([`mapping`]). A read of what changed lists what was deleted too, and one
//! whose token has run out says so, for the calendar to be read whole again. The first pages of many
//! calendars are read in one request ([`batch`](crate::google::batch)). One shared for its free
//! and busy times alone is read only so far ahead ([`free_busy`]). Changes made here are
//! carried out one call at a time ([`performing`]), each written as only what it changes
//! ([`body`]). A calendar added by its id is put on the list shown; one already there is shown
//! again. When people are busy is asked of as many at a time as Google Calendar answers for.

mod api;
mod body;
mod free_busy;
mod mapping;
mod performing;
mod resources;
#[cfg(test)]
pub(crate) mod testing;

use std::sync::Arc;

use jiff::Timestamp;
use ore_calendar::busy::{BusyQuery, BusyTimes};
use ore_calendar::request::Answer;
use ore_calendar::store::{CalendarList, Call};
use ore_calendar::sync::EventRead;
use ore_calendar::{Calendar, Palette, Settings};
use ore_core::ServerError;
use ore_net::Http;
use ore_oauth::AccessTokens;

use crate::Timer;
use crate::calendar::{CalendarSession, CallError, EventsRead, Next, Reading};
use api::{Api, BUSY_PER_QUERY, Events, Reply};
use free_busy::Asking;
use mapping::Mapped;

/// A Google account's calendars: what its calendar sessions ask Google Calendar's API through,
/// carrying one access token and spending from one allowance of the account's quota between them.
#[derive(Clone)]
pub struct GoogleCalendarAccount {
    api: Api,
}

impl GoogleCalendarAccount {
    /// The account whose requests go through `http` with the access tokens `tokens` hands out (the
    /// same as its Gmail sessions'), keeping to its quota at Google Calendar by `timer`.
    pub fn new(http: Arc<dyn Http>, tokens: Arc<AccessTokens>, timer: Arc<dyn Timer>) -> Self {
        Self { api: Api::new(http, tokens, timer) }
    }

    /// A session with the account's calendars. Making one does no work: it asks Google Calendar
    /// with its first call.
    pub fn session(&self) -> GoogleCalendarSession {
        GoogleCalendarSession { api: self.api.clone() }
    }
}

/// A session with a Google account's calendars.
pub struct GoogleCalendarSession {
    api: Api,
}

impl GoogleCalendarSession {
    /// The account's calendar list since `token`, or all of it for none; none when Google Calendar
    /// no longer takes `token`.
    fn list(&self, token: Option<&str>) -> Result<Option<CalendarList>, ServerError> {
        let mut list = CalendarList { complete: token.is_none(), ..CalendarList::default() };
        let mut page = None;
        loop {
            let read = match self.api.calendar_list(token, page.as_deref())? {
                Reply::Done(read) => read,
                Reply::Gone if token.is_some() => return Ok(None),
                Reply::Gone | Reply::Conflict => {
                    return Err(ServerError::Garbled("Google Calendar has no calendar list.".to_owned()));
                }
            };
            for entry in read.items {
                if entry.deleted {
                    list.removed.push(entry.id);
                } else {
                    list.calendars.push(mapping::calendar(entry));
                }
            }
            match read.next_page_token {
                Some(next) => page = Some(next),
                None => {
                    list.token = read.next_sync_token;
                    return Ok(Some(list));
                }
            }
        }
    }
}

impl CalendarSession for GoogleCalendarSession {
    fn calendars(&mut self, token: Option<&str>) -> Result<CalendarList, ServerError> {
        match self.list(token)? {
            Some(list) => Ok(list),
            // The token ran out: the list is read whole again.
            None => {
                self.list(None)?.ok_or_else(|| ServerError::Garbled("Google Calendar has no calendar list.".to_owned()))
            }
        }
    }

    fn palette(&mut self) -> Result<Palette, ServerError> {
        Ok(mapping::palette(self.api.colors()?))
    }

    fn settings(&mut self) -> Result<Settings, ServerError> {
        let mut items = Vec::new();
        let mut page = None;
        loop {
            let read = self.api.settings(page.as_deref())?;
            items.extend(read.items);
            match read.next_page_token {
                Some(next) => page = Some(next),
                None => return Ok(mapping::settings(&items)),
            }
        }
    }

    fn events(&mut self, calendar: &Calendar, read: &EventRead, page: Option<&str>) -> Result<EventsRead, ServerError> {
        match free_busy::asking(calendar, read, page.is_none(), self.api.now()) {
            Asking::Whole => Ok(EventsRead::Expired),
            Asking::Of(asked) => page_of(calendar, read, None, self.api.events(&calendar.remote, &asked, page)?),
            Asking::Until { read: asked, until } => {
                page_of(calendar, read, Some(until), self.api.events(&calendar.remote, &asked, page)?)
            }
        }
    }

    fn events_of(&mut self, reads: &[Reading]) -> Result<Vec<Result<EventsRead, ServerError>>, ServerError> {
        let now = self.api.now();
        // What to ask of each calendar, and how far it goes; none when nothing is to be asked of it.
        let asking: Vec<Option<(EventRead, Option<Timestamp>)>> = reads
            .iter()
            .map(|Reading { calendar, read }| match free_busy::asking(calendar, read, true, now) {
                Asking::Whole => None,
                Asking::Of(asked) => Some((asked, None)),
                Asking::Until { read, until } => Some((read, Some(until))),
            })
            .collect();
        let asked = reads.iter().zip(&asking).filter_map(|(reading, asked)| {
            let (asked, _) = asked.as_ref()?;
            Some((reading.calendar.remote.as_str(), asked))
        });
        let mut answers = self.api.events_of(&asked.collect::<Vec<_>>())?.into_iter();
        let answered = reads.iter().zip(asking).map(|(Reading { calendar, read }, asked)| match asked {
            None => Ok(EventsRead::Expired),
            Some((_, until)) => page_of(calendar, read, until, answers.next().ok_or_else(unanswered)??),
        });
        Ok(answered.collect())
    }

    fn subscribe(&mut self, remote: &str) -> Result<Calendar, ServerError> {
        let entry = match self.api.subscribe(&body::subscription(remote))? {
            Reply::Done(entry) => entry,
            // On the list already, perhaps hidden from it: shown there again.
            Reply::Conflict => match self.api.patch_calendar(remote, &body::shown())? {
                Reply::Done(entry) => entry,
                Reply::Gone | Reply::Conflict => return Err(not_found()),
            },
            Reply::Gone => return Err(not_found()),
        };
        Ok(mapping::calendar(entry))
    }

    fn perform(&mut self, call: &Call) -> Result<Answer, CallError> {
        performing::perform(&self.api, call)
    }

    fn busy(&mut self, query: &BusyQuery) -> Result<BusyTimes, ServerError> {
        let mut times = BusyTimes::new();
        for people in query.people.chunks(BUSY_PER_QUERY) {
            let answer = self.api.free_busy(&body::free_busy(people, query.window))?;
            times.extend(mapping::busy(people, &answer)?);
        }
        Ok(times)
    }
}

/// What Google Calendar `listed` for a page of `calendar`'s events by `read`, which goes no further
/// than `until`, when there is an `until`.
fn page_of(
    calendar: &Calendar,
    read: &EventRead,
    until: Option<Timestamp>,
    listed: Events,
) -> Result<EventsRead, ServerError> {
    let listed = match listed {
        Events::Page(listed) => listed,
        Events::Expired => return Ok(EventsRead::Expired),
        Events::Missing => {
            return Err(ServerError::Refused(format!(
                "Google Calendar no longer has the calendar “{}”.",
                calendar.title()
            )));
        }
    };
    let (mut events, mut removed) = (Vec::new(), Vec::new());
    for event in listed.items {
        match mapping::event(calendar.id, event)? {
            Mapped::Event(event) => events.push(*event),
            Mapped::Removed(id) => removed.push(id),
        }
    }
    let next = match (listed.next_page_token, read) {
        (Some(next), _) => Next::Page(next),
        (None, EventRead::Between(_) | EventRead::Past(_) | EventRead::Matching(_)) => Next::End { token: None },
        (None, EventRead::Since(_) | EventRead::Changes(_)) => match (until, listed.next_sync_token) {
            (Some(until), token) => Next::End { token: Some(free_busy::next_from(until, token)) },
            (None, Some(token)) => Next::End { token: Some(token) },
            (None, None) => return Err(unanswered()),
        },
    };
    Ok(EventsRead::Page { events, removed, next })
}

/// Why a read that Google Calendar ended without all of its answer failed.
fn unanswered() -> ServerError {
    ServerError::Garbled("Google Calendar ended a read without saying where the next one starts.".to_owned())
}

/// Why a calendar asked for by its id can't be added: Google Calendar has none the account may see
/// by it.
fn not_found() -> ServerError {
    ServerError::Refused(crate::calendar::NOT_FOUND.to_owned())
}

#[cfg(test)]
mod tests;
