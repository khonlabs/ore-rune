//! Searching Gmail, by Gmail's own search words: the query in Gmail's terms, the whole account at
//! once, or one label at a time when the search looks in mailboxes. A page lists at most its limit
//! of hits new to Ore in each part, newest first; the hits Ore holds come with them, costing
//! nothing. A hit Ore lacks that changed since sync last read the history may be new mail, sync's
//! to bring: it is left to sync. Under a cursor this session doesn't write, nothing is listed until
//! sync reads the account anew.
//!
//! Where the next page starts is written part by part: each with more to give, by the label it
//! looks under, Gmail's own token for the page of hits it stopped in, and how many of those it
//! covered.

use std::collections::HashSet;

use ore_core::search::{DateBound, Field, Term};
use ore_core::server_search::SearchArea;
use ore_core::{
    ChangeSet, RemoteRef, SearchHits, SearchPage, SearchQuery, SearchToken, ServerError, ServerSearch, SyncScope,
    TimeZone, Timestamp,
};

use super::api::Api;
use super::labels::Places;
use super::messages;
use super::reading::{Cursor, number};

/// How many hits one listing asks Gmail for: room to pass over those Ore holds without asking
/// again.
const LISTING: &str = "100";
/// What every token starts with, so one written by an older session reads as garbled.
const VERSION: &str = "gmail-search1";

/// Where one part of the search goes on from: the label it looks under (none for the whole
/// account), Gmail's token for the page of hits it stopped in (none for the first), and how many of
/// that page's hits it covered.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    label: Option<String>,
    page: Option<String>,
    covered: usize,
}

/// What a part's page came to.
struct Part {
    hits: SearchHits,
    /// Where its next page starts, and the oldest hit this one covers, when it has more.
    more: Option<(Place, RemoteRef)>,
}

/// One page of what Gmail finds for `search`, each part's hits to `found` as soon as they are
/// read. A message is filed under the labels that are `places`.
pub(super) fn search(
    api: &Api,
    places: &Places,
    search: &ServerSearch,
    found: &mut dyn FnMut(SearchHits),
) -> Result<SearchPage, ServerError> {
    let read_to = match search.cursors.get(&SyncScope::Account).map(Cursor::of) {
        // Read in words this session doesn't write: sync reads the account anew first.
        Some(None) => return Ok(SearchPage::default()),
        Some(Some(cursor)) => Some(cursor.history),
        None => None,
    };
    let words = words(&search.query, search.now, &search.tz);
    let parts: Vec<Place> = match &search.after {
        None => first_places(&search.area),
        Some(token) => read_token(token)?,
    };
    let mut page = SearchPage::default();
    let mut next = Vec::new();
    for place in parts {
        let part = search_part(api, places, search, &words, read_to, place)?;
        if !part.hits.hits.is_empty() {
            found(part.hits);
        }
        if let Some((place, oldest)) = part.more {
            next.push(place);
            page.frontier.push(oldest);
        }
    }
    page.next = (!next.is_empty()).then(|| write_token(&next));
    Ok(page)
}

/// Where each part of a search of `area` starts: one for the account, or one for each label.
fn first_places(area: &SearchArea) -> Vec<Place> {
    let start = |label: Option<String>| Place { label, page: None, covered: 0 };
    match area {
        SearchArea::AllMail | SearchArea::Anywhere => vec![start(None)],
        SearchArea::Mailboxes(labels) => labels.iter().map(|label| start(Some(label.as_str().to_owned()))).collect(),
    }
}

/// A page of the part that goes on from `place`, finding `words`. A hit Ore lacks that changed
/// after `read_to`, where sync read the history up to, is left to sync.
fn search_part(
    api: &Api,
    places: &Places,
    search: &ServerSearch,
    words: &str,
    read_to: Option<u64>,
    place: Place,
) -> Result<Part, ServerError> {
    let known = |id: &str| search.known.contains(&RemoteRef::new(id));
    // Mail in Spam and Trash is found where the search looks there: anywhere, or under a label.
    let spam_and_trash = if search.area == SearchArea::AllMail { "false" } else { "true" };
    let mut covered: Vec<String> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();
    let mut page = place.page;
    let mut skip = place.covered;
    let more = loop {
        let mut pairs = vec![("q", words), ("includeSpamTrash", spam_and_trash), ("maxResults", LISTING)];
        pairs.extend(place.label.as_deref().map(|label| ("labelIds", label)));
        pairs.extend(page.as_deref().map(|token| ("pageToken", token)));
        let listing = messages::list(api, &pairs)?;
        let ids: Vec<String> = listing.messages.into_iter().map(|message| message.id).collect();
        let full = ids.iter().enumerate().skip(skip).find_map(|(index, id)| {
            covered.push(id.clone());
            if !known(id) {
                unknown.push(id.clone());
            }
            (unknown.len() == search.limit).then_some(index + 1)
        });
        match (full, listing.next_page_token) {
            // The page is full partway through Gmail's: the next goes on from there.
            (Some(index), _) if index < ids.len() => break Some(Place { covered: index, page, ..place }),
            (Some(_), Some(token)) => break Some(Place { page: Some(token), covered: 0, ..place }),
            (_, None) => break None,
            (None, Some(token)) => {
                page = Some(token);
                skip = 0;
            }
        }
    };
    let (found, _) = messages::fetch(api, &unknown)?;
    let mut listed: HashSet<String> = HashSet::new();
    let mut headers = Vec::new();
    for message in &found {
        let changed = message.history_id.as_deref().map(number).transpose()?;
        if read_to.is_some_and(|read_to| changed.is_some_and(|changed| changed > read_to)) {
            continue;
        }
        listed.insert(message.id.clone());
        headers.push(messages::header(message, places)?);
    }
    // Gone between the search and the listing, or new mail left to sync: no hit here.
    let hits: Vec<RemoteRef> =
        covered.iter().filter(|id| known(id) || listed.contains(*id)).map(|id| RemoteRef::new(id.as_str())).collect();
    let more = more.map(|place| {
        let oldest = hits.last().cloned().unwrap_or_else(|| RemoteRef::new(covered.last().map_or("", String::as_str)));
        (place, oldest)
    });
    let mut changes = Vec::new();
    if !headers.is_empty() {
        changes.push(ChangeSet { upserts: headers, ..ChangeSet::new(SyncScope::Account) });
    }
    Ok(Part { hits: SearchHits { hits, changes }, more })
}

/// `query` in Gmail's search words: each group of terms one word, its terms in braces when there
/// are several (any of them). Dates are the moments they stand for in `tz`, in seconds.
fn words(query: &SearchQuery, now: Timestamp, tz: &TimeZone) -> String {
    let mut words: Vec<String> = Vec::new();
    for group in &query.clauses {
        let terms: Vec<String> = group.iter().map(term).collect();
        match terms.as_slice() {
            [] => {}
            [term] => words.push(term.clone()),
            terms => words.push(format!("{{{}}}", terms.join(" "))),
        }
    }
    let second = |bound: DateBound| bound.resolve(now, tz).map(|at| at.as_second());
    words.extend(query.after.and_then(second).map(|at| format!("after:{at}")));
    words.extend(query.before.and_then(second).map(|at| format!("before:{at}")));
    let mark =
        |wanted: Option<bool>, yes: &str, no: &str| wanted.map(|wanted| if wanted { yes } else { no }.to_owned());
    words.extend(mark(query.unread, "is:unread", "is:read"));
    words.extend(mark(query.flagged, "is:starred", "-is:starred"));
    words.extend(mark(query.attachment, "has:attachment", "-has:attachment"));
    words.join(" ")
}

/// `term` as one of Gmail's search words.
fn term(term: &Term) -> String {
    let field = match term.field {
        Field::Any => "",
        Field::From => "from:",
        Field::To => "to:",
        Field::Cc => "cc:",
        Field::Subject => "subject:",
        Field::Filename => "filename:",
    };
    let sign = if term.negated { "-" } else { "" };
    format!("{sign}{field}{}", quoted(&term.value, term.phrase))
}

/// `value` as Gmail reads it as it is: in quotes when it is a phrase, or holds what Gmail would
/// read otherwise (spaces, its operators and brackets). Gmail has no way to search for a quote mark.
fn quoted(value: &str, phrase: bool) -> String {
    let value = value.replace('"', " ");
    let value = value.trim();
    let plain = value.chars().all(|c| c.is_alphanumeric() || "@._+'&".contains(c));
    let operator = matches!(value, "OR" | "AND" | "AROUND");
    if phrase || !plain || operator || value.is_empty() { format!("\"{value}\"") } else { value.to_owned() }
}

/// `places`, one a line after the version: `<covered> <page|-> <label|->`.
fn write_token(places: &[Place]) -> SearchToken {
    let lines = places.iter().map(|place| {
        format!("{} {} {}", place.covered, place.page.as_deref().unwrap_or("-"), place.label.as_deref().unwrap_or("-"))
    });
    SearchToken::new(std::iter::once(VERSION.to_owned()).chain(lines).collect::<Vec<_>>().join("\n"))
}

fn read_token(token: &SearchToken) -> Result<Vec<Place>, ServerError> {
    let garbled = || ServerError::Garbled("Ore couldn’t read where the search stopped.".to_owned());
    let mut lines = token.as_str().split('\n');
    if lines.next() != Some(VERSION) {
        return Err(garbled());
    }
    let given = |field: &str| (field != "-").then(|| field.to_owned());
    lines
        .map(|line| {
            let mut fields = line.splitn(3, ' ');
            let covered = fields.next().and_then(|covered| covered.parse().ok()).ok_or_else(garbled)?;
            let page = fields.next().filter(|page| !page.is_empty()).ok_or_else(garbled)?;
            let label = fields.next().filter(|label| !label.is_empty()).ok_or_else(garbled)?;
            Ok(Place { label: given(label), page: given(page), covered })
        })
        .collect()
}

#[cfg(test)]
mod tests;
