//! Answers that will never come. Whoever talks to an account's server may stop in the middle of what
//! it was asked, and what became of that no one can say. Left as asked it would be asked no more
//! while Ore is open, and every later change of the same message would wait behind it.

use jiff::Timestamp;

use super::journal::NameKey;
use crate::request::{Effect, Event, step};
use crate::{AccountId, MailStore, MessageId, Stage, Upload};

impl MailStore {
    /// What `account`'s server was asked and sent and hasn't answered will never be answered:
    /// whoever asked it stopped, at `now`. Each is asked again later, as one that didn't reach the
    /// server, its next try saying it may have. A draft's copy it kept all the same is told by the
    /// draft's id.
    pub fn lose_answers(&mut self, account: AccountId, now: Timestamp) {
        let of = |id: &MessageId| self.messages.get(id).is_some_and(|message| message.account == account);
        let lose = |stage: &mut Stage| step(stage, Event::Later(now)) != Effect::None;
        for (id, request) in &mut self.servers.requests {
            if of(id) && lose(&mut request.stage) {
                self.journal.messages.insert(*id);
            }
        }
        for (id, upload) in &mut self.servers.uploads {
            if let Upload::Going { stage, .. } = upload
                && of(id)
                && lose(stage)
            {
                self.journal.messages.insert(*id);
                self.servers.strays.extend(self.drafts.get(id).map(|draft| (account, draft.id.clone())));
            }
        }
        for (key, deletion) in &mut self.servers.doomed {
            if key.0 == account && deletion.stage_mut().is_some_and(lose) {
                self.journal.doomed.insert(NameKey::clone(key));
            }
        }
        for (key, doubt) in &mut self.servers.doubts {
            if key.0 == account {
                doubt.stage_mut().map(lose);
            }
        }
    }
}

#[cfg(test)]
mod tests;
