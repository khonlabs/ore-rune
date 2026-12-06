//! A search of an account's calendar service that the person asked for, and how it went. Its reads
//! are jobs of the account's passes like any other ([`Event::Search`](super::Event::Search)); it
//! follows them until none is left: done when each calendar answered, failed when one couldn't be
//! read, or the account stopped before they all were.

use ore_core::ServerError;

use super::{EventRead, State};

/// A search of an account's calendar service: the words asked for, and how it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    /// The words the service's search was asked for, each on every calendar searched.
    words: Vec<String>,
    stage: Stage,
}

/// Where a search stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Stage {
    /// Some of its reads are under way or to come: `missed` is why the first that failed did.
    Reading { missed: Option<ServerError> },
    /// None is left.
    Ended(Result<(), ServerError>),
}

/// How a search of an account's calendar service stands, as the person is shown it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Searched {
    /// The calendars are being searched.
    Searching,
    /// Every calendar searched answered: what the service found is in the store.
    Done,
    /// A calendar couldn't be searched, or the account stopped before they all were, for this.
    Failed(ServerError),
}

impl Search {
    /// A search for `words` just asked for: until its reads are seen to have ended, it reads.
    pub fn new(words: Vec<String>) -> Self {
        Self { words, stage: Stage::Reading { missed: None } }
    }

    /// Whether it asked for `words`.
    pub fn is_for(&self, words: &[String]) -> bool {
        self.words == words
    }

    pub fn searched(&self) -> Searched {
        match &self.stage {
            Stage::Reading { .. } => Searched::Searching,
            Stage::Ended(Ok(())) => Searched::Done,
            Stage::Ended(Err(why)) => Searched::Failed(why.clone()),
        }
    }

    /// A read the account's worker made failed for `why`: when it was one of this search's, the
    /// search fails once its other reads have ended.
    pub fn failed(&mut self, read: &EventRead, why: &ServerError) {
        let asks = matches!(read, EventRead::Matching(words) if self.words.contains(words));
        if let Stage::Reading { missed: missed @ None } = &mut self.stage
            && asks
        {
            *missed = Some(why.clone());
        }
    }

    /// Ends it when `state`, the account's, has none of its reads left: failed when one did, or
    /// when the account stopped before they all were made; done otherwise.
    pub fn settle(&mut self, state: &State) {
        let Stage::Reading { missed } = &mut self.stage else { return };
        if state.searching().any(|(_, words)| self.words.iter().any(|asked| asked == words)) {
            return;
        }
        let stopped = match state {
            State::Paused { error, .. } => Some(error.clone()),
            State::SignedOut => Some(ServerError::NoCredentials),
            State::Resting { .. } | State::Working(_) => None,
        };
        self.stage = Stage::Ended(match missed.take().or(stopped) {
            Some(why) => Err(why),
            None => Ok(()),
        });
    }
}
