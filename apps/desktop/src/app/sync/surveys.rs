//! Making sure each account's mail stands here as it does on its server. Sync follows what a
//! server says changed, so whatever it never said, or Ore once took wrongly, would stay wrong for
//! good: a message read on Gmail's page unread here, one archived there still in the Inbox. So a
//! server that can say how all its mail stands ([`Session::survey`](ore_sync::Session::survey)) is
//! asked once Ore has caught up with it, and once a day from then on, and each message it has
//! otherwise than here, or that Ore lacks and should have, is read again in its turn with sync
//! ([`MailStore::doubt_unlike`]).
//!
//! It is asked beside the account's syncing, by a worker that ends with its answer, quietly: no one
//! waits for it. Get Mail has it asked again, as someone who sees mail stand wrong here would.

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, TryRecvError};

use jiff::SignedDuration;
use ore_core::sync::mail::State;
use ore_core::{AccountId, MailStore, ServerError, Survey, SyncScope, Timestamp};

use super::Syncs;
use crate::app::serving::serve;

/// How long after a server was asked it is asked again.
const EVERY: SignedDuration = SignedDuration::from_hours(24);
/// How soon after a server was asked it may be asked again: when the person gets mail, or the
/// server couldn't say.
const SOONEST: SignedDuration = SignedDuration::from_mins(10);

/// Where asking each account's server how its mail stands is; an account not in it wasn't asked
/// since Ore opened.
#[derive(Debug, Default)]
pub(super) struct Surveys(BTreeMap<AccountId, Surveying>);

/// Where asking a server how its mail stands is.
#[derive(Debug)]
enum Surveying {
    /// It is being asked, and its answer comes here.
    Asking(Receiver<Result<Option<Survey>, ServerError>>),
    /// It was asked at `since`, and is again `after` that.
    Asked { since: Timestamp, after: SignedDuration },
    /// It doesn't say: it isn't asked again.
    Unsaid,
}

impl Surveys {
    pub(super) fn is_idle(&self) -> bool {
        !self.0.values().any(|surveying| matches!(surveying, Surveying::Asking(_)))
    }

    /// Forgets the accounts that aren't `kept`.
    pub(super) fn follow(&mut self, kept: impl Fn(&AccountId) -> bool) {
        self.0.retain(|account, _| kept(account));
    }

    /// The person asks for mail at `now`: each server not asked a moment ago is asked again, once
    /// Ore has caught up with it.
    pub(super) fn hurry(&mut self, now: Timestamp) {
        for surveying in self.0.values_mut() {
            if let Surveying::Asked { after, .. } = surveying {
                *after = SOONEST.min(*after);
            }
        }
        self.0.retain(|_, surveying| !surveying.is_due(now));
    }
}

impl Surveying {
    fn is_due(&self, now: Timestamp) -> bool {
        match self {
            // Asked later than now, it was before the clock was set back.
            Self::Asked { since, after } => *since + *after <= now || *since > now,
            Self::Asking(_) | Self::Unsaid => false,
        }
    }
}

impl Syncs {
    /// Takes in what the servers said by `now` of how their mail stands: what stands otherwise here
    /// is due to be read again at once.
    pub(super) fn take_surveys(&mut self, store: &mut MailStore, now: Timestamp) {
        for (&account, surveying) in &mut self.surveys.0 {
            let Surveying::Asking(answer) = surveying else { continue };
            *surveying = match answer.try_recv() {
                Err(TryRecvError::Empty) => continue,
                Ok(Ok(Some(survey))) => {
                    store.doubt_unlike(account, &survey, now);
                    Surveying::Asked { since: now, after: EVERY }
                }
                Ok(Ok(None)) => Surveying::Unsaid,
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => Surveying::Asked { since: now, after: SOONEST },
            };
        }
    }

    /// Asks the servers whose turn it is by `now` how their mail stands.
    pub(super) fn ask_surveys(&mut self, store: &MailStore, now: Timestamp) {
        for (&account, line) in &self.lines {
            let caught_up =
                matches!(line.syncing.state(), State::Resting { .. }) && line.syncing.state().synced_at().is_some();
            let due = self.surveys.0.get(&account).is_none_or(|surveying| surveying.is_due(now));
            if !caught_up || !due {
                continue;
            }
            let Some(session) = store.account(account).and_then(|account| self.servers.session(account)) else {
                continue;
            };
            // The worker's one job: with nowhere for more to come from, it ends once that is done.
            let started = serve("ore-survey", session, &self.wake, |session, state| session.survey(&state));
            let state = store.sync_state(account, &SyncScope::Account);
            let asking =
                started.ok().and_then(|(jobs, answer)| jobs.send(state).ok().map(|()| Surveying::Asking(answer)));
            self.surveys.0.insert(account, asking.unwrap_or(Surveying::Asked { since: now, after: SOONEST }));
        }
    }
}

#[cfg(test)]
mod tests;
