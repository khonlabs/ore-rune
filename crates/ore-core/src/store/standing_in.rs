//! Stand-ins: the copy of a message sent that is filed here in Sent as it goes, until its
//! server's copy comes and takes its place, so that the message is here once. A sync may bring the
//! server's copy before the server's answer is taken in, and no stand-in is filed then.
//!
//! The server's copy is known by the name the server said it keeps it under
//! ([`Receipt::kept_as`]): the stand-in has that name from the first, and its server is to describe
//! the message all the same ([`SyncState::stand_ins`](crate::SyncState)), as it may have sent it
//! otherwise. Where the server says none, the copy is known by the Message-ID the message was handed
//! over with, which a server may change as it sends the message, and may not say it did
//! ([`Header::message_ids`]). So a stand-in left from an earlier run, which nothing told from the
//! server's copy, gives way once its account has been read up to the present since: whatever a
//! server that keeps what it sends has of the message is here by then.
//!
//! A server that sends the drafts it keeps (Outlook) says that it took a message before it sends it:
//! by its name, the message is a draft a while yet, or is nowhere. The stand-in stays through both. It
//! never gives way to a draft, and what its server says it lacks is asked for again once it has had
//! its time ([`SHOWN_WITHIN`]).

use std::sync::Arc;

use jiff::{SignedDuration, Timestamp};

use super::doubt::Doubt;
use super::drafts::{attachments, part};
use crate::{
    AccountId, Body, Category, Flags, Header, MailStore, MailboxId, MailboxRole, Message, MessageId, NewMessage,
    Queued, Receipt, RemoteRef, ServerCopy, Stage, SyncScope,
};

/// How long after a server took a message it may not have it under its name: in the middle of sending
/// it, or yet to show it in Sent.
const SHOWN_WITHIN: SignedDuration = SignedDuration::from_mins(10);

impl MailStore {
    /// The copy `account`'s server keeps in Sent of the message it took as `receipt` says, when a
    /// sync has brought it under a Message-ID that didn't tell. One brought before it went, a draft
    /// yet, isn't that.
    pub(super) fn kept_copy(&self, account: AccountId, receipt: &Receipt) -> Option<MessageId> {
        self.servers.named(account, receipt.kept_as.as_ref()?).filter(|&id| !self.is_draft(id))
    }

    /// Files the stand-in for `queued`, which its server took at `at` as `receipt` says: from, to
    /// and about what it went, saying what it said, what it enclosed too, and carrying its files. It
    /// takes the place of the draft its server sent it as (Outlook), should a sync have brought that.
    /// `None` when its account is gone, or has no Sent.
    pub(super) fn file_stand_in(&mut self, queued: &Queued, receipt: &Receipt, at: Timestamp) -> Option<MessageId> {
        let account = self.account(queued.account())?;
        let sent = self.mailbox_with_role(account.id, MailboxRole::Sent)?.id;
        let draft = &queued.draft;
        let filed = draft.filed(account);
        let new = NewMessage {
            account: account.id,
            mailboxes: vec![sent],
            from: filed.from,
            to: filed.to,
            cc: filed.cc,
            bcc: filed.bcc,
            reply_to: filed.reply_to,
            subject: filed.subject,
            preview: draft.preview(),
            received: at,
            flags: Flags::SEEN,
            message_id: Some(receipt.message_id.clone()),
            in_reply_to: filed.in_reply_to,
            references: filed.references,
            thread_hint: None,
            size: None,
            attachments: attachments(&draft.files),
            list_id: None,
            category: Category::Primary,
        };
        let unsent = receipt.kept_as.as_ref().and_then(|name| self.servers.named(new.account, name));
        let id = MessageId(self.last_message + 1);
        if let Some(unsent) = unsent {
            self.remove(unsent);
            self.passes_to(unsent, id);
        }
        // Its account and its Sent are there, found above: nothing else refuses a message.
        self.insert(id, new).ok()?;
        for (index, file) in draft.files.iter().enumerate() {
            self.journal.files.insert((id, part(index)), Arc::clone(&file.data));
        }
        self.journal.bodies.insert(id, Some(Body::text(draft.plain())));
        self.text_revision += 1;
        if let Some(reference) = receipt.kept_as.clone() {
            let copy =
                ServerCopy { reference, mailboxes: vec![sent], flags: Flags::SEEN, wording: None, version: None };
            self.keep_copy(queued.account(), id, copy);
        }
        Some(id)
    }

    /// Whether message `id` is a stand-in: filed in Sent, on its server where it has a name there, and
    /// of no size, which a server says of each message it describes.
    pub(super) fn stands_in(&self, id: MessageId) -> bool {
        self.messages.get(&id).is_some_and(|message| {
            let sent = self.mailbox_with_role(message.account, MailboxRole::Sent);
            let filed = self.servers.copy(id).map_or(&message.mailboxes, |copy| &copy.mailboxes);
            message.size.is_none() && sent.is_some_and(|sent| filed.contains(&sent.id))
        })
    }

    /// Whether `header`, which `account`'s server lists filed in `mailboxes`, is of a draft: one the
    /// server hasn't sent, whatever it said.
    pub(super) fn is_unsent(&self, account: AccountId, header: &Header, mailboxes: &[MailboxId]) -> bool {
        header.flags.contains(Flags::DRAFT) || self.is_among_drafts(account, mailboxes)
    }

    /// Whether what `account`'s server files in `mailboxes` is in Drafts.
    fn is_among_drafts(&self, account: AccountId, mailboxes: &[MailboxId]) -> bool {
        self.mailbox_with_role(account, MailboxRole::Drafts).is_some_and(|drafts| mailboxes.contains(&drafts.id))
    }

    /// Whether `account`'s server calling a message by `reference` filed in `mailboxes` tells nothing
    /// new of it: a stand-in, which it has yet to move from Drafts to Sent.
    pub(super) fn is_yet_to_be_filed(
        &self,
        account: AccountId,
        reference: &RemoteRef,
        mailboxes: &[MailboxId],
    ) -> bool {
        self.is_among_drafts(account, mailboxes)
            && self.servers.named(account, reference).is_some_and(|id| self.stands_in(id))
    }

    /// Whether `account`'s server having nothing it calls `reference` tells nothing yet: a stand-in for
    /// a message it was asked to send as a draft of its own may not show there for a while. It is asked
    /// again once that has passed, and says then.
    pub(super) fn is_yet_to_show(&mut self, account: AccountId, reference: &RemoteRef) -> bool {
        let sends_drafts = self.account(account).is_some_and(|account| account.provider.sends_drafts());
        let stand_in = self.servers.named(account, reference).filter(|&id| sends_drafts && self.stands_in(id));
        let Some(went) = stand_in.and_then(|id| self.message(id)).map(|message| message.received) else { return false };
        let shows_by = went + SHOWN_WITHIN;
        let doubt = self.servers.doubts.entry((account, reference.clone()));
        let doubt = doubt.or_insert_with(|| Doubt::Due(Stage::first(shows_by)));
        !matches!(doubt, Doubt::Due(Stage::Asked { since, .. }) if *since >= shows_by)
    }

    /// The stand-in of `account` that the message `header` describes, filed in `mailboxes`, is the
    /// server's copy of, by a name new here: it has a Message-ID that one went by, whether or not the
    /// server was to keep it by another name, and that one is filed in Sent. The one that came to the
    /// Inbox, of a message to oneself, is another copy. A draft of Ore's has no Message-ID, so it is
    /// never one.
    pub(super) fn stand_in_for(
        &self,
        account: AccountId,
        header: &Header,
        mailboxes: &[MailboxId],
    ) -> Option<MessageId> {
        let sent = self.mailbox_with_role(account, MailboxRole::Sent)?.id;
        let mut ids = header.message_ids().filter(|_| mailboxes.contains(&sent));
        let is_here_alone = |id| self.servers.copy(id).is_none() || self.stands_in(id);
        ids.find_map(|raw| self.identified(account, raw).find(|message| is_here_alone(message.id)))
            .map(|message| message.id)
    }

    /// Notes the stand-ins among the messages restored: each sent in an earlier run from an account
    /// whose server keeps what it sends, and here alone.
    pub(super) fn restore_stand_ins(&mut self) {
        let keeps_sent = |account| self.account(account).is_some_and(|account| account.provider.keeps_sent());
        let left = self.messages.values().filter(|message| {
            self.servers.copy(message.id).is_none()
                && !self.drafts.contains_key(&message.id)
                && keeps_sent(message.account)
        });
        self.stand_ins_left = left.map(|message| message.id).collect();
    }

    /// `account`'s `scope` has now been read up to the present: the stand-ins an earlier run left
    /// there give way, the server's copies having come.
    pub(super) fn relieve_stand_ins(&mut self, account: AccountId, scope: &SyncScope) {
        let mailbox = match scope {
            SyncScope::Account => None,
            SyncScope::Mailbox(remote) => match self.mailbox_named(account, remote) {
                Some(mailbox) => Some(mailbox.id),
                None => return,
            },
        };
        let relieved = |id: &MessageId| {
            self.messages.get(id).is_none_or(|message| {
                message.account == account && mailbox.is_none_or(|mailbox| message.mailboxes.contains(&mailbox))
            })
        };
        let relieved: Vec<MessageId> = self.stand_ins_left.iter().copied().filter(relieved).collect();
        for id in relieved {
            self.stand_ins_left.remove(&id);
            self.remove(id);
        }
    }

    /// `account`'s messages whose Message-ID is `raw`, whatever conversation each is in.
    pub fn identified(&self, account: AccountId, raw: &str) -> impl Iterator<Item = &Message> {
        self.threads.carriers(account, raw).iter().filter_map(|id| self.messages.get(id))
    }
}

#[cfg(test)]
pub(super) mod tests;
