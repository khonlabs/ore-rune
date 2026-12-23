//! What the person asked of an account's calendar service, and how it went: a calendar put on the
//! account's list by the id its service knows it by ([`Adding`]), and when people are busy
//! ([`Finding`]). Each is a job of the account's passes like any other
//! ([`Event::Subscribe`](super::Event::Subscribe), [`Event::FindBusy`](super::Event::FindBusy)); it is
//! followed until the job has ended: done, failed, or not asked when the account stopped before it was.

use ore_core::ServerError;

use super::State;
use crate::busy::{BusyQuery, BusyTimes};
use crate::calendar::CalendarId;

/// Adding a calendar to an account's list, by the id its service knows it by, as the person gave it: it
/// ends with the store's calendar on the list.
pub type Adding = Asked<String, CalendarId>;

/// Asking when people are busy: it ends with when each is.
pub type Finding = Asked<BusyQuery, BusyTimes>;

/// Something asked of an account's calendar service, and how it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked<Q, T> {
    question: Q,
    /// How it ended; none while its job is under way or to come.
    ended: Option<Result<T, ServerError>>,
}

impl<Q: PartialEq, T> Asked<Q, T> {
    /// `question`, just asked.
    pub fn new(question: Q) -> Self {
        Self { question, ended: None }
    }

    /// Whether `question` is what was asked.
    pub fn is_for(&self, question: &Q) -> bool {
        self.question == *question
    }

    /// How it ended: what the service answered, or why it didn't. None while it is asked.
    pub fn ended(&self) -> Option<&Result<T, ServerError>> {
        self.ended.as_ref()
    }

    /// What was asked, and how it ended, once it has.
    pub fn into_ended(self) -> Option<(Q, Result<T, ServerError>)> {
        Some((self.question, self.ended?))
    }

    /// The account's service answered its job. It ends once.
    pub fn answered(&mut self, result: Result<T, ServerError>) {
        self.ended.get_or_insert(result);
    }

    /// Ends it when the account stopped as `state` says, no pass of its being under way: its service
    /// wasn't asked.
    pub fn settle(&mut self, state: &State) {
        if let Some(why) = state.stopped_for() {
            self.answered(Err(why));
        }
    }
}

#[cfg(test)]
mod tests;
