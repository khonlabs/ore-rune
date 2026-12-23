//! Mail thrown away elsewhere, on another device or its server's own page, while a change made here
//! is yet to be asked of its server. A change stands over whatever its server says
//! ([`request`](crate::request)), and most goes with Trash and Junk as with anywhere else, a flag or a
//! label. But one that files the message, made for where it lay then, would bring it back: a snooze
//! that ends as Ore opens would put mail in the Inbox that was thrown away overnight. So that filing
//! is let go of, and the message stays thrown away. A change that put it in Trash or Junk here, or
//! took it out, is about just that, and stands.

use crate::{Change, MailStore, MailboxId, MailboxRole, MessageId, Refile, ServerCopy, Stage};

impl MailStore {
    /// The change that waits for message `id`'s server to be asked, as it goes on over `copy`, what
    /// the server says of the message now. When that has it thrown away, and it wasn't before, neither
    /// this nor the request ahead of it, while that is yet to be asked, brings it back.
    pub(super) fn waiting_over(&mut self, id: MessageId, copy: &ServerCopy) -> Option<Change> {
        let waiting = self.waiting_change(id);
        let was_there = self.servers.copy(id).is_some_and(|copy| self.is_thrown_away_in(&copy.mailboxes));
        if was_there || !self.is_thrown_away_in(&copy.mailboxes) {
            return waiting;
        }
        // Put there by the request ahead of it, what waits may be what takes it out again.
        let put_there_here = self.base(id).is_some_and(|base| self.is_thrown_away_in(&base.mailboxes));
        self.leave_thrown_away(id);
        if put_there_here { waiting } else { waiting.and_then(|change| self.without_filing_back(change)) }
    }

    /// Has the request message `id`'s server is yet to be asked leave it thrown away. One it is being
    /// asked is let be: it is what the server answers.
    fn leave_thrown_away(&mut self, id: MessageId) {
        let request = self.servers.requests.get(&id).filter(|request| matches!(request.stage, Stage::Due { .. }));
        let Some(asked) = request.map(|request| request.change.clone()) else { return };
        let left = self.without_filing_back(asked.clone());
        if left.as_ref() == Some(&asked) {
            return;
        }
        match (left, self.servers.requests.get_mut(&id)) {
            (Some(change), Some(request)) => request.change = change,
            _ => drop(self.servers.requests.remove(&id)),
        }
        self.journal.messages.insert(id);
    }

    /// `change`, made to a message before it was thrown away, without what files it back in the Inbox
    /// or in any folder; whole when it names Trash or Junk itself. None when nothing is left of it.
    fn without_filing_back(&self, change: Change) -> Option<Change> {
        if change.mailboxes().any(|mailbox| self.is_thrown_away_in(&[*mailbox])) {
            return Some(change);
        }
        let refile = match change.refile {
            Some(Refile::Labels { mut add, remove }) => {
                add.retain(|label| self.role(*label) != Some(MailboxRole::Inbox));
                (!add.is_empty() || !remove.is_empty()).then_some(Refile::Labels { add, remove })
            }
            Some(Refile::To(_)) | None => None,
        };
        let left = Change { refile, ..change };
        (!left.is_empty()).then_some(left)
    }

    /// Whether a message filed in `mailboxes` is thrown away: in Trash or Junk, or in a folder there,
    /// whatever else.
    fn is_thrown_away_in(&self, mailboxes: &[MailboxId]) -> bool {
        mailboxes.iter().any(|mailbox| self.discarded_in(*mailbox).is_some())
    }
}

#[cfg(test)]
mod tests;
