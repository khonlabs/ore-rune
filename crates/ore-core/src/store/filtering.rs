//! The person's filters and blocked addresses at work ([`crate::filter`]): on mail as it arrives
//! in an account's inbox, and, when the person asks, on the mail already there. What they do is
//! triage like any other ([`MailStore::apply`]), so the server hears of it.

use jiff::Timestamp;

use crate::filter::Filter;
use crate::search::BodyTexts;
use crate::{
    AccountId, Action, Applied, MailIntent, MailStore, MailboxRole, Message, MessageId, SearchQuery, StoreError,
    TimeZone,
};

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
                // An action its account can't take (a label since removed) is passed over; the rest
                // stand.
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

    /// Runs `filter` on the mail `account` already holds, out of Trash and Junk, at `now`: what
    /// "Also apply filter to matching conversations" does. How many messages it found.
    pub fn filter_existing(
        &mut self,
        account: AccountId,
        filter: &Filter,
        now: Timestamp,
    ) -> Result<usize, StoreError> {
        let organization = self.account(account).ok_or(StoreError::UnknownAccount(account))?.organization;
        let Some(query) = filter.criteria.query() else { return Ok(0) };
        let found: Vec<MessageId> = self
            .messages_in(crate::Scope::AllMail)
            .iter()
            .filter_map(|&id| self.message(id))
            .filter(|message| message.account == account && self.finds(&query, message, now))
            .map(|message| message.id)
            .collect();
        if found.is_empty() {
            return Ok(0);
        }
        for action in filter.actions.taken(organization) {
            self.apply(&MailIntent::new(action, found.iter().copied()), now)?;
        }
        Ok(found.len())
    }

    /// What `message`, arriving, gets from its account's blocked addresses and filters.
    fn filtering(&self, message: &Message, now: Timestamp) -> Vec<Action> {
        let Some(account) = self.account(message.account) else { return Vec::new() };
        if account.blocks(&message.from.email) {
            return vec![Action::MarkJunk];
        }
        let mut actions: Vec<Action> = Vec::new();
        for filter in &account.filters {
            if filter.criteria.query().is_some_and(|query| self.finds(&query, message, now)) {
                for action in filter.actions.taken(account.organization) {
                    if !actions.contains(&action) {
                        actions.push(action);
                    }
                }
            }
        }
        // Trash or Junk last: a message there is past being archived or labelled.
        actions.sort_by_key(|action| matches!(action, Action::Trash | Action::MarkJunk));
        actions
    }

    /// Whether `query` finds `message` at `now`, its preview read as its body: what a filter sees
    /// of mail as it arrives, before its body is fetched.
    fn finds(&self, query: &SearchQuery, message: &Message, now: Timestamp) -> bool {
        let mut bodies = BodyTexts::default();
        bodies.insert(message.id, &message.preview);
        self.stands(query, message) && query.matcher(now, &TimeZone::UTC).matches(message, &bodies)
    }
}

#[cfg(test)]
mod tests;
