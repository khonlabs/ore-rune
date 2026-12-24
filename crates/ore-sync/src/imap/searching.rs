//! Searching an IMAP server, a mailbox at a time, in the order they are read, each by the keys its
//! query comes to. A page lists at most its limit of hits new to Ore in each mailbox, newest first
//! by UID; the hits Ore holds come with them, costing nothing. IMAP has no key for files: what the
//! query asks of them is looked for in what the rest of it finds ([`files`]). A hit past what sync has read of
//! its mailbox that Ore lacks is new mail, left for sync to bring, and a mailbox whose UIDs no
//! longer hold what sync read is left until sync reads it anew. A mailbox the server won't search
//! is passed over, unless it won't search any.
//!
//! Where the next page starts is kept mailbox by mailbox: each with more to give, under its
//! UIDVALIDITY, and the UID its next hits are below.

use std::collections::HashSet;

use jiff::ToSpan;
use jiff::civil::Date;
use jiff::tz::Offset;
use ore_core::search::{Field, list_id};
use ore_core::{
    ChangeSet, Header, Reached, RemoteMailboxId, RemoteRef, SearchHits, SearchPage, SearchQuery, ServerError,
    ServerSearch, SyncScope, Timestamp,
};
use ore_core::{Known, server_search::SearchArea};
use ore_imap::SearchKey;
use serde::{Deserialize, Serialize};

use files::Files;

use super::link::{Choose, Dial, Link};
use super::names::{Cursor, Name};
use super::reading::list;
use crate::searching::{read_token, write_token};
use crate::session::mailbox_scopes;

mod files;

/// Where a mailbox's next page starts: its UIDVALIDITY then, and the UID its next hits are below.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Place {
    pub mailbox: String,
    validity: u32,
    below: u32,
}

/// A mailbox a search looks in: the keys it is searched by, what files are looked for in what they
/// find, how far sync has read it, and the scope what it lists goes under.
pub(super) struct Looked {
    pub mailbox: RemoteMailboxId,
    pub keys: Vec<SearchKey>,
    pub files: Option<Files>,
    pub synced: Synced,
    pub scope: SyncScope,
}

/// How far sync has read a mailbox, as a search sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Synced {
    /// Not yet: every hit is the search's to list.
    Never,
    /// Under this UIDVALIDITY, up to the UID new mail starts from.
    To { validity: u32, next: u32 },
    /// In words this session doesn't write: nothing in it is named until sync reads it anew.
    Unreadable,
}

impl Synced {
    /// How far `cursor`, a mailbox's, says sync read it.
    pub(super) fn of(cursor: Option<Option<Cursor>>) -> Self {
        match cursor {
            None => Self::Never,
            Some(None) => Self::Unreadable,
            Some(Some(cursor)) => Self::To { validity: cursor.validity, next: cursor.next },
        }
    }
}

/// What a search found in a mailbox: its UIDVALIDITY, and the UID of each message, newest first, with
/// whether Ore holds it.
pub(super) struct Found {
    pub validity: u32,
    pub uids: Vec<(u32, bool)>,
}

/// What the server finds in `mailbox` by `keys`, Ore holding `known`. What Ore lacks is found only below
/// where sync stopped reading it: mail past that is new, and sync's to bring. Nothing is found in one
/// whose UIDs no longer hold what sync read, or read in words this session doesn't write, until sync
/// reads it anew.
pub(super) fn find<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    synced: Synced,
    keys: &[SearchKey],
    known: &Known,
) -> Result<Found, ServerError> {
    let validity = link.select(mailbox, Choose::Afresh)?.uid_validity;
    let unread_from = match synced {
        Synced::To { validity: read_under, next } if read_under == validity => Some(next),
        Synced::To { .. } | Synced::Unreadable => return Ok(Found { validity, uids: Vec::new() }),
        Synced::Never => None,
    };
    let mut uids = link.run(|client| client.uid_search_keys(keys))?.uids;
    uids.sort_unstable_by(|a, b| b.cmp(a));
    uids.dedup();
    let uids = uids
        .into_iter()
        .map(|uid| (uid, known.contains(&Name::new(mailbox, validity, uid).reference())))
        .filter(|&(uid, known)| known || unread_from.is_none_or(|next| uid < next))
        .collect();
    Ok(Found { validity, uids })
}

/// How a search lists the hits Ore lacks: the messages a mailbox, chosen under a UIDVALIDITY,
/// holds under some UIDs.
pub(super) type Lister<'l, D> =
    dyn FnMut(&mut Link<D>, &RemoteMailboxId, u32, &[u32]) -> Result<Vec<Header>, ServerError> + 'l;

/// What a mailbox's page came to.
struct Part {
    hits: SearchHits,
    /// Where its next page starts, and how far back this one looked, when it has more.
    more: Option<(Place, Reached)>,
}

/// What a page covers of the messages a mailbox's server found.
#[derive(Debug, Default)]
struct Covered {
    /// The hits among them, newest first, each with whether Ore holds it.
    hits: Vec<(u32, bool)>,
    /// The last it looked at, when it left some for the next page.
    last: Option<Last>,
}

/// The last message a page looked at.
#[derive(Debug)]
struct Last {
    uid: u32,
    /// When it came, where the page asked: it may be no hit.
    came: Option<Timestamp>,
}

impl Covered {
    /// The first of `found`, up to `limit` new to Ore, all of them hits.
    fn first(found: &[(u32, bool)], limit: usize) -> Self {
        let mut new = 0;
        let within = |&(_, known): &(u32, bool)| {
            let room = new < limit;
            new += usize::from(!known);
            room
        };
        let hits: Vec<(u32, bool)> = found.iter().copied().take_while(within).collect();
        let last = hits.last().filter(|_| hits.len() < found.len()).map(|&(uid, _)| Last { uid, came: None });
        Self { hits, last }
    }
}

/// One page of what the server finds for `search`, each mailbox's hits to `found` as soon as they
/// are read.
pub(super) fn search<D: Dial>(
    link: &mut Link<D>,
    search: &ServerSearch,
    found: &mut dyn FnMut(SearchHits),
) -> Result<SearchPage, ServerError> {
    let keys = keys(&search.query, search.now, &search.tz)?;
    let files = Files::of(&search.query, search.now, &search.tz);
    let looked = |mailbox: RemoteMailboxId| {
        let scope = SyncScope::Mailbox(mailbox.clone());
        let synced = Synced::of(search.cursors.get(&scope).map(Cursor::of));
        Looked { mailbox, keys: keys.clone(), files: files.clone(), synced, scope }
    };
    let looked: Vec<(Looked, Option<Place>)> = match &search.after {
        None => searched(search).into_iter().map(|mailbox| (looked(mailbox), None)).collect(),
        Some(token) => read_token(token)?
            .into_iter()
            .map(|place: Place| (looked(RemoteMailboxId::new(place.mailbox.as_str())), Some(place)))
            .collect(),
    };
    search_in(link, search, looked, found, &mut |link, mailbox, validity, uids| list(link, mailbox, validity, uids))
}

/// One page of what the server finds in each of `looked`, from where an earlier page left it,
/// each mailbox's hits to `found` as soon as they are read, the hits Ore lacks listed by `list`.
/// A mailbox the server won't search is passed over, unless it won't search any.
pub(super) fn search_in<D: Dial>(
    link: &mut Link<D>,
    search: &ServerSearch,
    looked: Vec<(Looked, Option<Place>)>,
    found: &mut dyn FnMut(SearchHits),
    list: &mut Lister<'_, D>,
) -> Result<SearchPage, ServerError> {
    let mut page = SearchPage::default();
    let mut next = Vec::new();
    let mut refusal = None;
    let mut answered = false;
    for (looked, place) in looked {
        let part = match search_mailbox(link, search, &looked, place.as_ref(), list) {
            Ok(part) => part,
            Err(ServerError::Refused(why)) => {
                refusal = Some(ServerError::Refused(why));
                continue;
            }
            Err(error) => return Err(error),
        };
        answered = true;
        if !part.hits.hits.is_empty() {
            found(part.hits);
        }
        if let Some((place, reached)) = part.more {
            next.push(place);
            page.frontier.push(reached);
        }
    }
    if let (false, Some(refusal)) = (answered, refusal) {
        return Err(refusal);
    }
    page.next = write_token(&next);
    Ok(page)
}

/// The mailboxes `search` looks in, in the order they are read; those whose contents follow from
/// the rest (All Mail, Flagged) never, as sync never reads them.
fn searched(search: &ServerSearch) -> Vec<RemoteMailboxId> {
    let is_kept = |id: &RemoteMailboxId| {
        search.mailboxes.iter().any(|mailbox| mailbox.id == *id && mailbox.discarded().is_none())
    };
    mailbox_scopes(&search.mailboxes)
        .into_iter()
        .filter_map(|scope| match scope {
            SyncScope::Mailbox(mailbox) => Some(mailbox),
            SyncScope::Account => None,
        })
        .filter(|mailbox| match &search.area {
            SearchArea::AllMail => is_kept(mailbox),
            SearchArea::Anywhere => true,
            SearchArea::Mailboxes(ids) => ids.contains(mailbox),
        })
        .collect()
}

/// A page of `looked`, from `place` when an earlier page left one.
fn search_mailbox<D: Dial>(
    link: &mut Link<D>,
    search: &ServerSearch,
    looked: &Looked,
    place: Option<&Place>,
    list: &mut Lister<'_, D>,
) -> Result<Part, ServerError> {
    let mailbox = &looked.mailbox;
    let keys: Vec<SearchKey> = looked.keys.iter().cloned().chain([SearchKey::Undeleted]).collect();
    let Found { validity, mut uids } = find(link, mailbox, looked.synced, &keys, &search.known)?;
    // A server asked for nothing it has a key for finds every message, and the store has looked
    // through those it holds itself.
    let is_asked = !looked.keys.is_empty();
    uids.retain(|&(uid, known)| {
        (is_asked || !known) && place.is_none_or(|place| place.validity == validity && uid < place.below)
    });
    let named = |uid: u32| Name::new(mailbox, validity, uid).reference();

    let covered = match &looked.files {
        None => Covered::first(&uids, search.limit),
        Some(files) => files.cover(link, &uids, search.limit)?,
    };
    let unknown: Vec<u32> = covered.hits.iter().filter(|(_, known)| !known).map(|&(uid, _)| uid).collect();
    let headers = list(link, mailbox, validity, &unknown)?;
    let listed: HashSet<&RemoteRef> = headers.iter().map(|header| &header.reference).collect();
    let refs: Vec<RemoteRef> = covered
        .hits
        .iter()
        .map(|&(uid, known)| (named(uid), known))
        // Gone between the search and the listing: no hit any more.
        .filter(|(hit, known)| *known || listed.contains(hit))
        .map(|(hit, _)| hit)
        .collect();
    let more = covered.last.map(|Last { uid, came }| {
        let oldest = || Reached::Hit(refs.last().cloned().unwrap_or_else(|| named(uid)));
        (Place { mailbox: mailbox.as_str().to_owned(), validity, below: uid }, came.map_or_else(oldest, Reached::Mail))
    });
    let mut changes = Vec::new();
    if !headers.is_empty() {
        changes.push(ChangeSet { upserts: headers, ..ChangeSet::new(looked.scope.clone()) });
    }
    Ok(Part { hits: SearchHits { hits: refs, changes }, more })
}

/// `query` as IMAP search keys, but for what it asks of files: each group of terms one key, of ORs
/// between them. A server is asked for whole days, in a time zone it doesn't say: for every day that
/// could hold mail of the time asked for, the store keeping to the time itself. Refused for a file's
/// name beside another term in one group: what has either, neither the server nor what it says of a
/// message can tell.
fn keys(query: &SearchQuery, now: Timestamp, tz: &ore_core::TimeZone) -> Result<Vec<SearchKey>, ServerError> {
    let mut keys = Vec::new();
    for group in query.clauses.iter().filter(|group| !files::is_of_names(group)) {
        let mut terms = group.iter().rev().map(|term| {
            let value = term.value.clone();
            let key = match term.field {
                Field::Any => either(ANYWHERE, &value),
                Field::From => SearchKey::From(value),
                Field::To => either(RECIPIENTS, &value),
                Field::Cc => SearchKey::Cc(value),
                Field::Bcc => SearchKey::Bcc(value),
                Field::Subject => SearchKey::Subject(value),
                Field::List => SearchKey::Header("LIST-ID", list_id(&term.value)),
                Field::Filename => return Err(ServerError::Refused(EITHER.to_owned())),
            };
            Ok(if term.negated { SearchKey::Not(Box::new(key)) } else { key })
        });
        let Some(last) = terms.next() else { continue };
        let key = terms.try_fold(last?, |later, term| Ok(SearchKey::Or(Box::new(term?), Box::new(later))))?;
        keys.push(key);
    }
    let at = |bound: ore_core::search::DateBound| bound.resolve(now, tz);
    keys.extend(query.after.and_then(at).map(|at| SearchKey::Since(day(at, WESTERNMOST))));
    keys.extend(query.before.and_then(at).map(|at| SearchKey::Before(day(at, EASTERNMOST).saturating_add(1.day()))));
    keys.extend(query.unread.map(|unread| if unread { SearchKey::Unseen } else { SearchKey::Seen }));
    keys.extend(query.flagged.map(|flagged| if flagged { SearchKey::Flagged } else { SearchKey::Unflagged }));
    keys.extend(query.larger.map(SearchKey::Larger));
    keys.extend(query.smaller.map(SearchKey::Smaller));
    Ok(keys)
}

/// The key that looks for a word in one place.
type LookIn = fn(String) -> SearchKey;

/// Where the store looks for a word that says no place, but for the names of files, which some
/// servers find in the body and some don't. TEXT looks through all of the header, where every server
/// on a message's way wrote its own name and a signature of letters at random: `google`, or a bank's
/// three letters, would find mail that has nothing to do with them.
const ANYWHERE: [LookIn; 6] =
    [SearchKey::Subject, SearchKey::From, SearchKey::To, SearchKey::Cc, SearchKey::Bcc, SearchKey::Body];

/// Who the store takes a message to be to.
const RECIPIENTS: [LookIn; 3] = [SearchKey::To, SearchKey::Cc, SearchKey::Bcc];

/// `word` in any of `places`.
fn either<const N: usize>(places: [LookIn; N], word: &str) -> SearchKey {
    let keys = places.into_iter().map(|place| place(word.to_owned()));
    keys.rev().reduce(|later, key| SearchKey::Or(Box::new(key), Box::new(later))).unwrap_or(SearchKey::All)
}

/// The time zones farthest behind UTC and ahead of it.
const WESTERNMOST: Offset = jiff::tz::offset(-12);
const EASTERNMOST: Offset = jiff::tz::offset(14);

/// The day it is at `at` in `zone`.
fn day(at: Timestamp, zone: Offset) -> Date {
    zone.to_datetime(at).date()
}

/// Why a search for mail with a file of some name or with something else isn't made.
const EITHER: &str = "IMAP servers can’t look for a file’s name or something else at once. Search for each alone.";

#[cfg(test)]
pub(super) mod tests;
