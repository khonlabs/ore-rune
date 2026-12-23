//! Searching the demo server, as one part, the whole account: its own simple search, as a real
//! server has its own, never Ore's. A word is found where its text holds it, in any case: its
//! headers, the names of its files, or the words of its body. A page lists at most its limit of
//! hits new to Ore, newest first; the hits Ore holds come with them. A message changed since the
//! version sync has read up to that Ore lacks is new mail, left for sync to bring.
//!
//! Where the next page starts is the last hit a page covered, written `<second> <name>`.

use std::cell::OnceCell;
use std::cmp::Reverse;

use ore_core::search::{Field, Term, list_id};
use ore_core::server_search::SearchArea;
use ore_core::{
    ChangeSet, Reached, RemoteRef, SearchHits, SearchPage, SearchQuery, SearchToken, ServerError, ServerSearch,
    SyncScope,
};
use ore_mime::message::ParsedMessage;

use super::reading::{Age, Synced};
use super::{Kept, Server};

impl Server {
    /// One page of what the server finds for `search`: its one part, and where the page ended.
    pub(super) fn search(&self, search: &ServerSearch) -> Result<(SearchHits, SearchPage), ServerError> {
        let below = search.after.as_ref().map(after).transpose()?;
        let synced = match self.synced(&search.cursors)? {
            // Sync reads it anew before anything in it is named.
            Synced::Elsewhere => return Ok((SearchHits::default(), SearchPage::default())),
            synced => synced,
        };
        let mut hits: Vec<(&Kept, bool)> = self
            .messages
            .values()
            .filter(|kept| below.as_ref().is_none_or(|below| Age::of(kept) < *below))
            .map(|kept| (kept, search.known.contains(&kept.header.reference)))
            .filter(|(kept, known)| *known || !synced.is_new(kept))
            .filter(|(kept, _)| self.lies_in(kept, &search.area) && finds(&search.query, search, kept))
            .collect();
        hits.sort_unstable_by_key(|(kept, _)| Reverse(Age::of(kept)));

        let mut covered = Vec::new();
        let mut unknown = Vec::new();
        for &(kept, known) in &hits {
            if unknown.len() == search.limit {
                break;
            }
            covered.push(kept);
            if !known {
                unknown.push(kept.header.clone());
            }
        }
        let mut page = SearchPage::default();
        if let (true, Some(last)) = (hits.len() > covered.len(), covered.last()) {
            page.frontier.push(Reached::Hit(last.header.reference.clone()));
            let age = Age::of(last);
            page.next = Some(SearchToken::new(format!("{} {}", age.second, age.reference)));
        }
        let mut found = SearchHits {
            hits: covered.iter().map(|kept| kept.header.reference.clone()).collect(),
            changes: Vec::new(),
        };
        if !unknown.is_empty() {
            found.changes.push(ChangeSet { upserts: unknown, ..ChangeSet::new(SyncScope::Account) });
        }
        Ok((found, page))
    }

    /// Whether `kept` is filed where `area` looks.
    pub(super) fn lies_in(&self, kept: &Kept, area: &SearchArea) -> bool {
        let filed = &kept.header.mailboxes;
        match area {
            SearchArea::Anywhere => true,
            SearchArea::AllMail => !filed
                .iter()
                .any(|id| self.mailboxes.iter().any(|mailbox| mailbox.id == *id && mailbox.discarded().is_some())),
            SearchArea::Mailboxes(ids) => filed.iter().any(|id| ids.contains(id)),
        }
    }
}

/// Whether `query` finds `kept`, its dates read as `search` says.
fn finds(query: &SearchQuery, search: &ServerSearch, kept: &Kept) -> bool {
    let header = &kept.header;
    let at = |bound: Option<ore_core::search::DateBound>| bound.and_then(|b| b.resolve(search.now, &search.tz));
    let files = header.attachments.has_files();
    if query.unread.is_some_and(|unread| unread == header.flags.contains(ore_core::Flags::SEEN))
        || query.flagged.is_some_and(|flagged| flagged != header.flags.contains(ore_core::Flags::FLAGGED))
        || query.attachment.is_some_and(|attachment| attachment != files)
        || at(query.after).is_some_and(|after| header.received < after)
        || at(query.before).is_some_and(|before| header.received >= before)
        || query.larger.is_some_and(|larger| header.size.is_none_or(|size| size <= larger))
        || query.smaller.is_some_and(|smaller| header.size.is_none_or(|size| size >= smaller))
    {
        return false;
    }
    let body = OnceCell::new();
    let body = || body.get_or_init(|| ParsedMessage::parse(&kept.source).content().body.plain).as_str();
    query.clauses.iter().all(|group| group.iter().any(|term| holds(kept, term, &body) != term.negated))
}

/// Whether `term`'s text is in its field of `kept`, in any case; `body` reads what it says.
fn holds<'k>(kept: &Kept, term: &Term, body: &dyn Fn() -> &'k str) -> bool {
    let header = &kept.header;
    let people = |addresses: &[ore_core::Address]| {
        addresses.iter().map(|a| format!("{} <{}>", a.name, a.email)).collect::<Vec<_>>().join(", ")
    };
    let files = || header.attachments.listed().iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join("\n");
    let text = match term.field {
        Field::Any => {
            let senders = people(std::slice::from_ref(&header.from));
            let recipients = people(&[header.to.as_slice(), &header.cc, &header.bcc].concat());
            format!("{}\n{senders}\n{recipients}\n{}\n{}", header.subject, files(), body())
        }
        Field::From => people(std::slice::from_ref(&header.from)),
        Field::To => people(&header.to),
        Field::Cc => people(&header.cc),
        Field::Bcc => people(&header.bcc),
        Field::Subject => header.subject.clone(),
        Field::List => header.list_id.clone().unwrap_or_default(),
        Field::Filename => files(),
    };
    let value = if term.field == Field::List { list_id(&term.value) } else { term.value.clone() };
    text.to_lowercase().contains(&value.to_lowercase())
}

/// Where the page after `token` starts: below the last hit the page before covered.
fn after(token: &SearchToken) -> Result<Age, ServerError> {
    let garbled = || ServerError::Garbled(format!("“{token}” isn’t where a search of the demo server stopped."));
    let (second, name) = token.as_str().split_once(' ').ok_or_else(garbled)?;
    Ok(Age { second: second.parse().map_err(|_| garbled())?, reference: RemoteRef::new(name) })
}

#[cfg(test)]
mod tests;
