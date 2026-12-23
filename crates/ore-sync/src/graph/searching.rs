//! Searching Outlook: the query in KQL, the search words Outlook reads, over the whole account at
//! once, or one folder at a time when the search looks in mailboxes. Outlook can't search by
//! whether mail is read or flagged, so those are checked on each hit, as are the query's dates to
//! the second (KQL's dates are whole days). A query of nothing but those two is listed by them
//! instead. Outlook lists hits newest first, and at most a thousand of them.
//!
//! A page lists at most its limit of hits new to Ore in each part; the hits Ore holds come with
//! them, costing nothing. Mail in folders Ore doesn't list is no hit. New mail is one like any other:
//! sync says that it came ([`ChangeSet::came`](ore_core::ChangeSet::came)).

use ore_core::search::{DateBound, Field, Term};
use ore_core::server_search::SearchArea;
use ore_core::{
    Flags, Header, Reached, RemoteMailbox, RemoteRef, SearchHits, SearchPage, SearchQuery, SearchToken, ServerError,
    ServerSearch, TimeZone, Timestamp,
};
use serde::{Deserialize, Serialize};

use super::api::{Api, Got, Page, query, segment};
use super::messages::{self, Fetched, Message};
use super::reading::by_folder;

/// How many hits one page of a listing holds: room to pass over those Ore holds.
const LISTING: &str = "100";
/// What a listing asks of each hit: where it is, and what the search checks itself.
const FIELDS: &str = "parentFolderId,receivedDateTime,isRead,flag,hasAttachments";
/// What KQL reads within a word as its own: property restrictions, wildcards and groups. A word
/// is read as it is otherwise, in any script.
const KQL_SYNTAX: [char; 7] = ['(', ')', ':', '=', '<', '>', '*'];
/// What every token starts with, so one written by an older session reads as garbled.
const VERSION: &str = "graph-search1:";
/// How far KQL's whole days are widened, so a day in any time zone falls inside them: a day.
const DAY: i64 = 86_400;

/// Where one part of the search goes on from: the folder it looks in (none for the whole
/// account), the link to the page of hits it stopped in (none for the first), and how many of that
/// page's hits it covered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Place {
    folder: Option<String>,
    link: Option<String>,
    covered: usize,
}

/// What a part's page came to.
struct Part {
    hits: SearchHits,
    /// Where its next page starts, and the oldest hit this one covers, when it has more.
    more: Option<(Place, RemoteRef)>,
}

/// What the query asks of Outlook, and what is checked on each hit it lists.
struct Wanted {
    /// The query string: `$search` and its KQL, or `$filter` and `$orderby`.
    pairs: Vec<(&'static str, String)>,
    after: Option<Timestamp>,
    before: Option<Timestamp>,
    unread: Option<bool>,
    flagged: Option<bool>,
    attachment: Option<bool>,
}

/// One page of what Outlook finds for `search`, each part's hits to `found` as soon as they are
/// read.
pub(super) fn search(
    api: &Api,
    search: &ServerSearch,
    found: &mut dyn FnMut(SearchHits),
) -> Result<SearchPage, ServerError> {
    let Some(wanted) = wanted(&search.query, search.now, &search.tz)? else { return Ok(SearchPage::default()) };
    let parts: Vec<Place> = match &search.after {
        None => first_places(&search.area),
        Some(token) => read_token(token)?,
    };
    let mut page = SearchPage::default();
    let mut next = Vec::new();
    for place in parts {
        let part = search_part(api, search, &wanted, place)?;
        if !part.hits.hits.is_empty() {
            found(part.hits);
        }
        if let Some((place, oldest)) = part.more {
            next.push(place);
            page.frontier.push(Reached::Hit(oldest));
        }
    }
    page.next = (!next.is_empty()).then(|| write_token(&next));
    Ok(page)
}

/// Where each part of a search of `area` starts: one for the account, or one for each folder.
fn first_places(area: &SearchArea) -> Vec<Place> {
    let start = |folder: Option<String>| Place { folder, link: None, covered: 0 };
    match area {
        SearchArea::AllMail | SearchArea::Anywhere => vec![start(None)],
        SearchArea::Mailboxes(folders) => {
            folders.iter().map(|folder| start(Some(folder.as_str().to_owned()))).collect()
        }
    }
}

/// A page of the part that goes on from `place`, finding what is `wanted`.
fn search_part(api: &Api, search: &ServerSearch, wanted: &Wanted, place: Place) -> Result<Part, ServerError> {
    let known = |id: &str| search.known.contains(&RemoteRef::new(id));
    let mut hits: Vec<String> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();
    let mut walked: Option<String> = None;
    let mut link = place.link.clone();
    let mut skip = place.covered;
    let more = loop {
        let at = link.clone().unwrap_or_else(|| first_page(place.folder.as_deref(), wanted));
        let page: Page<Message> = match api.read(&at, None)? {
            Got::Found(page) => page,
            // The folder is gone: it has no hits.
            Got::Missing | Got::Expired => break None,
        };
        let full = page.value.iter().enumerate().skip(skip).find_map(|(index, entry)| {
            walked = Some(entry.id.clone());
            if is_hit(entry, wanted, search) {
                hits.push(entry.id.clone());
                if !known(&entry.id) {
                    unknown.push(entry.id.clone());
                }
            }
            (unknown.len() == search.limit).then_some(index + 1)
        });
        match (full, page.next_link) {
            // The page is full partway through Outlook's: the next goes on from there.
            (Some(index), _) if index < page.value.len() => break Some(Place { covered: index, link, ..place }),
            (Some(_), Some(next)) => break Some(Place { link: Some(next), covered: 0, ..place }),
            (_, None) => break None,
            (None, Some(next)) => {
                link = Some(next);
                skip = 0;
            }
        }
    };
    let Fetched { found, .. } = messages::fetch(api, &unknown)?;
    let headers: Vec<Header> = found
        .iter()
        .filter_map(|message| Some(messages::header(message, listed(message, search)?.id.clone())))
        .collect();
    // Gone between the search and the listing, or one Outlook won't describe: no hit.
    hits.retain(|id| known(id) || headers.iter().any(|header| header.reference.as_str() == id));
    let hits: Vec<RemoteRef> = hits.into_iter().map(RemoteRef::new).collect();
    let more = more.map(|place| {
        let oldest = hits.last().cloned().unwrap_or_else(|| RemoteRef::new(walked.unwrap_or_default()));
        (place, oldest)
    });
    Ok(Part { hits: SearchHits { hits, changes: by_folder(headers) }, more })
}

/// The first page of a part looking in `folder` (the whole account, for none).
fn first_page(folder: Option<&str>, wanted: &Wanted) -> String {
    let base = match folder {
        Some(folder) => format!("/me/mailFolders/{}/messages", segment(folder)),
        None => "/me/messages".to_owned(),
    };
    let mut pairs: Vec<(&str, &str)> = wanted.pairs.iter().map(|(name, value)| (*name, value.as_str())).collect();
    pairs.extend([("$top", LISTING), ("$select", FIELDS)]);
    format!("{base}{}", query(&pairs))
}

/// The mailbox `message` is in, when it is one Ore lists.
fn listed<'s>(message: &Message, search: &'s ServerSearch) -> Option<&'s RemoteMailbox> {
    let folder = message.folder()?;
    search.mailboxes.iter().find(|mailbox| mailbox.id == folder)
}

/// Whether `entry`, one Outlook listed, is a hit: where the search looks, and as `wanted` asks.
fn is_hit(entry: &Message, wanted: &Wanted, search: &ServerSearch) -> bool {
    let Some(mailbox) = listed(entry, search) else { return false };
    if search.area == SearchArea::AllMail && mailbox.discarded().is_some() {
        return false;
    }
    let received = entry.received();
    let flags = entry.flags();
    let fits = |wanted: Option<bool>, has: bool| wanted.is_none_or(|wanted| wanted == has);
    let in_dates = wanted.after.is_none_or(|after| received.is_some_and(|received| received >= after))
        && wanted.before.is_none_or(|before| received.is_some_and(|received| received < before));
    in_dates
        && fits(wanted.unread, !flags.contains(Flags::SEEN))
        && fits(wanted.flagged, flags.contains(Flags::FLAGGED))
        && fits(wanted.attachment, entry.has_attachments == Some(true))
}

/// What `query` asks of Outlook, its dates the moments they stand for in `tz`; none for a query
/// that asks nothing. Refused for a mailing list, and when the words it asks for are all left out:
/// KQL finds mail by what it holds.
fn wanted(query: &SearchQuery, now: Timestamp, tz: &TimeZone) -> Result<Option<Wanted>, ServerError> {
    let after = query.after.and_then(|bound: DateBound| bound.resolve(now, tz));
    let before = query.before.and_then(|bound: DateBound| bound.resolve(now, tz));
    let mut held: Vec<String> = Vec::new();
    let mut left_out: Vec<String> = Vec::new();
    for group in &query.clauses {
        let terms = group.iter().map(kql_terms).collect::<Result<Vec<_>, _>>()?.concat();
        let any = match terms.as_slice() {
            [] => continue,
            [term] => term.clone(),
            terms => format!("({})", terms.join(" OR ")),
        };
        // A word left out stands in a group of its own.
        if group.iter().any(|term| term.negated) { left_out.push(any) } else { held.push(any) }
    }
    let day = |at: Timestamp, by: i64| {
        Timestamp::from_second(at.as_second() + by).ok().map(|at| at.to_zoned(TimeZone::UTC).date().to_string())
    };
    held.extend(after.and_then(|after| day(after, -DAY)).map(|day| format!("received>={day}")));
    held.extend(before.and_then(|before| day(before, DAY)).map(|day| format!("received<{day}")));
    held.extend(query.attachment.map(|attachment| format!("hasAttachments:{attachment}")));
    if query.larger.is_some() || query.smaller.is_some() {
        // KQL weighs by a range of whole bytes, both ends in it; Outlook keeps no message of 4 GB.
        let least = query.larger.map_or(0, |larger| larger.saturating_add(1));
        let most = query.smaller.map_or(u64::from(u32::MAX), |smaller| smaller.saturating_sub(1));
        held.push(format!("size:{least}..{most}"));
    }
    let pairs = if !held.is_empty() {
        let mut kql = held.join(" AND ");
        left_out.iter().for_each(|term| kql = format!("({kql}) NOT {term}"));
        vec![("$search", format!("\"{kql}\""))]
    } else if !left_out.is_empty() {
        return Err(ServerError::Refused("Outlook can’t search for mail by words it leaves out alone.".to_owned()));
    } else if query.unread.is_some() || query.flagged.is_some() {
        // Outlook lists by a field only when the filter names it first.
        let mut filter = vec!["receivedDateTime ge 1900-01-01T00:00:00Z".to_owned()];
        filter.extend(query.unread.map(|unread| format!("isRead eq {}", !unread)));
        filter.extend(
            query.flagged.map(|flagged| format!("flag/flagStatus {} 'flagged'", if flagged { "eq" } else { "ne" })),
        );
        vec![("$filter", filter.join(" and ")), ("$orderby", "receivedDateTime desc".to_owned())]
    } else {
        return Ok(None);
    };
    Ok(Some(Wanted {
        pairs,
        after,
        before,
        unread: query.unread,
        flagged: query.flagged,
        attachment: query.attachment,
    }))
}

/// `term` in KQL, any of these finding what it does, without its sign: one excluded is said so by
/// where it stands. Refused for a mailing list, which KQL has no word for.
fn kql_terms(term: &Term) -> Result<Vec<String>, ServerError> {
    let properties: &[&str] = match term.field {
        // Alone, a word is looked for in the sender, the subject and the body.
        Field::Any => &["", "recipients:", "attachment:"],
        Field::From => &["from:"],
        Field::To => &["to:"],
        Field::Cc => &["cc:"],
        Field::Bcc => &["bcc:"],
        Field::Subject => &["subject:"],
        Field::Filename => &["attachment:"],
        Field::List => return Err(ServerError::Refused("Outlook can’t search by mailing list.".to_owned())),
    };
    let value = kql_value(&term.value, term.phrase);
    Ok(properties.iter().map(|property| format!("{property}{value}")).collect())
}

/// `value` as KQL reads it as it is: quoted when it is a phrase, or holds what KQL would read
/// otherwise (spaces, its operators, and [`KQL_SYNTAX`]). The whole query is itself quoted, so
/// these quotes are escaped; KQL has no way to search for a quote mark or a backslash.
fn kql_value(value: &str, phrase: bool) -> String {
    let value = value.replace(['"', '\\'], " ");
    let value = value.trim();
    let syntax = value.starts_with(['-', '+'])
        || value.contains("..")
        || value.chars().any(|c| c.is_whitespace() || c.is_control() || KQL_SYNTAX.contains(&c));
    let operator = matches!(value, "AND" | "OR" | "NOT" | "NEAR");
    if phrase || syntax || operator || value.is_empty() { format!("\\\"{value}\\\"") } else { value.to_owned() }
}

#[expect(clippy::expect_used, reason = "places are strings and numbers, which JSON always holds")]
fn write_token(places: &[Place]) -> SearchToken {
    let json = serde_json::to_string(places).expect("places are plain data");
    SearchToken::new(format!("{VERSION}{json}"))
}

fn read_token(token: &SearchToken) -> Result<Vec<Place>, ServerError> {
    token
        .as_str()
        .strip_prefix(VERSION)
        .and_then(|json| serde_json::from_str(json).ok())
        .ok_or_else(|| ServerError::Garbled("Ore couldn’t read where the search stopped.".to_owned()))
}

#[cfg(test)]
mod tests;
