//! Calendars on disk: what the [`CalendarStore`](ore_calendar::CalendarStore) keeps that can't be
//! worked out again. That is each account's colours and settings, its calendars and how far each
//! has been read, every event row as its service last gave it, and the changes on their way to the
//! services. Written as the store's changes are taken, read back whole for the store to be loaded
//! from.
//!
//! The calendars are kept apart from the mail, though in the same file: what is kept of them can
//! be cleared and read again from their services without touching the mail. A record that can't be
//! read is let go of alone ([`Unreadable`]).

use std::collections::BTreeSet;

use ore_calendar::calendar::{CalendarId, Settings};
use ore_calendar::event::{Event, EventId};
use ore_calendar::request::{Request, RequestId, Stage, Tries};
use ore_calendar::store::{CalendarAccount, CalendarChanges, Listed, Listing, SavedCalendars};
use ore_core::AccountId;
use rusqlite::{Connection, Row, Transaction};

use crate::codec::{id, items, key, list, micros, timestamp};
use crate::rows::{Cell, put, remove};
use crate::{Error, rows};

mod json;

#[cfg(test)]
mod tests;

/// Writes `changes`, each record as it now stands. A calendar is written before its events and
/// the changes on their way to it, which need it; one gone takes those with it.
pub(crate) fn save(tx: &Transaction<'_>, changes: &CalendarChanges) -> Result<(), Error> {
    for (account, kept) in &changes.accounts {
        save_account(tx, *account, kept.as_ref())?;
    }
    for (calendar, listed) in &changes.calendars {
        save_calendar(tx, *calendar, listed.as_ref())?;
    }
    for (event, row) in &changes.events {
        save_event(tx, event, row.as_deref())?;
    }
    for (request, kept) in &changes.requests {
        save_request(tx, *request, kept.as_ref())?;
    }
    Ok(())
}

/// What of the calendars kept couldn't be read, and was let go of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unreadable {
    /// What was wrong with the first of it, to say after "couldn't read it".
    pub why: String,
    /// How many changes on their way to the services went with it.
    pub changes: usize,
}

/// Everything kept that can be read, as a calendar store is loaded from, and what there was that
/// can't. The services have all of that but the changes on their way to them: they are read whole
/// again, and only a change that can't be read, or whose calendar can't, is lost.
pub(crate) fn load(connection: &Connection) -> Result<(SavedCalendars, Option<Unreadable>), Error> {
    let mut unreadable = Vec::new();
    let mut saved = SavedCalendars {
        accounts: records(
            connection,
            "SELECT account, palette, default_event_minutes, reminds_answered_only, adds_calls, unsupported,
                 list_token
             FROM calendar_account ORDER BY account",
            account,
            &mut unreadable,
        )?,
        calendars: records(
            connection,
            "SELECT id, account, body, listing, listing_token, listing_since FROM calendar ORDER BY id",
            calendar,
            &mut unreadable,
        )?,
        events: records(
            connection,
            "SELECT calendar, event, instance, body FROM calendar_event ORDER BY calendar, event, instance",
            event,
            &mut unreadable,
        )?,
        requests: Vec::new(),
    };
    let beside_changes = unreadable.len();
    saved.requests = records(
        connection,
        "SELECT id, work, notify, reached, stage, at, asked, troubles, reason FROM calendar_request ORDER BY id",
        request,
        &mut unreadable,
    )?;
    let Some(why) = unreadable.first().map(Error::to_string) else { return Ok((saved, None)) };
    let changes = unreadable.len() - beside_changes + read_again(&mut saved);
    Ok((saved, Some(Unreadable { why, changes })))
}

/// The records `read` makes of the rows `query` finds; what is wrong with each it can't joins
/// `unreadable`.
fn records<T>(
    connection: &Connection,
    query: &str,
    read: impl Fn(&Row<'_>) -> Result<T, Error>,
    unreadable: &mut Vec<Error>,
) -> Result<Vec<T>, Error> {
    let mut records = Vec::new();
    rows::each(connection, query, |row| {
        match read(row) {
            Ok(record) => records.push(record),
            Err(why) => unreadable.push(why),
        }
        Ok(())
    })?;
    Ok(records)
}

/// Has `saved`, short of what couldn't be read, call for every calendar whole from its service, and
/// hold nothing of a calendar it is short of. How many changes that lets go of.
fn read_again(saved: &mut SavedCalendars) -> usize {
    for (_, account) in &mut saved.accounts {
        account.list_token = None;
    }
    for listed in saved.calendars.iter_mut().filter(|listed| listed.listing != Listing::Unread) {
        listed.listing = Listing::Glimpsed;
    }
    let here: BTreeSet<CalendarId> = saved.calendars.iter().map(|listed| listed.calendar.id).collect();
    saved.events.retain(|event| here.contains(&event.calendar));
    let stranded = |request: &mut Request| !request.work.calendars().all(|calendar| here.contains(&calendar));
    saved.requests.extract_if(.., stranded).count()
}

/// Has the file keep `saved` and nothing else of the calendars.
pub(crate) fn replace(tx: &Transaction<'_>, saved: &SavedCalendars) -> Result<(), Error> {
    clear(tx)?;
    for (account, kept) in &saved.accounts {
        save_account(tx, *account, Some(kept))?;
    }
    for listed in &saved.calendars {
        save_calendar(tx, listed.calendar.id, Some(listed))?;
    }
    for event in &saved.events {
        save_event(tx, &event.id(), Some(event))?;
    }
    for request in &saved.requests {
        save_request(tx, request.id, Some(request))?;
    }
    Ok(())
}

/// Forgets every calendar and all that goes with them, for each to be read from its service
/// again.
pub(crate) fn clear(tx: &Transaction<'_>) -> Result<(), Error> {
    // Events and requests go with their calendars.
    tx.execute_batch("DELETE FROM calendar; DELETE FROM calendar_account;")?;
    Ok(())
}

fn save_account(tx: &Transaction<'_>, account: AccountId, kept: Option<&CalendarAccount>) -> Result<(), Error> {
    let account = key(account.0)?;
    let Some(kept) = kept else { return remove(tx, "calendar_account", &[("account", &account)]) };
    let Settings { default_event_minutes, reminds_answered_only, adds_calls } = kept.settings;
    let unsupported: Vec<String> = kept.unsupported.iter().cloned().collect();
    put(
        tx,
        "calendar_account",
        &[("account", &account)],
        &[
            ("palette", &json::text(&json::palette(&kept.palette))),
            ("default_event_minutes", &default_event_minutes),
            ("reminds_answered_only", &reminds_answered_only),
            ("adds_calls", &adds_calls),
            ("unsupported", &list(&unsupported)),
            ("list_token", &kept.list_token),
        ],
    )
}

fn account(row: &Row<'_>) -> Result<(AccountId, CalendarAccount), Error> {
    let palette = json::palette_of(&json::parse(&row.get::<_, String>(1)?, "palette")?)?;
    let minutes: i64 = row.get(2)?;
    let settings = Settings {
        default_event_minutes: u32::try_from(minutes)
            .map_err(|_| Error::Corrupt(format!("an event length of {minutes} minutes")))?,
        reminds_answered_only: row.get(3)?,
        adds_calls: row.get(4)?,
    };
    let unsupported = items(&row.get::<_, String>(5)?)?.into_iter().collect();
    let kept = CalendarAccount { palette, settings, unsupported, list_token: row.get(6)? };
    Ok((AccountId(id(row.get(0)?)?), kept))
}

fn save_calendar(tx: &Transaction<'_>, id: CalendarId, listed: Option<&Listed>) -> Result<(), Error> {
    let id = key(id.0)?;
    let Some(Listed { calendar, listing }) = listed else { return remove(tx, "calendar", &[("id", &id)]) };
    let (listing, token, since) = listing_columns(listing);
    put(
        tx,
        "calendar",
        &[("id", &id)],
        &[
            ("account", &key(calendar.account.0)?),
            ("body", &json::text(&json::calendar(calendar))),
            ("listing", &listing),
            ("listing_token", &token),
            ("listing_since", &since),
        ],
    )
}

fn calendar(row: &Row<'_>) -> Result<Listed, Error> {
    let (calendar, account) = (CalendarId(id(row.get(0)?)?), AccountId(id(row.get(1)?)?));
    let calendar = json::calendar_of(&json::parse(&row.get::<_, String>(2)?, "calendar")?, calendar, account)?;
    let listing = listing(&row.get::<_, String>(3)?, row.get(4)?, row.get(5)?)?;
    Ok(Listed { calendar, listing })
}

/// How far a calendar has been read, as its columns hold it: a tag, the token a read goes on
/// from, and the moment a read whole began.
fn listing_columns(listing: &Listing) -> (&'static str, Option<&str>, Option<i64>) {
    match listing {
        Listing::Unread => ("unread", None, None),
        Listing::Glimpsed => ("glimpsed", None, None),
        Listing::Read { token } => ("read", Some(token), None),
        Listing::Rereading { since } => ("rereading", None, Some(micros(*since))),
    }
}

/// How far [`listing_columns`] wrote a calendar was read, read back.
fn listing(tag: &str, token: Option<String>, since: Option<i64>) -> Result<Listing, Error> {
    match (tag, token, since) {
        ("unread", None, None) => Ok(Listing::Unread),
        ("glimpsed", None, None) => Ok(Listing::Glimpsed),
        ("read", Some(token), None) => Ok(Listing::Read { token }),
        ("rereading", None, Some(since)) => Ok(Listing::Rereading { since: timestamp(since)? }),
        (tag, ..) => Err(Error::Corrupt(format!("a calendar read as far as “{tag}”"))),
    }
}

fn save_event(tx: &Transaction<'_>, id: &EventId, row: Option<&Event>) -> Result<(), Error> {
    let (calendar, instance) = (key(id.calendar.0)?, json::instance(id.instance));
    let named: [Cell<'_>; 3] = [("calendar", &calendar), ("event", &id.event), ("instance", &instance)];
    match row {
        Some(row) => put(tx, "calendar_event", &named, &[("body", &json::text(&json::event(row)))]),
        None => remove(tx, "calendar_event", &named),
    }
}

fn event(row: &Row<'_>) -> Result<Event, Error> {
    let id = EventId {
        calendar: CalendarId(id(row.get(0)?)?),
        event: row.get(1)?,
        instance: json::instance_of(&row.get::<_, String>(2)?)?,
    };
    let event = json::event_of(&json::parse(&row.get::<_, String>(3)?, "calendar event")?)?;
    // A row is kept under its own id: one under another's would show twice, or not at all.
    if event.id() != id {
        return Err(Error::Corrupt(format!("a calendar event “{}” kept under another’s id", id.event)));
    }
    Ok(event)
}

fn save_request(tx: &Transaction<'_>, id: RequestId, request: Option<&Request>) -> Result<(), Error> {
    let id = key(id.0)?;
    let Some(request) = request else { return remove(tx, "calendar_request", &[("id", &id)]) };
    let (stage, at, tries, reason) = stage_columns(&request.stage);
    put(
        tx,
        "calendar_request",
        &[("id", &id)],
        &[
            ("calendar", &key(request.work.calendar().0)?),
            ("work", &json::text(&json::work(&request.work))),
            ("notify", &request.notify),
            ("reached", &request.reached),
            ("stage", &stage),
            ("at", &at),
            ("asked", &tries.asked),
            ("troubles", &tries.troubles),
            ("reason", &reason),
        ],
    )
}

fn request(row: &Row<'_>) -> Result<Request, Error> {
    let tries = Tries { asked: count(row.get(6)?)?, troubles: count(row.get(7)?)? };
    Ok(Request {
        id: RequestId(id(row.get(0)?)?),
        work: json::work_of(&json::parse(&row.get::<_, String>(1)?, "change to a calendar")?)?,
        notify: row.get(2)?,
        reached: row.get(3)?,
        stage: stage(&row.get::<_, String>(4)?, row.get(5)?, tries, row.get(8)?)?,
    })
}

/// A request's stage as its columns hold it: a tag, the moment it is due from or was asked at,
/// how many times it was asked and in vain, and why it failed.
fn stage_columns(stage: &Stage) -> (&'static str, Option<i64>, Tries, Option<&str>) {
    match stage {
        Stage::Due { at, tries } => ("due", Some(micros(*at)), *tries, None),
        Stage::Asked { since, tries } => ("asked", Some(micros(*since)), *tries, None),
        Stage::Failed { reason } => ("failed", None, Tries::default(), Some(reason)),
    }
}

/// The stage [`stage_columns`] wrote, read back.
fn stage(tag: &str, at: Option<i64>, tries: Tries, reason: Option<String>) -> Result<Stage, Error> {
    match (tag, at, reason) {
        ("due", Some(at), None) => Ok(Stage::Due { at: timestamp(at)?, tries }),
        ("asked", Some(since), None) => Ok(Stage::Asked { since: timestamp(since)?, tries }),
        ("failed", None, Some(reason)) => Ok(Stage::Failed { reason }),
        (tag, ..) => Err(Error::Corrupt(format!("a change to a calendar at an unknown stage “{tag}”"))),
    }
}

fn count(column: i64) -> Result<u32, Error> {
    u32::try_from(column).map_err(|_| Error::Corrupt(format!("a count of tries {column}")))
}
