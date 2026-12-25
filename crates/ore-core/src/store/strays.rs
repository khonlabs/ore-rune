//! Copies of drafts that uploads may have left on their servers without Ore hearing so. An upload
//! handed out may get there whatever comes of its answer: the connection is lost, the server fails
//! after keeping it, Ore closes. A copy sync then lists in Drafts is one the draft here doesn't own up
//! to: another of the one it has, or of one sent or thrown away since. It goes from the server, rather
//! than come back as a draft of its own ([`sync`](super::sync)).
//!
//! So each try at an upload is noted from the moment it is handed out, saved with the rest, until its
//! answer names its copy or says there is none, or its copy is listed, known by the Message-ID of the one
//! try: a try leaves one copy, which goes by its name from then on. One neither answered nor found stays
//! in doubt until its account's Drafts has been read up to the present [`SETTLED`] after: a copy left
//! there was listed by then. From then on such a copy was written elsewhere. A draft Ore on another
//! computer uploaded is never taken for a stray: a draft's id is of the one computer it is written on
//! ([`Draft::take_up`](crate::Draft::take_up) gives the draft an id of its own).
//!
//! Most servers give a draft written on another name, and a copy without a known one that carries the
//! draft's id is then a try's. One that changes drafts in place has the id stay on what was written on
//! or sent elsewhere, which Ore lets be and so knows by name no more ([`Work::LetGo`](crate::Work::LetGo)):
//! there the try's own Message-ID tells, and the id is not needed, which Exchange may not keep of a
//! message that was never delivered. Another device may have written on in that copy too before Ore first
//! heard of it: one changed since it was made ([`Header::revised`]) is a draft of its own.

use jiff::{SignedDuration, Timestamp};

use crate::{AccountId, DraftId, Header, MailStore, MailboxRole, MessageId, StoreError, SyncScope, UploadTry};

use super::same_message_id;

/// How long after an upload whose answer never came its copy may be yet to show: its server may
/// go on with it a while after the connection was lost, and list it a while after that.
const SETTLED: SignedDuration = SignedDuration::from_hours(1);

/// Where a try at an upload stands that may have left a copy no one here knows the name of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stray {
    /// It is on its way since `since`: its answer tells.
    Awaited { since: Timestamp },
    /// It was never answered: it was lost, or Ore closed, at `since` at the latest.
    InDoubt { since: Timestamp },
}

impl Stray {
    /// When the try went, or was lost.
    pub(super) fn since(self) -> Timestamp {
        match self {
            Self::Awaited { since } | Self::InDoubt { since } => since,
        }
    }
}

impl MailStore {
    /// The draft written here of which `header`, in Drafts on `account`'s server and not known by its
    /// name, may be a copy that an upload left there.
    pub(super) fn strayed(&self, account: AccountId, header: &Header) -> Option<&DraftId> {
        let in_place = self.changes_drafts_in_place(account);
        let is_its_copy = |upload: &&UploadTry| match in_place {
            true => went_as(upload, header) && !header.revised,
            false => header.draft_id.as_ref() == Some(&upload.draft),
        };
        self.tries(account).find(is_its_copy).map(|upload| &upload.draft)
    }

    /// Whether `header`, in Drafts on `account`'s server, is an earlier save of the draft filed as message
    /// `id` than the one its server last had: it came there before that was saved, and has the Message-ID
    /// that went with a try alone, where one written on elsewhere is another message. Where drafts change
    /// in place it may have been written on since, and that isn't told.
    pub(super) fn is_earlier_save(&self, account: AccountId, id: MessageId, header: &Header) -> bool {
        let saved = self.messages.get(&id).map(|message| message.received.as_second());
        !self.changes_drafts_in_place(account)
            && saved.is_some_and(|saved| header.received.as_second() < saved)
            && self.tries(account).any(|upload| went_as(upload, header))
    }

    /// The tries at uploads to `account`'s server that may have left a copy there.
    fn tries(&self, account: AccountId) -> impl Iterator<Item = &UploadTry> {
        self.servers.strays.keys().filter(move |upload| upload.account == account)
    }

    /// The try that left what `account`'s server lists as `header`, wherever that is now.
    pub(super) fn left_by(&self, account: AccountId, header: &Header) -> Option<UploadTry> {
        self.tries(account).find(|upload| went_as(upload, header)).cloned()
    }

    /// Notes that `upload` is handed out at `now`.
    pub(super) fn await_upload(&mut self, upload: UploadTry, now: Timestamp) {
        self.set_stray(upload, Stray::Awaited { since: now });
    }

    /// Notes that `upload` was answered, or its copy found: it left no copy but that one, if any. What a try
    /// before it left is in doubt still.
    pub(super) fn upload_answered(&mut self, upload: UploadTry) {
        if self.servers.strays.remove(&upload).is_some() {
            self.journal.strays.insert(upload);
        }
    }

    /// Notes that the answer to `upload` was lost at `now`, unless its copy was found already.
    pub(super) fn upload_lost(&mut self, upload: UploadTry, now: Timestamp) {
        if self.servers.strays.contains_key(&upload) {
            self.set_stray(upload, Stray::InDoubt { since: now });
        }
    }

    /// Notes that the answer to every upload on its way to `account`'s server was lost at `now`.
    pub(super) fn uploads_lost(&mut self, account: AccountId, now: Timestamp) {
        let awaited = |(upload, stray): (&UploadTry, &Stray)| {
            (upload.account == account && matches!(stray, Stray::Awaited { .. })).then(|| upload.clone())
        };
        let lost: Vec<UploadTry> = self.servers.strays.iter().filter_map(awaited).collect();
        for upload in lost {
            self.upload_lost(upload, now);
        }
    }

    /// `account`'s `scope` had been read up to the present by `now`: no upload to the Drafts it
    /// holds that went long enough before is in doubt any more, any copy it left having been
    /// listed.
    pub fn settle_strays(&mut self, account: AccountId, scope: &SyncScope, now: Timestamp) {
        let holds_drafts = match scope {
            SyncScope::Account => true,
            SyncScope::Mailbox(remote) => {
                self.mailbox_named(account, remote).is_some_and(|mailbox| mailbox.role == MailboxRole::Drafts)
            }
        };
        if !holds_drafts {
            return;
        }
        let settled = |upload: &UploadTry, stray: &mut Stray| {
            upload.account == account && matches!(stray, Stray::InDoubt { since } if *since + SETTLED <= now)
        };
        let settled = self.servers.strays.extract_if(.., settled);
        self.journal.strays.extend(settled.map(|(upload, _)| upload));
    }

    /// Takes back a try at an upload that may have left a copy on its account's server, having gone or
    /// been lost at `since`, as it was saved: whatever Ore closed before hearing is in doubt.
    pub(super) fn restore_stray(&mut self, upload: UploadTry, since: Timestamp) -> Result<(), StoreError> {
        if self.account(upload.account).is_none() {
            return Err(StoreError::UnknownAccount(upload.account));
        }
        self.servers.strays.insert(upload, Stray::InDoubt { since });
        Ok(())
    }

    fn set_stray(&mut self, upload: UploadTry, stray: Stray) {
        self.servers.strays.insert(upload.clone(), stray);
        self.journal.strays.insert(upload);
    }
}

/// Whether `header` has the Message-ID that went with `upload` alone.
fn went_as(upload: &UploadTry, header: &Header) -> bool {
    header.message_ids().any(|id| same_message_id(id, &upload.message_id))
}

#[cfg(test)]
mod tests;
