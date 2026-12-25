//! Drafts written here on their way to their servers ([`upload`](crate::upload)). A draft saved in
//! an account that keeps its drafts on a server is to be uploaded there, and the copy its latest
//! upload saved is its copy on the server. While an upload waits, the draft is the one to keep:
//! what the server says of its copy changes neither what it says nor that it is here, and a change
//! of its flags waits to go with the upload.
//!
//! A copy is let go of once the draft has another, was sent or was thrown away: on a server that
//! changes drafts in place, only as Ore last knew it, as what the person sent or wrote on elsewhere
//! since has the same name there ([`Deletion::LettingGo`]).

use std::cmp::Reverse;

use jiff::Timestamp;

use crate::request::{Effect, Event, step};
use crate::{
    AccountId, Deletion, DraftSave, Flags, Header, Hold, MailStore, MailboxId, MailboxRole, MessageId, RefusedDraft,
    RemoteMailboxId, SaveOutcome, SavedCopy, ServerCopy, Stage, Stamp, StoreError, Upload, UploadTry,
};

mod holding;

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
        if let Some(upload) = save.as_try() {
            match &outcome {
                SaveOutcome::Saved(_) | SaveOutcome::Refused(_) => self.upload_answered(upload),
                SaveOutcome::Later => self.upload_lost(upload, now),
            }
        }
        let stayed = self.messages.get(&save.message).is_some_and(|message| message.account == save.account);
        let asked = match self.servers.uploads.get(&save.message).filter(|_| stayed) {
            Some(&Upload::Going { stamp, hold, stage: stage @ Stage::Asked { tries, .. } }) if tries == save.tries => {
                Some((stamp, hold, stage))
            }
            _ => None,
        };
        match (asked, outcome) {
            (Some((stamp, hold, _)), SaveOutcome::Saved(copy)) => self.saved(save, stamp, hold, copy, now),
            (None, SaveOutcome::Saved(copy)) => self.let_go_of_saved(save.account, copy, now),
            (Some((stamp, hold, mut stage)), SaveOutcome::Later) => {
                step(&mut stage, Event::Later(now));
                self.hold_upload(save.message, stamp, hold, stage);
            }
            (Some((stamp, ..)), SaveOutcome::Refused(why)) if stamp == save.stamp => {
                self.set_upload(save.message, Upload::Refused { why });
            }
            // Saved again since it was handed out: that save goes next, and may be kept.
            (Some((stamp, hold, _)), SaveOutcome::Refused(_)) => {
                self.hold_upload(save.message, stamp, hold, Stage::first(now));
            }
            (None, SaveOutcome::Later | SaveOutcome::Refused(_)) => {}
        }
    }

    /// The server lists `header`, which `upload` left there. Where that try, its answer lost, was at the latest
    /// save of its draft, it is answered so: that is the draft's copy, whatever became of it there since.
    pub(super) fn upload_found(&mut self, upload: &UploadTry, header: &Header) {
        let Some(id) = self.draft_message(&upload.draft).filter(|&id| self.has_all_from(id, upload)) else { return };
        let Some(flags) = self.messages.get(&id).map(|message| message.flags) else { return };
        let drafts = self.mailbox_with_role(upload.account, MailboxRole::Drafts).map(|drafts| drafts.id);
        if let Some(drafts) = drafts {
            self.take_copy(id, header.reference.clone().into(), drafts, flags, header.received);
            self.drop_upload(id);
            self.changed_here(id, header.received);
        }
    }

    /// Whether the server had all that the draft filed as message `id`, waiting to be uploaded again, says
    /// from `upload`. A server makes a message whole or not at all, but for Outlook, which is given the
    /// files of a large one after.
    fn has_all_from(&self, id: MessageId, upload: &UploadTry) -> bool {
        let Some(Upload::Going { stamp, stage: Stage::Due { tries, .. }, .. }) = self.servers.uploads.get(&id) else {
            return false;
        };
        let (Some(message), Some(draft)) = (self.messages.get(&id), self.drafts.get(&id)) else { return false };
        let Some(owner) = self.account(message.account).filter(|owner| owner.id == upload.account) else {
            return false;
        };
        let from = draft.filed(owner).from.email;
        let is_latest = (1..=*tries).any(|tries| stamp.of_try(tries).message_id(&from) == upload.message_id);
        let carries_none = draft.files.is_empty() && draft.pictures.is_empty();
        is_latest && (carries_none || !owner.provider.changes_drafts_in_place())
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

    /// Whether the server lacks the latest save of the draft filed as message `id`: it waits to be
    /// uploaded, is on its way, or was refused.
    pub(super) fn is_uploading(&self, id: MessageId) -> bool {
        self.servers.uploads.contains_key(&id)
    }

    /// Whether the draft filed as message `id` waits to be uploaded or is on its way, for what
    /// changes of it meanwhile to be asked of the copy that comes of that. One refused stays here
    /// until it is saved again: nothing is on its way to wait for.
    pub(super) fn awaits_upload(&self, id: MessageId) -> bool {
        matches!(self.servers.uploads.get(&id), Some(Upload::Going { .. }))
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

    /// Lets go, at `now`, of the copy on its server of message `id`, a draft that goes from here or
    /// from the account.
    pub(super) fn let_go_of_copy(&mut self, id: MessageId, now: Timestamp) {
        let Some(copy) = self.servers.copy(id) else { return };
        self.delete_copy(id, Deletion::letting_go(copy.version.clone(), now));
    }

    /// Lets go, at `now`, of `copy`, which `account`'s server saved of a draft that no longer is one
    /// there, and of the message it was listed as meanwhile.
    fn let_go_of_saved(&mut self, account: AccountId, copy: SavedCopy, now: Timestamp) {
        let listed = self.servers.named(account, &copy.reference);
        if let Some(listed) = listed.filter(|listed| !self.drafts.contains_key(listed)) {
            self.remove(listed);
        }
        self.doom_named(account, copy.reference, Deletion::letting_go(copy.version, now));
    }

    /// Takes back where uploading the draft filed as message `id` stood, as it was saved.
    pub(super) fn restore_upload(&mut self, id: MessageId, upload: Upload) -> Result<(), StoreError> {
        if !self.drafts.contains_key(&id) {
            return Err(StoreError::UnknownMessage(id));
        }
        let upload = match upload {
            Upload::Going { stamp, hold, stage } => Upload::Going { stamp, hold, stage: stage.reopened() },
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
        let &Upload::Going { stamp, hold, mut stage } = self.servers.uploads.get(&id)? else { return None };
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
            tries: stage.tries(),
        };
        if let Some(upload) = save.as_try() {
            self.await_upload(upload, now);
        }
        self.set_upload(id, Upload::Going { stamp, hold: hold.handed_out(now), stage });
        Some(save)
    }

    /// The draft `save` uploaded was saved on its server as `kept`, its latest save being `stamp`'s, at
    /// `now`: that is its copy on the server from now on, and any other is let go of. A later save waits
    /// out `hold`.
    fn saved(&mut self, save: &DraftSave, stamp: Stamp, hold: Hold, kept: SavedCopy, now: Timestamp) {
        let (account, id) = (save.account, save.message);
        let Some(mailbox) = self.mailbox_named(account, &save.mailbox).map(|mailbox| mailbox.id) else {
            // Drafts is gone from the server's list: the copy is in no mailbox known here.
            self.let_go_of_saved(account, kept, now);
            self.drop_upload(id);
            return;
        };
        self.take_copy(id, kept, mailbox, save.flags, now);
        if stamp == save.stamp {
            self.drop_upload(id);
        } else {
            // Saved again since it was handed out: that save goes next.
            self.hold_upload(id, stamp, hold, Stage::first(now));
        }
        // What changed here while the upload was on its way goes to the server as it would for
        // any message.
        self.changed_here(id, now);
    }

    /// Has `kept`, made in `mailbox` of the draft filed as message `id` as that was flagged, `flags`, be its copy
    /// on its server from `now` on. The one it takes the place of goes.
    fn take_copy(&mut self, id: MessageId, kept: SavedCopy, mailbox: MailboxId, flags: Flags, now: Timestamp) {
        let Some(account) = self.messages.get(&id).map(|message| message.account) else { return };
        let SavedCopy { reference, version, wording } = kept;
        // One sync found left by a try before may be this one.
        if self.servers.copy(id).is_some_and(|had| had.reference.as_ref() != Some(&reference)) {
            self.let_go_of_copy(id, now);
        }
        self.servers.forget_copy(account, id);
        // Listed before its upload was answered, it was taken for a draft written elsewhere.
        if let Some(listed) = self.servers.named(account, &reference) {
            self.remove(listed);
        }
        // Or, an upload before it never having been answered, for a copy that one left there.
        self.undoom(account, &reference);
        let flags = self.account(account).map_or(flags, |account| account.provider.flags_kept(flags));
        let copy = ServerCopy { reference: Some(reference), mailboxes: [mailbox].into(), flags, wording, version };
        self.keep_copy(account, id, copy);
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

#[cfg(test)]
mod tests;
