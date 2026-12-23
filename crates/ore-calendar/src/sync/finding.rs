//! Finding a time: asking an account's calendar service when people are busy, as the person did,
//! and what it said. The question is a job of the account's passes like any other
//! ([`Event::FindBusy`](super::Event::FindBusy)); it is followed until the job has ended: answered,
//! failed, or not asked when the account stopped before it was.

use ore_core::ServerError;

use super::State;
use crate::busy::{BusyQuery, BusyTimes};

/// Asking when people are busy: the question, and how it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    query: BusyQuery,
    stage: Stage,
}

/// Where asking when people are busy stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Stage {
    /// Its job is under way or to come.
    Asking,
    /// The service said when each is busy, or couldn't, for this.
    Ended(Result<BusyTimes, ServerError>),
}

impl Finding {
    /// Asking `query`, just asked.
    pub fn new(query: BusyQuery) -> Self {
        Self { query, stage: Stage::Asking }
    }

    pub fn query(&self) -> &BusyQuery {
        &self.query
    }

    /// Whether it asks `query`.
    pub fn is_for(&self, query: &BusyQuery) -> bool {
        self.query == *query
    }

    /// How it ended: when each is busy, or why that isn't known. None while it is asked.
    pub fn ended(&self) -> Option<&Result<BusyTimes, ServerError>> {
        match &self.stage {
            Stage::Asking => None,
            Stage::Ended(result) => Some(result),
        }
    }

    /// The account's service answered its job.
    pub fn answered(&mut self, result: Result<BusyTimes, ServerError>) {
        if self.stage == Stage::Asking {
            self.stage = Stage::Ended(result);
        }
    }

    /// Ends it when the account stopped, `state` having no job asking it left: its service wasn't
    /// asked.
    pub fn settle(&mut self, state: &State) {
        if self.stage != Stage::Asking || state.finding_busy().any(|query| *query == self.query) {
            return;
        }
        if let Some(why) = state.stopped_for() {
            self.stage = Stage::Ended(Err(why));
        }
    }
}

#[cfg(test)]
mod tests;
