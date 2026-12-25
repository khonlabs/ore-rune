//! A page of a search on a service that lists its hits newest first, a page of its own at a time, over
//! the whole account or in one mailbox: Gmail and Outlook. The account is one part, or each mailbox the
//! search looks in, and a page covers in each at most its limit of hits new to Ore; the hits Ore holds
//! come with them, costing nothing.
//!
//! Where the next page starts is kept part by part, and read back only by the session that wrote it
//! ([`write_token`]).

use std::collections::HashSet;

use ore_core::server_search::SearchArea;
use ore_core::{ChangeSet, Reached, RemoteRef, SearchHits, SearchPage, SearchToken, ServerError, ServerSearch};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// A service asked what it finds for one search.
pub(crate) trait Finder {
    /// The page of finds `page` names, the first for none, in `mailbox`, or the whole account for none;
    /// none when the service has no such mailbox.
    fn finds(&mut self, mailbox: Option<&str>, page: Option<&str>) -> Result<Option<Finds>, ServerError>;

    /// The messages `ids` names, as change sets with no cursor; those it no longer has, or won't
    /// describe, left out.
    fn list(&mut self, ids: &[String]) -> Result<Vec<ChangeSet>, ServerError>;
}

/// One page of what a service finds, newest first. It may name again what a page before it did.
pub(crate) struct Finds {
    pub found: Vec<Find>,
    /// What names the next page; none at the end.
    pub next: Option<String>,
}

pub(crate) struct Find {
    pub id: String,
    /// Whether it is what was asked for: a service may find more than that.
    pub is_hit: bool,
}

/// Where one part of the search goes on from: the mailbox it looks in (none for the whole account),
/// the page of finds it stopped in (none for the first), and how many of that page's it covered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Place {
    mailbox: Option<String>,
    page: Option<String>,
    covered: usize,
}

/// One page of what `finder` finds for `search`, each part's hits to `found` as soon as they are read.
pub(crate) fn search(
    finder: &mut impl Finder,
    search: &ServerSearch,
    found: &mut dyn FnMut(SearchHits),
) -> Result<SearchPage, ServerError> {
    let start = |mailbox| Place { mailbox, page: None, covered: 0 };
    let places: Vec<Place> = match (&search.after, &search.area) {
        (Some(token), _) => read_token(token)?,
        (None, SearchArea::AllMail | SearchArea::Anywhere) => vec![start(None)],
        (None, SearchArea::Mailboxes(ids)) => ids.iter().map(|id| start(Some(id.as_str().to_owned()))).collect(),
    };
    let mut next: Vec<Place> = Vec::new();
    let mut frontier = Vec::new();
    for place in places {
        let (hits, more) = search_part(finder, search, place)?;
        if !hits.hits.is_empty() {
            found(hits);
        }
        if let Some((place, oldest)) = more {
            next.push(place);
            frontier.push(Reached::Hit(oldest));
        }
    }
    Ok(SearchPage { frontier, next: write_token(&next) })
}

/// A page of the part that goes on from `place`: its hits and, when it has more, where its next page
/// starts and the oldest hit this one covers.
fn search_part(
    finder: &mut impl Finder,
    search: &ServerSearch,
    mut place: Place,
) -> Result<(SearchHits, Option<(Place, RemoteRef)>), ServerError> {
    let mut hits: Vec<RemoteRef> = Vec::new();
    let mut given: HashSet<RemoteRef> = HashSet::new();
    let mut unknown: Vec<String> = Vec::new();
    let mut last = None;
    let more = loop {
        let Some(finds) = finder.finds(place.mailbox.as_deref(), place.page.as_deref())? else { break false };
        let total = finds.found.len();
        for find in finds.found.into_iter().skip(place.covered) {
            if unknown.len() == search.limit {
                break;
            }
            place.covered += 1;
            let reference = RemoteRef::new(find.id.as_str());
            last = Some(reference.clone());
            if find.is_hit && given.insert(reference.clone()) {
                if !search.known.contains(&reference) {
                    unknown.push(find.id);
                }
                hits.push(reference);
            }
        }
        if place.covered < total {
            break true;
        }
        let Some(next) = finds.next else { break false };
        (place.page, place.covered) = (Some(next), 0);
        if unknown.len() == search.limit {
            break true;
        }
    };
    let changes = finder.list(&unknown)?;
    let listed: HashSet<&RemoteRef> =
        changes.iter().flat_map(|changes| &changes.upserts).map(|header| &header.reference).collect();
    // Gone between the search and the listing, or not to be described: no hit.
    hits.retain(|hit| search.known.contains(hit) || listed.contains(hit));
    let oldest = hits.last().cloned().or(last).filter(|_| more);
    Ok((SearchHits { hits, changes }, oldest.map(|oldest| (place, oldest))))
}

/// Where the next page of a search starts, in each of `places` with more to give; none for none.
#[expect(clippy::expect_used, reason = "places are strings and numbers, which JSON always holds")]
pub(crate) fn write_token<P: Serialize>(places: &[P]) -> Option<SearchToken> {
    (!places.is_empty()).then(|| SearchToken::new(serde_json::to_string(places).expect("places are plain data")))
}

/// The places [`write_token`] wrote; refused for those of another kind of session.
pub(crate) fn read_token<P: DeserializeOwned>(token: &SearchToken) -> Result<Vec<P>, ServerError> {
    serde_json::from_str(token.as_str())
        .map_err(|_| ServerError::Garbled("Ore couldn’t read where the search stopped.".to_owned()))
}

#[cfg(test)]
mod tests;
