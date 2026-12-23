//! Searching the servers, beside the store's own search: mail a sync never brought in is found only
//! on its server. The store shows what it finds at once; each account the search reaches is asked
//! for a page of what its server finds ([`ServerSearch`]), newest first, and answers a part at a
//! time ([`SearchHits`]): the hits, and the headers of those Ore lacked, which the store keeps from
//! then on. A page ends ([`SearchPage`]) with where the next one starts, and how far back it reached
//! (its frontier).
//!
//! A search across the accounts is an explicit state machine ([`Search`], [`step`]): each account's
//! part reads a page, has more, is done, or failed ([`Part`]); the person asks for more, or for
//! what failed again. The rows a search shows are the store's own results with the servers' hits
//! ([`ServerHits`]), held back past the frontier: mail older than how far some server's pages have
//! reached may still have hits there, and showing it would let the next page land among rows
//! already shown.

use std::collections::{BTreeMap, HashSet};

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::{
    AccountId, ChangeSet, Cursors, MessageId, RemoteMailbox, RemoteMailboxId, RemoteRef, Scope, SearchQuery,
    SearchToken, ServerError,
};

#[cfg(test)]
mod tests;

/// The most hits new to Ore one page of a search lists, per part of an account its server
/// searches apart. Hits Ore holds cost nothing and are counted in as they come.
pub const PAGE: usize = 25;

/// Where on one account's server a search looks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchArea {
    /// Every mailbox but Trash and Junk.
    AllMail,
    /// Trash and Junk too.
    Anywhere,
    /// These mailboxes alone.
    Mailboxes(Vec<RemoteMailboxId>),
}

/// One page of a search on one account's server, as its session is asked for it.
#[derive(Clone, Debug)]
pub struct ServerSearch {
    pub query: SearchQuery,
    pub area: SearchArea,
    /// The account's mailboxes as the store keeps them, for a server searched a mailbox at a time.
    pub mailboxes: Vec<RemoteMailbox>,
    /// How far sync has read each of the account's scopes. Mail on the server past that is new mail: a
    /// search leaves what of it Ore lacks to sync, unless the account's syncs say of mail Ore holds that
    /// it came ([`ChangeSet::came`]).
    pub cursors: Cursors,
    /// The messages Ore holds of the account: a hit among them is shown as it is, and only the rest
    /// are listed.
    pub known: HashSet<RemoteRef>,
    /// Where the page starts: none for the first, else the last page's [`next`](SearchPage::next).
    pub after: Option<SearchToken>,
    /// The most hits new to Ore the page lists, per part ([`PAGE`]).
    pub limit: usize,
    /// When the search runs, and where its days start, for the dates the query names.
    pub now: Timestamp,
    pub tz: TimeZone,
}

/// The hits of one part of an account its server searches apart (an IMAP mailbox, or the whole
/// account), newest first: each part is kept and shown as soon as the server has given it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchHits {
    /// Every hit the part covers, held here already or listed now.
    pub hits: Vec<RemoteRef>,
    /// The headers of the hits Ore lacked, as change sets with no cursor: they move no scope on,
    /// and none of the mail they bring arrived.
    pub changes: Vec<ChangeSet>,
}

/// Where a page of one account's search ended, once every part gave its hits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchPage {
    /// For each part with more to give, how far back the page looked there: mail older than the
    /// newest of them may have hits on the server that no page has reached yet.
    pub frontier: Vec<Reached>,
    /// Where the next page starts; none once the server has given every hit.
    pub next: Option<SearchToken>,
}

/// How far back a page looked in a part of an account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reached {
    /// As far as this hit, the oldest it covers.
    Hit(RemoteRef),
    /// As far as mail that came then, hit or not: where Ore looks through what the server found
    /// for what it can't be asked for, and may come far without a hit.
    Mail(Timestamp),
}

/// What the servers found for a search, to show with what the store finds itself
/// ([`MailStore::search`](crate::MailStore::search)).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ServerHits<'a> {
    /// The hits, kept here, in the order they came.
    pub hits: &'a [MessageId],
    /// Mail older than this is held back: some server may have hits newer than it that no page
    /// has reached yet.
    pub frontier: Option<Timestamp>,
}

/// A search on the servers, from the moment they are asked: what it looks for and from where, each
/// account it reaches with how its part stands, and the hits found so far.
#[derive(Clone, Debug, PartialEq)]
pub struct Search {
    /// The app's number for it, which tells its answers from an earlier search's.
    number: u64,
    query: SearchQuery,
    scope: Scope,
    parts: BTreeMap<AccountId, Part>,
    hits: Vec<MessageId>,
}

/// How one account's part of a search stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// Its server reads a page: the first while `after` is none. The frontier the last page left
    /// holds until this one ends.
    Reading { after: Option<SearchToken>, frontier: Option<Timestamp> },
    /// Its server gave the pages asked for, and has more from `next`.
    More { next: SearchToken, frontier: Option<Timestamp> },
    /// Its server gave every hit it has.
    Done,
    /// The page from `after` couldn't be read, for `why`: asked again, it is read from there, and
    /// the frontier the page before left holds again meanwhile.
    Failed { why: ServerError, after: Option<SearchToken>, frontier: Option<Timestamp> },
}

/// What happened to a search.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A part of `account`'s page came: these hits, kept here.
    Found { account: AccountId, hits: Vec<MessageId> },
    /// `account`'s page ended: the next starts from `next`, none once its server gave every hit;
    /// mail older than `frontier` may have hits there that no page has reached yet.
    Ended { account: AccountId, next: Option<SearchToken>, frontier: Option<Timestamp> },
    /// `account`'s page couldn't be read.
    Failed { account: AccountId, why: ServerError },
    /// The person wants more results: each account with more reads its next page, and, `again`,
    /// each that failed reads its page again.
    More { again: bool },
    /// `account` is gone: its part with it.
    Gone(AccountId),
}

/// A page to ask of an account's server: the first when `after` is none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub account: AccountId,
    pub after: Option<SearchToken>,
}

impl Search {
    /// The search numbered `number` for `query` from `scope`, on the servers of `accounts`, each
    /// asked for its first page.
    pub fn start(
        number: u64,
        query: SearchQuery,
        scope: Scope,
        accounts: impl IntoIterator<Item = AccountId>,
    ) -> (Self, Vec<Ask>) {
        let parts: BTreeMap<AccountId, Part> =
            accounts.into_iter().map(|account| (account, Part::Reading { after: None, frontier: None })).collect();
        let asks = parts.keys().map(|&account| Ask { account, after: None }).collect();
        (Self { number, query, scope, parts, hits: Vec::new() }, asks)
    }

    pub fn number(&self) -> u64 {
        self.number
    }

    pub fn query(&self) -> &SearchQuery {
        &self.query
    }

    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// Whether this is the search for `query` from `scope`.
    pub fn is_for(&self, query: &SearchQuery, scope: Scope) -> bool {
        self.query == *query && self.scope == scope
    }

    /// How `account`'s part stands; none when the search doesn't reach its server.
    pub fn part(&self, account: AccountId) -> Option<&Part> {
        self.parts.get(&account)
    }

    /// The accounts whose servers the search reaches.
    pub fn accounts(&self) -> impl Iterator<Item = AccountId> + '_ {
        self.parts.keys().copied()
    }

    /// The hits found so far, in the order they came.
    pub fn hits(&self) -> &[MessageId] {
        &self.hits
    }

    /// Mail older than this may have hits on a server that no page has reached yet: the newest of
    /// the frontiers of the parts that have more, or are reading it.
    pub fn frontier(&self) -> Option<Timestamp> {
        self.parts
            .values()
            .filter_map(|part| match part {
                Part::Reading { frontier, .. } | Part::More { frontier, .. } => *frontier,
                Part::Done | Part::Failed { .. } => None,
            })
            .max()
    }

    /// What the servers found, as the rows take it.
    pub fn server_hits(&self) -> ServerHits<'_> {
        ServerHits { hits: &self.hits, frontier: self.frontier() }
    }

    /// The accounts whose servers are reading a page.
    pub fn reading(&self) -> impl Iterator<Item = AccountId> + '_ {
        self.parts.iter().filter(|(_, part)| matches!(part, Part::Reading { .. })).map(|(&account, _)| account)
    }

    /// Whether any server has more to give.
    pub fn has_more(&self) -> bool {
        self.parts.values().any(|part| matches!(part, Part::More { .. }))
    }

    /// The accounts whose page couldn't be read, each with why.
    pub fn failures(&self) -> impl Iterator<Item = (AccountId, &ServerError)> + '_ {
        self.parts.iter().filter_map(|(&account, part)| match part {
            Part::Failed { why, .. } => Some((account, why)),
            _ => None,
        })
    }

    /// Whether no account's server has anywhere to look for it: only mail here can match.
    pub fn reaches_none(&self) -> bool {
        self.parts.is_empty()
    }
}

/// Moves `search` on by `event`. The pages to ask for.
pub fn step(search: &mut Search, event: Event) -> Vec<Ask> {
    match event {
        Event::Found { account, hits } => {
            if matches!(search.parts.get(&account), Some(Part::Reading { .. })) {
                for hit in hits {
                    if !search.hits.contains(&hit) {
                        search.hits.push(hit);
                    }
                }
            }
            Vec::new()
        }
        Event::Ended { account, next, frontier } => {
            if let Some(part @ Part::Reading { .. }) = search.parts.get_mut(&account) {
                *part = match next {
                    Some(next) => Part::More { next, frontier },
                    None => Part::Done,
                };
            }
            Vec::new()
        }
        Event::Failed { account, why } => {
            if let Some(part) = search.parts.get_mut(&account)
                && let Part::Reading { after, frontier } = part
            {
                *part = Part::Failed { why, after: after.take(), frontier: *frontier };
            }
            Vec::new()
        }
        Event::More { again } => {
            let mut asks = Vec::new();
            for (&account, part) in &mut search.parts {
                let (after, frontier) = match part {
                    Part::More { next, frontier } => (Some(next.clone()), *frontier),
                    Part::Failed { after, frontier, .. } if again => (after.clone(), *frontier),
                    _ => continue,
                };
                asks.push(Ask { account, after: after.clone() });
                *part = Part::Reading { after, frontier };
            }
            asks
        }
        Event::Gone(account) => {
            search.parts.remove(&account);
            Vec::new()
        }
    }
}
