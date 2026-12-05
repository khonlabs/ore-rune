//! Search over what the store holds, every message and its header, with the words of bodies
//! from wherever they are kept.

use std::borrow::Cow;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::search::BodyIndex;
use crate::{Location, MailStore, MessageId, Scope, SearchQuery};

impl MailStore {
    /// The messages `query` finds, newest first: in `scope`, or wherever its `in:` says, asking
    /// `bodies` for the words of their bodies. Relative dates count back from `now`, and days
    /// start at midnight in `tz`.
    pub fn search(
        &self,
        query: &SearchQuery,
        scope: Scope,
        now: Timestamp,
        tz: &TimeZone,
        bodies: &dyn BodyIndex,
    ) -> Vec<MessageId> {
        let matcher = query.matcher(now, tz);
        let area = match query.location {
            None => self.messages_in(scope),
            Some(Location::Role(role)) => Cow::Owned(self.with_role(role)),
            Some(Location::Anywhere) => Cow::Owned(self.everything()),
        };
        area.iter().copied().filter(|id| self.message(*id).is_some_and(|m| matcher.matches(m, bodies))).collect()
    }
}
