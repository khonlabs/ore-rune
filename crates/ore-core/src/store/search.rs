//! Search over what the store holds: every message, its header and, once fetched, its body.

use std::borrow::Cow;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::{Location, MailStore, MessageId, Scope, SearchQuery};

impl MailStore {
    /// The messages `query` finds, newest first: in `scope`, or wherever its `in:` says. Relative
    /// dates count back from `now`, and days start at midnight in `tz`.
    pub fn search(&self, query: &SearchQuery, scope: Scope, now: Timestamp, tz: &TimeZone) -> Vec<MessageId> {
        let matcher = query.matcher(now, tz);
        let area = match query.location {
            None => self.messages_in(scope),
            Some(Location::Role(role)) => Cow::Owned(self.with_role(role)),
            Some(Location::Anywhere) => Cow::Owned(self.everything()),
        };
        area.iter()
            .copied()
            .filter(|id| self.message(*id).is_some_and(|m| matcher.matches(m, self.body(*id))))
            .collect()
    }
}
