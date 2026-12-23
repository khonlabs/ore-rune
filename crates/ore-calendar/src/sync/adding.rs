//! Adding a calendar to an account's list by the id its service knows it by, as the person asked,
//! and how that went. The adding is a job of the account's passes like any other
//! ([`Event::Subscribe`](super::Event::Subscribe)); it is followed until the job has ended: done when
//! the service put the calendar on the list, failed when it wouldn't, or when the account stopped
//! before it was asked.

use ore_core::ServerError;

use super::State;
use crate::calendar::CalendarId;

/// Adding a calendar to an account's list: the id asked for, and how it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adding {
    /// The id its service knows the calendar by, as the person gave it.
    remote: String,
    stage: Stage,
}

/// Where adding a calendar stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Stage {
    /// Its job is under way or to come.
    Asking,
    /// The calendar is on the list as this one of the store's, or isn't, for this.
    Ended(Result<CalendarId, ServerError>),
}

impl Adding {
    /// Adding the calendar its service knows by `remote`, just asked for.
    pub fn new(remote: String) -> Self {
        Self { remote, stage: Stage::Asking }
    }

    pub fn remote(&self) -> &str {
        &self.remote
    }

    /// How it ended: the store's calendar on the list, or why it isn't. None while it is asked.
    pub fn ended(&self) -> Option<&Result<CalendarId, ServerError>> {
        match &self.stage {
            Stage::Asking => None,
            Stage::Ended(result) => Some(result),
        }
    }

    /// The account's service answered its job: the calendar is on the list as `calendar` of the
    /// store's, or isn't, for why.
    pub fn answered(&mut self, result: Result<CalendarId, ServerError>) {
        if self.stage == Stage::Asking {
            self.stage = Stage::Ended(result);
        }
    }

    /// Ends it when the account stopped, `state` having no job adding it left: its service wasn't
    /// asked.
    pub fn settle(&mut self, state: &State) {
        if self.stage != Stage::Asking || state.subscribing().any(|remote| remote == self.remote) {
            return;
        }
        if let Some(why) = state.stopped_for() {
            self.stage = Stage::Ended(Err(why));
        }
    }
}

#[cfg(test)]
mod tests;
