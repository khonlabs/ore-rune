//! Search over what the store holds, every message and its header, with the words of bodies
//! from wherever they are kept, and with what the servers found ([`server_search`](crate::server_search)):
//! where on each account's server a search looks, the page asked of it, and the hits it gives,
//! kept here. The rest of a conversation is asked of its server the same way
//! ([`thread_search`](crate::thread_search)), and what it has kept here too.

use std::collections::HashSet;
use std::num::NonZero;
use std::sync::LazyLock;
use std::thread;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::search::BodyIndex;
use crate::server_search::{PAGE, Reached, SearchArea, SearchHits, ServerHits, ServerSearch};
use crate::thread_search::ThreadSearch;
use crate::{
    Account, AccountId, Categories, ChangeSet, Cursors, Location, MailStore, MailboxRole, Message, MessageId,
    RemoteMailbox, Scope, SearchQuery, SearchToken, StoreError, ThreadId, normalize_message_id,
};

/// How many threads the machine runs at once.
static THREADS: LazyLock<usize> = LazyLock::new(|| thread::available_parallelism().map_or(1, NonZero::get));

/// How many messages one thread looks through before another is worth starting.
const PART: usize = 2_000;

/// Those of `ids` that `is` says, in their order. A search reads every message where it looks, at each
/// letter typed, and the list waits for it: every processor there is reads its part of them.
fn those_that(ids: &[MessageId], is: impl Fn(MessageId) -> bool + Sync) -> Vec<MessageId> {
    let look = |ids: &[MessageId]| -> Vec<MessageId> { ids.iter().copied().filter(|&id| is(id)).collect() };
    let part = ids.len().div_ceil(*THREADS).max(PART);
    if ids.len() <= part {
        return look(ids);
    }
    let mut found = vec![Vec::new(); ids.len().div_ceil(part)];
    thread::scope(|scope| {
        for (ids, found) in ids.chunks(part).zip(&mut found) {
            scope.spawn(|| *found = look(ids));
        }
    });
    found.concat()
}

impl MailStore {
    /// The messages `query` finds, newest first, in `scope`, or wherever its `in:` says: of those
    /// [`looked_in`](Self::looked_in), what [`search_among`](Self::search_among) finds.
    pub fn search(
        &self,
        query: &SearchQuery,
        scope: Scope,
        now: Timestamp,
        tz: &TimeZone,
        bodies: &dyn BodyIndex,
        servers: ServerHits<'_>,
    ) -> Vec<MessageId> {
        self.search_among(&self.looked_in(query, scope), query, now, tz, bodies, servers)
    }

    /// What the person looks for by typing `typed`, `me` being any address of an account of theirs.
    pub fn read_search(&self, typed: &str) -> SearchQuery {
        SearchQuery::parse(typed).read_by(&self.own_addresses())
    }

    /// Every address of the person's, in any of their accounts.
    pub(super) fn own_addresses(&self) -> Vec<&str> {
        self.accounts.iter().flat_map(Account::own_addresses).collect()
    }

    /// The messages a search for `query` from `scope` looks among, newest first.
    pub fn looked_in(&self, query: &SearchQuery, scope: Scope) -> Vec<MessageId> {
        match &query.location {
            None => self.messages_in(scope),
            Some(Location::Snoozed) => self.messages_in(Scope::Snoozed),
            Some(Location::Anywhere) => self.everything(),
            Some(place) => self.in_any_of(self.mailboxes.iter().filter(|mailbox| place.is(mailbox))),
        }
    }

    /// Whether `message` is among what a search of `place` looks in.
    pub(super) fn lies_at(&self, message: &Message, place: &Location) -> bool {
        match place {
            Location::Snoozed => self.snoozed_until(message.id).is_some(),
            Location::Anywhere => true,
            place => message.mailboxes.iter().filter_map(|id| self.mailbox(*id)).any(|mailbox| place.is(mailbox)),
        }
    }

    /// Those of `messages` that `query` finds, wherever they lie, in their order, asking `bodies` for the
    /// words of their bodies. Relative dates count back from `now`, and days start at midnight in `tz`.
    /// With them, those of the hits `servers` found that meet what the store can judge of the query (all
    /// but its words, which were the server's to judge), and none older than their frontier.
    pub fn search_among(
        &self,
        messages: &[MessageId],
        query: &SearchQuery,
        now: Timestamp,
        tz: &TimeZone,
        bodies: &dyn BodyIndex,
        servers: ServerHits<'_>,
    ) -> Vec<MessageId> {
        let matcher = query.matcher(now, tz);
        let hits: HashSet<MessageId> = servers.hits.iter().copied().collect();
        those_that(messages, |id| {
            self.message(id).is_some_and(|m| {
                servers.frontier.is_none_or(|frontier| m.received >= frontier)
                    && self.stands(query, m)
                    && if hits.contains(&id) { matcher.admits(m) } else { matcher.matches(m, bodies) }
            })
        })
    }

    /// Whether `message` is sorted, marked and muted as `query` asks (`category:`, `is:important`,
    /// `is:muted`), and out of where it leaves out (`-label:`): what the store knows of mail beyond
    /// the message itself. Mail of an account that marks no importance isn't important.
    pub fn stands(&self, query: &SearchQuery, message: &Message) -> bool {
        query.categories.is_none_or(|categories| categories.has(self.category_of(message)))
            && query.important.is_none_or(|important| important == (self.importance(message) == Some(true)))
            && query.muted.is_none_or(|muted| muted == self.is_muted(message.id))
            && !query.outside.iter().any(|place| self.lies_at(message, place))
    }

    /// Where on `account`'s server a search for `query` from `scope` looks, as the store's own
    /// search does (`in:` first, then the scope), and the query to send it: what that server can
    /// judge of it ([`asked_of`](Self::asked_of)), and from Flagged, flagged mail. None when the
    /// account has nowhere there for it to look, or nothing is left to ask.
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
        let mut asked = self.asked_of(account, query)?;
        let area = match (&query.location, scope) {
            // Snoozing is known here alone.
            (Some(Location::Snoozed), _) | (None, Scope::Snoozed) => return None,
            (Some(Location::Anywhere), _) => SearchArea::Anywhere,
            (Some(place), _) => {
                let ids: Vec<_> =
                    self.mailboxes_of(account).filter(|m| place.is(m)).filter_map(|m| m.remote.clone()).collect();
                (!ids.is_empty()).then_some(SearchArea::Mailboxes(ids))?
            }
            (None, Scope::Mailbox(id)) => {
                let mailbox = self.mailbox(id).filter(|m| m.account == account)?;
                match mailbox.role {
                    MailboxRole::AllMail => SearchArea::AllMail,
                    MailboxRole::Flagged => {
                        asked.flagged = asked.flagged.or(Some(true));
                        SearchArea::AllMail
                    }
                    _ => SearchArea::Mailboxes(vec![mailbox.remote.clone()?]),
                }
            }
            (None, Scope::AllInboxes) => with_role(MailboxRole::Inbox)?,
            (None, Scope::AllSent) => with_role(MailboxRole::Sent)?,
            (None, Scope::AllMail) => SearchArea::AllMail,
            (None, Scope::Flagged) => {
                asked.flagged = asked.flagged.or(Some(true));
                SearchArea::AllMail
            }
        };
        (!asked.is_empty()).then_some((area, asked))
    }

    /// What `account`'s server can judge of `query`: its category and importance only where
    /// the server sorts mail itself, and never muting, which is known here alone, nor the places it
    /// leaves out. Its hits are judged by the whole query here ([`stands`](Self::stands)). None when
    /// its server has nothing that can meet it: muted mail, important mail of an account that marks
    /// none, or mail in no category.
    fn asked_of(&self, account: AccountId, query: &SearchQuery) -> Option<SearchQuery> {
        let marks = self.mailbox_with_role(account, MailboxRole::Important).is_some();
        let nowhere = query.categories.is_some_and(Categories::is_empty);
        if nowhere || query.muted == Some(true) || (query.important == Some(true) && !marks) {
            return None;
        }
        let sorts = self.account(account)?.provider.sorts_mail();
        Some(SearchQuery {
            muted: None,
            outside: Vec::new(),
            important: query.important.filter(|_| sorts && marks),
            categories: query.categories.filter(|_| sorts),
            ..query.clone()
        })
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
        Some(ServerSearch {
            query,
            area,
            mailboxes: self.remote_mailboxes(account),
            cursors: self.cursors(account),
            known: self.servers.known(account, None),
            after,
            limit: PAGE,
            now,
            tz: tz.clone(),
        })
    }

    /// Takes in a part of `account`'s search on its server, asked while sync had read its scopes up
    /// to `cursors` ([`ServerSearch::cursors`]): keeps the headers of the hits Ore lacks
    /// ([`doubt`](super::doubt)), and gives every hit kept here, in the order the server gave
    /// them. A change set naming a mailbox the server hasn't listed is refused, as a sync's is: the
    /// ones before it stay kept.
    pub fn take_hits(
        &mut self,
        account: AccountId,
        cursors: &Cursors,
        found: SearchHits,
    ) -> Result<Vec<MessageId>, StoreError> {
        self.take_found(account, cursors, found.changes)?;
        Ok(found.hits.iter().filter_map(|reference| self.message_named(account, reference)).collect())
    }

    /// What to ask the server of `message`'s account for the rest of its conversation: the account,
    /// the conversation as it stands here, and the search. None when there is nothing to ask:
    /// `message` isn't here, its account's server keeps no mail older than sync has read outside
    /// Trash and Junk ([`older_mail`](Self::older_mail)), or the conversation carries nothing to
    /// find it by.
    pub fn thread_search(&self, message: MessageId) -> Option<(AccountId, ThreadId, ThreadSearch)> {
        let opened = self.message(message)?;
        let account = opened.account;
        if !self.older_mail(Scope::AllMail).iter().any(|behind| behind.account == account) {
            return None;
        }
        let mut members: Vec<_> =
            self.thread_members(opened.thread).iter().filter_map(|&id| self.message(id)).collect();
        members.sort_by_key(|member| (member.received, member.id));
        let hint =
            members.iter().filter_map(|member| member.thread_hint.as_deref()).find(|hint| !hint.trim().is_empty());
        let mut seen = HashSet::new();
        let message_ids: Vec<String> = members
            .iter()
            .flat_map(|member| member.references.iter().chain(&member.in_reply_to).chain(&member.message_id))
            .map(|id| normalize_message_id(id))
            .filter(|id| !id.is_empty() && seen.insert(id.clone()))
            .collect();
        if hint.is_none() && message_ids.is_empty() {
            return None;
        }
        let search = ThreadSearch {
            hint: hint.map(str::to_owned),
            message_ids,
            mailboxes: self.remote_mailboxes(account),
            cursors: self.cursors(account),
            known: self.servers.known(account, None),
        };
        Some((account, opened.thread, search))
    }

    /// Takes in what `account`'s server has of a conversation that Ore lacked (`found`), asked while
    /// sync had read its scopes up to `cursors` ([`ThreadSearch::cursors`]), as
    /// [`take_hits`](Self::take_hits) takes hits. The messages new to Ore.
    pub fn take_thread(
        &mut self,
        account: AccountId,
        cursors: &Cursors,
        found: Vec<ChangeSet>,
    ) -> Result<Vec<MessageId>, StoreError> {
        self.take_found(account, cursors, found)
    }

    /// `account`'s mailboxes as its server lists them, for a search on it.
    fn remote_mailboxes(&self, account: AccountId) -> Vec<RemoteMailbox> {
        self.mailboxes_of(account)
            .filter_map(|m| {
                let id = m.remote.clone()?;
                let (name, path) = (m.name.clone(), m.path.clone());
                Some(RemoteMailbox { id, role: m.role, name, path, within: m.within, formerly: None })
            })
            .collect()
    }

    /// How far sync has read each of `account`'s scopes that it has read.
    fn cursors(&self, account: AccountId) -> Cursors {
        self.servers
            .every_progress()
            .filter(|((of, _), _)| *of == account)
            .filter_map(|((_, scope), progress)| Some((scope.clone(), progress.cursor.clone()?)))
            .collect()
    }

    /// How far back a page of `account`'s search reached, by how far it did in each part with more
    /// to give (`frontier`): the newest of them.
    pub fn search_frontier(&self, account: AccountId, frontier: &[Reached]) -> Option<Timestamp> {
        frontier
            .iter()
            .filter_map(|reached| match reached {
                Reached::Hit(hit) => {
                    self.message_named(account, hit).and_then(|id| self.message(id)).map(|hit| hit.received)
                }
                Reached::Mail(came) => Some(*came),
            })
            .max()
    }
}

#[cfg(test)]
mod tests;
