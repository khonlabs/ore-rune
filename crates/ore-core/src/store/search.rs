//! Search over what the store holds, every message and its header, with the words of bodies
//! from wherever they are kept, and with what the servers found ([`server_search`](crate::server_search)):
//! where on each account's server a search looks, the page asked of it, and the hits it gives,
//! kept here.

use std::borrow::Cow;
use std::collections::HashSet;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::search::BodyIndex;
use crate::server_search::{PAGE, SearchArea, SearchHits, ServerHits, ServerSearch};
use crate::{
    AccountId, Location, MailStore, MailboxRole, MessageId, RemoteMailbox, RemoteRef, Scope, SearchQuery, SearchToken,
    StoreError,
};

impl MailStore {
    /// The messages `query` finds, newest first: in `scope`, or wherever its `in:` says, asking
    /// `bodies` for the words of their bodies. Relative dates count back from `now`, and days
    /// start at midnight in `tz`. With them, the hits `servers` found that are still where the
    /// search looks and meet what the store can judge of the query (all but its words, which were
    /// the server's to judge), and none older than their frontier.
    pub fn search(
        &self,
        query: &SearchQuery,
        scope: Scope,
        now: Timestamp,
        tz: &TimeZone,
        bodies: &dyn BodyIndex,
        servers: ServerHits<'_>,
    ) -> Vec<MessageId> {
        let matcher = query.matcher(now, tz);
        let area = match query.location {
            None => self.messages_in(scope),
            Some(Location::Role(role)) => Cow::Owned(self.with_role(role)),
            Some(Location::Anywhere) => Cow::Owned(self.everything()),
        };
        let hits: HashSet<MessageId> = servers.hits.iter().copied().collect();
        let shown = |id: &MessageId| {
            self.message(*id).is_some_and(|m| {
                servers.frontier.is_none_or(|frontier| m.received >= frontier)
                    && if hits.contains(id) { matcher.admits(m) } else { matcher.matches(m, bodies) }
            })
        };
        area.iter().copied().filter(shown).collect()
    }

    /// Where on `account`'s server a search for `query` from `scope` looks, as the store's own
    /// search does (`in:` first, then the scope), and the query to send it: Flagged asks for
    /// flagged mail. None when the account has nowhere there for it to look.
    pub fn search_area(
        &self,
        account: AccountId,
        query: &SearchQuery,
        scope: Scope,
    ) -> Option<(SearchArea, SearchQuery)> {
        let with_role = |role: MailboxRole| {
            let ids: Vec<_> =
                self.mailboxes_of(account).filter(|m| m.role == role).filter_map(|m| m.remote.clone()).collect();
            (!ids.is_empty()).then_some(SearchArea::Mailboxes(ids))
        };
        let flagged = || SearchQuery { flagged: query.flagged.or(Some(true)), ..query.clone() };
        match query.location {
            Some(Location::Role(role)) => return with_role(role).map(|area| (area, query.clone())),
            Some(Location::Anywhere) => return Some((SearchArea::Anywhere, query.clone())),
            None => {}
        }
        match scope {
            Scope::Mailbox(id) => {
                let mailbox = self.mailbox(id).filter(|m| m.account == account)?;
                match mailbox.role {
                    MailboxRole::AllMail => Some((SearchArea::AllMail, query.clone())),
                    MailboxRole::Flagged => Some((SearchArea::AllMail, flagged())),
                    _ => mailbox.remote.clone().map(|remote| (SearchArea::Mailboxes(vec![remote]), query.clone())),
                }
            }
            Scope::AllInboxes => with_role(MailboxRole::Inbox).map(|area| (area, query.clone())),
            Scope::AllSent => with_role(MailboxRole::Sent).map(|area| (area, query.clone())),
            Scope::AllMail => Some((SearchArea::AllMail, query.clone())),
            Scope::Flagged => Some((SearchArea::AllMail, flagged())),
        }
    }

    /// The page of `account`'s search on its server for `query` from `scope` that starts `after`
    /// (none: the first), at `now` in `tz`. None when the account has nowhere there for it to look
    /// ([`search_area`](Self::search_area)).
    pub fn server_search(
        &self,
        account: AccountId,
        query: &SearchQuery,
        scope: Scope,
        after: Option<SearchToken>,
        now: Timestamp,
        tz: &TimeZone,
    ) -> Option<ServerSearch> {
        let (area, query) = self.search_area(account, query, scope)?;
        let mailboxes = self
            .mailboxes_of(account)
            .filter_map(|m| {
                let id = m.remote.clone()?;
                Some(RemoteMailbox { id, role: m.role, name: m.name.clone(), path: m.path.clone() })
            })
            .collect();
        let cursors = self
            .servers
            .every_progress()
            .filter(|((of, _), _)| *of == account)
            .filter_map(|((_, scope), progress)| Some((scope.clone(), progress.cursor.clone()?)))
            .collect();
        let known = self.servers.of(account).map(|(_, copy)| copy.reference.clone()).collect();
        Some(ServerSearch { query, area, mailboxes, cursors, known, after, limit: PAGE, now, tz: tz.clone() })
    }

    /// Takes in a part of `account`'s search on its server: keeps the headers of the hits Ore
    /// lacked, and gives every hit kept here, in the order the server gave them. A change set
    /// naming a mailbox the server hasn't listed is refused, as a sync's is: the ones before it
    /// stay kept.
    pub fn take_hits(&mut self, account: AccountId, found: SearchHits) -> Result<Vec<MessageId>, StoreError> {
        for changes in found.changes {
            self.apply_changes(account, changes)?;
        }
        Ok(found.hits.iter().filter_map(|reference| self.message_named(account, reference)).collect())
    }

    /// How far back a page of `account`'s search reached, by the oldest hit of each part with more
    /// to give (`frontier`): the newest of them, as kept here.
    pub fn search_frontier(&self, account: AccountId, frontier: &[RemoteRef]) -> Option<Timestamp> {
        frontier
            .iter()
            .filter_map(|reference| self.message_named(account, reference))
            .filter_map(|id| self.message(id))
            .map(|message| message.received)
            .max()
    }
}

#[cfg(test)]
mod tests;
