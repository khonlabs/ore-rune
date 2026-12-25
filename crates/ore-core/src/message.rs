use std::sync::Arc;

use jiff::Timestamp;

use crate::document::ImageSource;
use crate::store::bare_message_id;
use crate::{AccountId, Address, Category, MailboxId, MessageId, OutgoingMessage, Platform, ThreadId, display_subject};

/// A message's state flags, as IMAP and every other provider keep them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Flags(u8);

impl Flags {
    pub const SEEN: Flags = Flags(1);
    pub const FLAGGED: Flags = Flags(1 << 1);
    pub const ANSWERED: Flags = Flags(1 << 2);
    pub const FORWARDED: Flags = Flags(1 << 3);
    pub const DRAFT: Flags = Flags(1 << 4);

    pub const fn empty() -> Self {
        Self(0)
    }

    pub const fn contains(self, other: Flags) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// These flags without `other`'s.
    pub const fn difference(self, other: Flags) -> Self {
        Self(self.0 & !other.0)
    }

    /// Those of these flags that are `other`'s too.
    pub const fn intersection(self, other: Flags) -> Self {
        Self(self.0 & other.0)
    }

    pub const fn union(self, other: Flags) -> Self {
        Self(self.0 | other.0)
    }

    /// These flags with `flag` set to `on`.
    pub const fn with(self, flag: Flags, on: bool) -> Self {
        if on { Self(self.0 | flag.0) } else { Self(self.0 & !flag.0) }
    }

    /// The raw bits, for storage.
    pub const fn bits(self) -> u8 {
        self.0
    }

    pub const fn from_bits(bits: u8) -> Self {
        Self(bits & 0b1_1111)
    }
}

impl std::ops::BitOr for Flags {
    type Output = Flags;

    fn bitor(self, rhs: Flags) -> Flags {
        self.union(rhs)
    }
}

/// A file or inline image carried by a message: what the reader lists and the composer forwards.
/// The bytes stay with the body, fetched when opened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attachment {
    /// The part's place in the message's MIME tree, e.g. `1.2`: stable for the message.
    pub part: String,
    /// The file name, cleaned for showing and saving; may be empty.
    pub name: String,
    /// The name as its sender wrote it, every scalar cleaning removes spelled out
    /// ([`filename::escaped`](crate::filename::escaped)), when cleaning changed it: what the
    /// file was sent as, for the person to see.
    pub sent_as: Option<String>,
    pub mime_type: String,
    /// Decoded size in bytes, exact or estimated.
    pub size: u64,
    /// For an inline part an HTML body shows with `cid:`.
    pub content_id: Option<String>,
    /// Shown in the body rather than listed as a file.
    pub inline: bool,
}

/// The largest invitation read, in bytes: a calendar file bigger than this is no invitation.
pub const LARGEST_INVITATION: u64 = 1 << 20;

impl Attachment {
    /// The name Ore writes the file under on `platform`, and judges what opening it does by
    /// ([`filename::on_disk`](crate::filename::on_disk)).
    pub fn file_name(&self, platform: Platform) -> String {
        crate::filename::on_disk(&self.name, platform)
    }

    /// The name it goes on under in another message: the one its sender gave it, whatever the disks here
    /// take for one. A file with none has one to go by.
    pub fn sent_name(&self) -> String {
        if self.name.trim().is_empty() { self.file_name(Platform::current()) } else { self.name.clone() }
    }

    /// Whether it is a calendar file the reader reads as an invitation: `text/calendar`,
    /// `application/ics` or named `.ics`, under [`LARGEST_INVITATION`].
    pub fn is_invitation(&self) -> bool {
        let calendar = matches!(self.mime_type.as_str(), "text/calendar" | "application/ics")
            || self.name.to_lowercase().ends_with(".ics");
        calendar && self.size < LARGEST_INVITATION
    }

    /// Whether it says its message is encrypted: S/MIME's message in a file (RFC 8551 §3.2), or the
    /// part that goes before one PGP wrote (RFC 3156 §4). One S/MIME only signed is named the same,
    /// but Ore reads what that says.
    pub fn is_encryption(&self) -> bool {
        matches!(
            self.mime_type.as_str(),
            "application/pkcs7-mime" | "application/x-pkcs7-mime" | "application/pgp-encrypted"
        )
    }
}

/// What is known of a message's files and inline images.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Attachments {
    /// Each part the reader shows as a file or in the body, as the tree its server describes
    /// (IMAP, Gmail) tells them, or as Ore wrote them. A server doesn't say which pictures the
    /// page shows, nor what a part really holds: only the message read whole does.
    Listed(Vec<Attachment>),
    /// Each part as the message itself has it, read whole: nothing a server says of them later is
    /// better.
    Read(Vec<Attachment>),
    /// Its server describes no message's MIME tree (Microsoft Graph), only whether it carries
    /// files: they are listed once it is read whole.
    Unlisted { files: bool },
}

impl Attachments {
    /// Those listed: none until they are.
    pub fn listed(&self) -> &[Attachment] {
        match self {
            Self::Listed(listed) | Self::Read(listed) => listed,
            Self::Unlisted { .. } => &[],
        }
    }

    /// Gives back the room its list was grown with, for a list that is kept.
    pub(crate) fn shrink_to_fit(&mut self) {
        match self {
            Self::Listed(listed) | Self::Read(listed) => listed.shrink_to_fit(),
            Self::Unlisted { .. } => {}
        }
    }

    /// Whether it carries files a person would save, listed or not.
    pub fn has_files(&self) -> bool {
        match self {
            Self::Listed(listed) | Self::Read(listed) => listed.iter().any(|attachment| !attachment.inline),
            Self::Unlisted { files } => *files,
        }
    }

    /// The invitation it carries, for the reader to show: the first `text/calendar` part, which
    /// says what the invitation asks, else the first other calendar file. Calendars often send one
    /// invitation twice, as a version of the text and as an `invite.ics` beside it.
    pub fn invitation(&self) -> Option<&Attachment> {
        let invitations = || self.listed().iter().filter(|attachment| attachment.is_invitation());
        invitations().find(|attachment| attachment.mime_type == "text/calendar").or_else(|| invitations().next())
    }

    /// What is known of them once the message's server says `new`: that, unless the message was
    /// read whole, or the server lists none and Ore has a list.
    pub fn told(&self, new: Self) -> Self {
        match (self, &new) {
            (Self::Read(_), _) | (Self::Listed(_), Self::Unlisted { .. }) => self.clone(),
            _ => new,
        }
    }
}

impl Default for Attachments {
    fn default() -> Self {
        Self::Listed(Vec::new())
    }
}

impl From<Vec<Attachment>> for Attachments {
    fn from(listed: Vec<Attachment>) -> Self {
        Self::Listed(listed)
    }
}

impl FromIterator<Attachment> for Attachments {
    fn from_iter<I: IntoIterator<Item = Attachment>>(listed: I) -> Self {
        Self::Listed(listed.into_iter().collect())
    }
}

/// Everything the list and the reader's header need about one message. Its body is kept apart and
/// read when the message is opened.
///
/// The same people, lists and `Message-ID`s are named by one message after another, so those are
/// `Arc`s: the store keeps each once, for every message that names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub id: MessageId,
    pub account: AccountId,
    pub thread: ThreadId,
    /// Where it is filed: one folder, or any number of labels. Never a mailbox whose role
    /// [`is_derived`](crate::MailboxRole::is_derived). Sorted, without repeats.
    pub mailboxes: Arc<[MailboxId]>,
    pub from: Arc<Address>,
    pub to: Arc<[Address]>,
    pub cc: Arc<[Address]>,
    /// Known for mail sent from here (Sent, Drafts) only.
    pub bcc: Arc<[Address]>,
    pub reply_to: Arc<[Address]>,
    pub subject: String,
    /// The start of the body on one line, as list rows show it.
    pub preview: String,
    pub received: Timestamp,
    pub flags: Flags,
    /// The `Message-ID` header, without angle brackets, as the message has it: an answer names it so.
    pub message_id: Option<Arc<str>>,
    pub in_reply_to: Option<Arc<str>>,
    /// The `References` header, oldest first.
    pub references: Arc<[Arc<str>]>,
    /// The provider's own conversation id, when it has one (Gmail's `threadId`): kept so the
    /// conversation is found again whenever the store is rebuilt.
    pub thread_hint: Option<Arc<str>>,
    /// How many bytes the whole message takes on its server, when the server says (`larger:`).
    pub size: Option<u64>,
    /// The mailing list it came through, as its `List-Id` header names it (`list:`): the list's
    /// name, when it has one, and its id in angle brackets.
    pub list_id: Option<Arc<str>>,
    pub attachments: Attachments,
    /// The tab of the Inbox it came in as: its server's word for it, else Ore's guess
    /// ([`Category::guess`]). What the person sorted its sender into goes before it
    /// ([`MailStore::category_of`](crate::MailStore::category_of)).
    pub category: Category,
}

impl Message {
    pub fn is_read(&self) -> bool {
        self.flags.contains(Flags::SEEN)
    }

    pub fn is_flagged(&self) -> bool {
        self.flags.contains(Flags::FLAGGED)
    }

    pub fn is_filed_in(&self, mailbox: MailboxId) -> bool {
        self.mailboxes.binary_search(&mailbox).is_ok()
    }

    /// Whom it says it went to: those in To, then in Cc.
    pub fn recipients(&self) -> impl Iterator<Item = &Address> {
        self.to.iter().chain(self.cc.iter())
    }

    /// Files a person would save, as listed: inline images don't count.
    pub fn files(&self) -> impl Iterator<Item = &Attachment> + Clone {
        self.attachments.listed().iter().filter(|a| !a.inline)
    }

    /// Whether it carries files a person would save, listed yet or not.
    pub fn has_files(&self) -> bool {
        self.attachments.has_files()
    }

    /// The part of it that `picture`, one its page shows, is: `None` for one on the web or written
    /// into the page itself.
    pub fn pictured(&self, picture: &ImageSource) -> Option<&Attachment> {
        let ImageSource::Attached(shown) = picture else { return None };
        // A page names it in lowercase, whatever case its sender wrote.
        let is_shown = |part: &&Attachment| part.content_id.as_ref().is_some_and(|id| id.to_lowercase() == *shown);
        self.attachments.listed().iter().find(is_shown)
    }

    /// The subject to show: "(No subject)" for a blank one.
    pub fn display_subject(&self) -> &str {
        display_subject(&self.subject)
    }
}

/// A message arriving in the store: from a provider's sync, or the demo. The store gives it its
/// [`MessageId`] and conversation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewMessage {
    pub account: AccountId,
    pub mailboxes: Vec<MailboxId>,
    pub from: Arc<Address>,
    pub to: Arc<[Address]>,
    pub cc: Arc<[Address]>,
    pub bcc: Arc<[Address]>,
    pub reply_to: Arc<[Address]>,
    pub subject: String,
    pub preview: String,
    pub received: Timestamp,
    pub flags: Flags,
    pub message_id: Option<Arc<str>>,
    pub in_reply_to: Option<Arc<str>>,
    pub references: Arc<[Arc<str>]>,
    /// The provider's own conversation id, when it has one (Gmail's `threadId`).
    pub thread_hint: Option<Arc<str>>,
    /// How many bytes the whole message takes on its server, when the server says.
    pub size: Option<u64>,
    /// The mailing list it came through, as its `List-Id` header names it.
    pub list_id: Option<Arc<str>>,
    pub attachments: Attachments,
    /// The tab of the Inbox it comes in as.
    pub category: Category,
}

impl From<OutgoingMessage> for NewMessage {
    /// Whom `written` is from and to, what it is about and what it answers, as the message it is
    /// filed as: where and when, and what the list shows of it, is for whoever files it to say.
    fn from(written: OutgoingMessage) -> Self {
        Self {
            from: written.from.into(),
            to: written.to.into(),
            cc: written.cc.into(),
            bcc: written.bcc.into(),
            reply_to: written.reply_to.into(),
            subject: written.subject,
            in_reply_to: written.in_reply_to.map(Arc::from),
            references: ids(&written.references),
            ..Self::default()
        }
    }
}

/// `Message-ID`s as the store keeps those a message names: without angle brackets.
pub(crate) fn ids(named: &[String]) -> Arc<[Arc<str>]> {
    named.iter().map(|id| Arc::from(bare_message_id(id))).collect()
}

impl From<Message> for NewMessage {
    /// `message` as it would arrive again: all of it but its id and conversation, which the
    /// store gives.
    fn from(message: Message) -> Self {
        Self {
            account: message.account,
            mailboxes: message.mailboxes.to_vec(),
            from: message.from,
            to: message.to,
            cc: message.cc,
            bcc: message.bcc,
            reply_to: message.reply_to,
            subject: message.subject,
            preview: message.preview,
            received: message.received,
            flags: message.flags,
            message_id: message.message_id,
            in_reply_to: message.in_reply_to,
            references: message.references,
            thread_hint: message.thread_hint,
            size: message.size,
            list_id: message.list_id,
            attachments: message.attachments,
            category: message.category,
        }
    }
}

#[cfg(test)]
mod tests;
