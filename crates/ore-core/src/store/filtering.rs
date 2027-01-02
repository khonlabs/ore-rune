//! The person's filters and blocked addresses at work ([`crate::filter`]): on mail as it arrives
//! in an account's inbox, and, when the person asks, on the mail already there. What they do is
//! triage like any other ([`MailStore::apply`]), so the server hears of it.

use jiff::Timestamp;

use crate::filter::{Actions, Filter, Sought, taken_together};
use crate::search::{BodyTexts, Matcher};
use crate::{
    AccountId, Action, Applied, MailIntent, MailStore, MailboxRole, Message, MessageId, Scope, SearchQuery, TimeZone,
    Undo,
};

/// What came of running a filter on the mail already there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filtered {
    /// How many messages it found.
    pub found: usize,
    /// What takes back what it did to them.
    pub undo: Undo,
}

impl MailStore {
    /// Runs each account's blocked addresses and filters on the mail `applied` brought to its
    /// inbox at `now`: from an address it blocks, to Junk; else whatever its filters that find it
    /// do, together. Only mail that arrived counts, as only new mail meets Gmail's filters: an
    /// account's first read, or a read back, brings mail that was there before. Mail a filter
    /// takes out of the inbox, or marks read, is no new mail.
    pub fn apply_filters(&mut self, applied: Applied, now: Timestamp) -> Applied {
        let mut quieted = Vec::new();
        for &id in &applied.arrived {
            let actions = match self.message(id) {
                Some(message) if self.lies_in(message, MailboxRole::Inbox) => self.filtering(message, now),
                _ => continue,
            };
            if actions.is_empty() {
                continue;
            }
            for action in actions {
                // What its account can't do is passed over; the rest stands.
                self.apply(&MailIntent::one(action, id), now).ok();
            }
            if self.message(id).is_none_or(|m| m.is_read() || !self.lies_in(m, MailboxRole::Inbox)) {
                quieted.push(id);
            }
        }
        let Applied { inserted, mut arrived } = applied;
        arrived.retain(|id| !quieted.contains(id));
        Applied { inserted, arrived }
    }

    /// Runs `filter` on the mail `account` already holds, out of Trash and Junk, at `now`, as it
    /// would have met it coming in: what "Also apply filter to matching conversations" does. What the
    /// person wrote to others never came in, and only what is in the inbox still is taken out of it.
    pub fn filter_existing(&mut self, account: AccountId, filter: &Filter, now: Timestamp) -> Filtered {
        let found: Vec<MessageId> = {
            let Some(sought) = filter.criteria.sought(&self.own_addresses()) else { return Filtered::default() };
            let finds = self.finder(&sought, now);
            let held = self.messages_in(Scope::AllMail);
            let held = held.iter().filter_map(|&id| self.message(id)).filter(|message| message.account == account);
            held.filter(|message| !self.is_own_outside_inbox(message, now) && finds(message)).map(|m| m.id).collect()
        };
        let mut undo = Undo::default();
        for action in self.taken(account, &[&filter.actions]) {
            let in_inbox = |id: &MessageId| self.message(*id).is_some_and(|m| self.lies_in(m, MailboxRole::Inbox));
            let meets = found.iter().copied().filter(|id| action != Action::Archive || in_inbox(id));
            let intent = MailIntent::new(action.clone(), meets);
            // What its account can't do is passed over, as with mail coming in.
            if let Ok(done) = self.apply(&intent, now) {
                undo.join(done);
            }
        }
        Filtered { found: found.len(), undo }
    }

    /// What `message`, arriving, gets from its account's blocked addresses and filters.
    fn filtering(&self, message: &Message, now: Timestamp) -> Vec<Action> {
        let Some(account) = self.account(message.account) else { return Vec::new() };
        if account.blocks(&message.from.email) {
            return vec![Action::MarkJunk];
        }
        let own = self.own_addresses();
        let finds =
            |filter: &&Filter| filter.criteria.sought(&own).is_some_and(|sought| self.finder(&sought, now)(message));
        let found: Vec<&Actions> = account.filters.iter().filter(finds).map(|filter| &filter.actions).collect();
        self.taken(account.id, &found)
    }

    /// What `filters` do together to mail of `account` that each of them found.
    fn taken(&self, account: AccountId, filters: &[&Actions]) -> Vec<Action> {
        let Some(account) = self.account(account) else { return Vec::new() };
        taken_together(filters, account.organization, |label| self.mailbox(label).is_some())
    }

    /// Says of a message whether `sought` finds it at `now`, its preview read as its body: what a
    /// filter sees of mail as it arrives, before its body is fetched.
    fn finder<'a>(&'a self, sought: &'a Sought, now: Timestamp) -> impl Fn(&Message) -> bool + 'a {
        let ready = |queries: &'a [SearchQuery]| -> Vec<(&'a SearchQuery, Matcher)> {
            queries.iter().map(|query| (query, query.matcher(now, &TimeZone::UTC))).collect()
        };
        let (asked, without) = (ready(&sought.asked), ready(&sought.without));
        move |message| {
            let mut bodies = BodyTexts::default();
            bodies.insert(message.id, &message.preview);
            let finds = |(query, matcher): &(&SearchQuery, Matcher)| {
                query.location.as_ref().is_none_or(|place| self.lies_at(message, place))
                    && self.stands(query, message)
                    && matcher.matches(message, &bodies)
            };
            asked.iter().all(finds) && !without.iter().any(finds)
        }
    }
}

#[cfg(test)]
mod tests;
