//! Drafts written here on their way to their servers ([`upload`](crate::upload)). A draft saved in
//! an account that keeps its drafts on a server is to be uploaded there, and the copy its latest
//! upload saved is its copy on the server. While an upload waits, the draft is the one to keep:
//! what the server says of its copy changes neither what it says nor that it is here, and a change
//! of its flags waits to go with the upload.

use std::cmp::Reverse;

use jiff::Timestamp;

use crate::request::{Effect, Event, step};
use crate::{
    AccountId, Deletion, DraftSave, MailStore, MailboxRole, MessageId, RefusedDraft, RemoteMailboxId, RemoteRef,
    SaveOutcome, ServerCopy, Stage, Stamp, StoreError, Upload,
};

impl MailStore {
    /// Where uploading the draft filed as message `id` stands, while its server lacks the draft's
    /// latest save.
    pub fn upload(&self, id: MessageId) -> Option<&Upload> {
        self.servers.uploads.get(&id)
    }

    /// Hands out each draft of `account`'s due to be uploaded at `now`, as it was last saved. Each
    /// is handed out once, until its upload is answered ([`answer_save`](Self::answer_save)).
    pub fn claim_saves(&mut self, account: AccountId, now: Timestamp) -> Vec<DraftSave> {
        let due: Vec<MessageId> = self
            .uploads_of(account)
            .filter(|(_, upload)| upload.stage().and_then(|stage| stage.due()).is_some_and(|at| at <= now))
            .map(|(id, _)| id)
            .collect();
        let mailbox = self.drafts_on_server(account);
        let mut saves = Vec::new();
        for id in due {
            match mailbox.clone().and_then(|mailbox| self.draft_save(account, id, mailbox, now)) {
                Some(save) => saves.push(save),
                // The account keeps its drafts on no server any more: there is nowhere to upload to.
                None => self.drop_upload(id),
            }
        }
        saves
    }

    /// Takes the server's answer to `save`, which [`claim_saves`](Self::claim_saves) handed out,
    /// at `now`. A copy saved for a draft gone meanwhile goes from the server too, and so does one
    /// saved for a draft that moved to another account, whose own upload is another server's to
    /// answer.
    pub fn answer_save(&mut self, save: &DraftSave, outcome: SaveOutcome, now: Timestamp) {
        if let (SaveOutcome::Later, Some(draft)) = (&outcome, &save.copy.draft) {
            self.servers.strays.insert((save.account, draft.clone()));
        }
        let stayed = self.messages.get(&save.message).is_some_and(|message| message.account == save.account);
        let asked = match self.servers.uploads.get(&save.message).filter(|_| stayed) {
            Some(&Upload::Going { stamp, stage: stage @ Stage::Asked { tries, .. } }) if tries == save.tries => {
                Some((stamp, stage))
            }
            _ => None,
        };
        match (asked, outcome) {
            (Some((stamp, _)), SaveOutcome::Saved(reference)) => self.saved(save, stamp, reference, now),
            (None, SaveOutcome::Saved(reference)) => self.let_go_of_copy(save.account, reference, now),
            (Some((stamp, mut stage)), SaveOutcome::Later) => {
                step(&mut stage, Event::Later(now));
                self.set_upload(save.message, Upload::Going { stamp, stage });
            }
            (Some((stamp, _)), SaveOutcome::Refused(why)) if stamp == save.stamp => {
                self.set_upload(save.message, Upload::Refused { why });
            }
            // Saved again since it was handed out: that save goes next, and may be kept.
            (Some((stamp, _)), SaveOutcome::Refused(_)) => self.set_upload(save.message, next_save(stamp, now)),
            (None, SaveOutcome::Later | SaveOutcome::Refused(_)) => {}
        }
    }

    /// The drafts written here that their servers refused to keep, still in their accounts'
    /// Drafts, newest first: kept here as saved, for the person to open or let go. One the person
    /// moved out of Drafts, to Trash say, they have let go already.
    pub fn refused_drafts(&self) -> Vec<RefusedDraft<'_>> {
        let mut refused: Vec<RefusedDraft<'_>> = (self.servers.uploads.iter())
            .filter(|&(&message, _)| self.is_draft(message))
            .filter_map(|(&message, upload)| match upload {
                Upload::Refused { why } => Some(RefusedDraft { message, draft: self.drafts.get(&message)?, why }),
                Upload::Going { .. } => None,
            })
            .collect();
        refused.sort_by_key(|refused| {
            let saved = self.messages.get(&refused.message).map(|message| message.received);
            (Reverse(saved), refused.message)
        });
        refused
    }

    /// Notes that the draft filed as message `id` was saved as `stamp` says, for its server to have
    /// that save: uploaded a moment later, once the server has any save before it.
    pub(super) fn queue_upload(&mut self, id: MessageId, stamp: Stamp) {
        let mut stage = self.servers.uploads.get(&id).and_then(Upload::stage).unwrap_or(Stage::first(stamp.date));
        step(&mut stage, Event::Again(stamp.date));
        self.set_upload(id, Upload::Going { stamp, stage });
    }

    /// Has each draft whose upload waits out its hold uploaded from `now` on. One that waits for a
    /// later try keeps its wait: its server is no nearer.
    pub(super) fn release_uploads(&mut self, now: Timestamp) {
        for (id, upload) in &mut self.servers.uploads {
            if let Upload::Going { stage, .. } = upload
                && stage.tries() == 0
                && step(stage, Event::Hurry(now)) != Effect::None
            {
                self.journal.messages.insert(*id);
            }
        }
    }

    /// Whether the draft filed as message `id` waits to be uploaded, is on its way, or was
    /// refused: whether its latest save is here alone.
    pub(super) fn is_uploading(&self, id: MessageId) -> bool {
        self.servers.uploads.contains_key(&id)
    }

    /// Whether the draft filed as message `id` is here alone as it was last saved: on no server, or
    /// its latest save on its way to one.
    pub(super) fn is_here_alone(&self, id: MessageId) -> bool {
        self.servers.copy(id).is_none() || self.is_uploading(id)
    }

    /// The Drafts of `account`'s server, where its drafts are uploaded to: none when the account
    /// keeps its drafts here alone.
    pub(super) fn drafts_on_server(&self, account: AccountId) -> Option<RemoteMailboxId> {
        self.mailbox_with_role(account, MailboxRole::Drafts)?.remote.clone()
    }

    /// Has the copy `account`'s server calls `reference`, of a draft that no longer is one there,
    /// deleted from the server at `now`, and from here where it was listed meanwhile.
    fn let_go_of_copy(&mut self, account: AccountId, reference: RemoteRef, now: Timestamp) {
        let listed = self.servers.named(account, &reference);
        if let Some(listed) = listed.filter(|listed| !self.drafts.contains_key(listed)) {
            self.remove(listed);
        }
        self.doom_named(account, reference, now);
    }

    /// Notes that the copy `account`'s server calls `reference`, which no message here is, is to
    /// be deleted from the server from `at` on.
    pub(super) fn doom_named(&mut self, account: AccountId, reference: RemoteRef, at: Timestamp) {
        let key = (account, reference);
        self.servers.doomed.insert(key.clone(), Deletion::first(at));
        self.journal.doomed.insert(key);
    }

    /// Takes back where uploading the draft filed as message `id` stood, as it was saved.
    pub(super) fn restore_upload(&mut self, id: MessageId, upload: Upload) -> Result<(), StoreError> {
        if !self.drafts.contains_key(&id) {
            return Err(StoreError::UnknownMessage(id));
        }
        let upload = match upload {
            Upload::Going { stamp, stage } => {
                if stage.tries() > 0
                    && let (Some(message), Some(draft)) = (self.messages.get(&id), self.drafts.get(&id))
                {
                    self.servers.strays.insert((message.account, draft.id.clone()));
                }
                Upload::Going { stamp, stage: stage.reopened() }
            }
            refused @ Upload::Refused { .. } => refused,
        };
        self.servers.uploads.insert(id, upload);
        Ok(())
    }

    /// The draft filed as message `id`, handed out at `now` to be uploaded to `mailbox`: none when
    /// it isn't due, or is no draft of `account`'s written here.
    fn draft_save(
        &mut self,
        account: AccountId,
        id: MessageId,
        mailbox: RemoteMailboxId,
        now: Timestamp,
    ) -> Option<DraftSave> {
        let &Upload::Going { stamp, mut stage } = self.servers.uploads.get(&id)? else { return None };
        if step(&mut stage, Event::Tick(now)) != Effect::Ask {
            return None;
        }
        let (owner, message, draft) = (self.account(account)?, self.messages.get(&id)?, self.drafts.get(&id)?);
        let save = DraftSave {
            account,
            message: id,
            copy: draft.filed(owner),
            stamp,
            mailbox,
            flags: message.flags,
            replacing: self.servers.copy(id).map(|copy| copy.reference.clone()),
            tries: stage.tries(),
        };
        self.set_upload(id, Upload::Going { stamp, stage });
        Some(save)
    }

    /// The draft `save` uploaded was saved on its server as `reference`, its latest save being
    /// `stamp`'s, at `now`: that is its copy on the server from now on, and any other goes.
    fn saved(&mut self, save: &DraftSave, stamp: Stamp, reference: RemoteRef, now: Timestamp) {
        let (account, id) = (save.account, save.message);
        let Some(mailbox) = self.mailbox_named(account, &save.mailbox).map(|mailbox| mailbox.id) else {
            // Drafts is gone from the server's list: the copy is in no mailbox known here.
            self.let_go_of_copy(account, reference, now);
            self.drop_upload(id);
            return;
        };
        // The copy it replaced the server deleted; one sync found meanwhile is deleted now.
        let had = self.servers.forget_copy(account, id).map(|copy| copy.reference);
        if let Some(had) = had.filter(|had| *had != reference && Some(had) != save.replacing.as_ref()) {
            self.doom_named(account, had, now);
        }
        // Listed before its upload was answered, it was taken for a draft written elsewhere.
        if let Some(listed) = self.servers.named(account, &reference) {
            self.remove(listed);
        }
        // Or, an upload before it never having been answered, for a copy that one left there.
        self.undoom(account, &reference);
        let flags = self.account(account).map_or(save.flags, |account| account.provider.flags_kept(save.flags));
        self.keep_copy(
            account,
            id,
            ServerCopy { reference, mailboxes: vec![mailbox], flags, wording: None, version: None },
        );
        if stamp == save.stamp {
            self.drop_upload(id);
        } else {
            // Saved again since it was handed out: that save goes next.
            self.set_upload(id, next_save(stamp, now));
        }
        // What changed here while the upload was on its way goes to the server as it would for
        // any message.
        self.changed_here(id, now);
    }

    fn set_upload(&mut self, id: MessageId, upload: Upload) {
        self.servers.uploads.insert(id, upload);
        self.journal.messages.insert(id);
    }

    fn drop_upload(&mut self, id: MessageId) {
        if self.servers.uploads.remove(&id).is_some() {
            self.journal.messages.insert(id);
        }
    }

    pub(super) fn uploads_of(&self, account: AccountId) -> impl Iterator<Item = (MessageId, &Upload)> {
        let of = move |id: &MessageId| self.messages.get(id).is_some_and(|m| m.account == account);
        self.servers.uploads.iter().filter(move |(id, _)| of(id)).map(|(id, upload)| (*id, upload))
    }
}

/// The upload of a draft saved again, as `stamp` says, while its upload before was on its way,
/// answered at `now`: it goes once the hold after that save is over.
fn next_save(stamp: Stamp, now: Timestamp) -> Upload {
    let mut stage = Stage::first(now);
    step(&mut stage, Event::Again(stamp.date));
    Upload::Going { stamp, stage }
}

#[cfg(test)]
mod tests;
