//! Stand-ins: the copy of a message sent that is filed here in Sent as it goes, until its
//! server's copy comes and takes its place, so that the message is here once. A sync may bring the
//! server's copy before the server's answer is taken in, and no stand-in is filed then.
//!
//! The server's copy is known by the name the server said it keeps it under
//! ([`Receipt::kept_as`]): the stand-in has that name from the first, and its server is to describe
//! the message all the same ([`SyncState::stand_ins`](crate::SyncState)), as it may have sent it
//! otherwise. Where the server says none,
//! the copy is known by its Message-ID, which a server may change as it sends the message. So a
//! stand-in left from an earlier run, which nothing told from the server's copy, gives way once
//! its account has been read up to the present since: whatever a server that keeps what it sends
//! has of the message is here by then.

use std::sync::Arc;

use jiff::Timestamp;

use super::drafts::{attachments, part};
use super::message_id;
use crate::{
    AccountId, Body, Category, Flags, MailStore, MailboxRole, Message, MessageId, NewMessage, Queued, Receipt,
    ServerCopy, SyncScope,
};

impl MailStore {
    /// The copy `account`'s server keeps in Sent of the message it took as `receipt` says, when a
    /// sync has brought it. One brought before it went, a draft yet, isn't that.
    pub(super) fn kept_copy(&self, account: AccountId, receipt: &Receipt) -> Option<MessageId> {
        if let Some(name) = &receipt.kept_as {
            return self.servers.named(account, name).filter(|&id| !self.is_draft(id));
        }
        let sent = self.mailbox_with_role(account, MailboxRole::Sent)?.id;
        self.identified(account, &receipt.message_id).map(|message| message.id).find(|&id| {
            // Sent to oneself, it may be in the Inbox as well: that one is another copy.
            self.servers.copy(id).is_some_and(|copy| copy.mailboxes.binary_search(&sent).is_ok())
        })
    }

    /// Files the stand-in for `queued`, which its server took at `at` as `receipt` says: from, to
    /// and about what it went, saying what it said, what it enclosed too, and carrying its files. It
    /// takes the place of the draft its server had it as while it was put together, a file at a
    /// time (Outlook), should a sync have brought that. `None` when its account is gone, or has no
    /// Sent.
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
        if let Some(unsent) = receipt.kept_as.as_ref().and_then(|name| self.servers.named(new.account, name)) {
            self.remove(unsent);
        }
        let id = MessageId(self.last_message + 1);
        // Its account and its Sent are there, found above: nothing else refuses a message.
        self.insert(id, new).ok()?;
        for (index, file) in draft.files.iter().enumerate() {
            self.journal.files.insert((id, part(index)), Arc::clone(&file.data));
        }
        self.journal.bodies.insert(id, Body::text(draft.plain()));
        self.text_revision += 1;
        if let Some(reference) = receipt.kept_as.clone() {
            self.keep_copy(queued.account(), id, ServerCopy { reference, mailboxes: vec![sent], flags: Flags::SEEN });
        }
        Some(id)
    }

    /// Whether message `id` is a stand-in: filed in Sent, and of no size, which a server says of each
    /// message it describes.
    pub(super) fn stands_in(&self, id: MessageId) -> bool {
        self.messages.get(&id).is_some_and(|message| {
            let sent = self.mailbox_with_role(message.account, MailboxRole::Sent);
            message.size.is_none() && sent.is_some_and(|sent| message.mailboxes.contains(&sent.id))
        })
    }

    /// The stand-in of `account` that `new`, whose name is new here, is the server's copy of: it has
    /// `new`'s Message-ID and is here alone, with no copy on a server, and `new` is filed in Sent.
    /// The one that came to the Inbox, of a message to oneself, is another copy. A draft of Ore's
    /// has no Message-ID, so it is never one.
    pub(super) fn stand_in_for(&self, account: AccountId, new: &NewMessage) -> Option<MessageId> {
        let sent = self.mailbox_with_role(account, MailboxRole::Sent)?.id;
        let message_id = new.message_id.as_deref().filter(|_| new.mailboxes.contains(&sent))?;
        self.identified(account, message_id).map(|message| message.id).find(|&id| self.servers.copy(id).is_none())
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

    /// `account`'s messages whose Message-ID is `raw`, found in the conversation that names it.
    pub fn identified(&self, account: AccountId, raw: &str) -> impl Iterator<Item = &Message> {
        let wanted = message_id(Some(raw.to_owned()));
        let members = wanted.as_deref().map(|id| self.threads.conversation_naming(account, id)).unwrap_or_default();
        members.iter().filter_map(|id| self.messages.get(id)).filter(move |message| message.message_id == wanted)
    }
}

#[cfg(test)]
mod tests;
