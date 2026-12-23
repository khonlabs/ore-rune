//! New mail: which of the messages that came with a pass the person is told of, and how — each on
//! its own, or a burst as one summary — and which of the notices told have gone out of date.
//!
//! New mail is a message that arrived (only what a pass read past where its scope was read before:
//! never a first read, a reset or mail read back) and that waits to be read in an Inbox: unread, not
//! a draft, filed in an Inbox and in none of Junk, Trash, Sent or Drafts, from someone other than
//! the person, and no older than [`RECENT`] by its date. A server adding a message isn't the same as
//! one arriving: an old one leaves Spam on another device, or a mailbox is imported. Each message is
//! told of once ([`Told`]), oldest first so the newest ends on top, and more than [`BURST`] at once
//! become one [`Summary`].
//!
//! The person says which of it they are told of ([`Notify`]): none, what shows under Primary of the
//! Inbox's tabs, or all of it. What they aren't told of counts towards no burst, and is never told
//! of later, should they choose otherwise.
//!
//! A notice is out of date once none of the messages it tells of still waits to be read in an Inbox
//! — read, filed, trashed or deleted, here or on another device — and is then taken back
//! ([`Posted`]). One an earlier run of Ore left showing is taken up by the name it was posted under
//! ([`Posted::take_up`]), and goes out of date as this run's do.

use std::collections::{BTreeMap, HashSet, VecDeque};

use jiff::{SignedDuration, Timestamp};

use crate::{AccountId, Category, Flags, MailStore, MailboxRole, Message, MessageId, Scope, Tabs, ThreadId};

/// More messages than this at once are told of as one summary.
pub const BURST: usize = 5;
/// How many of a summary's messages it names, newest first: enough to tell when all are dealt with.
pub const SUMMARY_MESSAGES: usize = 50;
/// How many senders a summary names.
pub const SUMMARY_SENDERS: usize = 3;
/// How old a message may be by its date and still be new mail: a weekend with the computer asleep.
pub const RECENT: SignedDuration = SignedDuration::from_hours(3 * 24);
/// How many messages [`Told`] remembers; the oldest are forgotten first.
pub const TOLD: usize = 1000;
/// How many notices [`Posted`] keeps; the oldest are forgotten first.
pub const POSTED: usize = 200;

/// Which new mail the person is told of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Notify {
    /// None.
    Off,
    /// What shows under the Inbox's Primary tab, as Gmail tells of: all of it while the Inbox has
    /// no tabs.
    #[default]
    Primary,
    /// All of it, whichever tab it shows under.
    All,
}

impl Notify {
    /// Every choice, in the order Settings offers them.
    pub const ALL: [Self; 3] = [Self::Off, Self::Primary, Self::All];

    /// What Settings calls it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Primary => "Primary",
            Self::All => "All",
        }
    }

    /// The name it is kept under. Never changed: a choice an earlier Ore kept reads by it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Primary => "primary",
            Self::All => "all",
        }
    }

    /// The choice kept as `name`, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|notify| notify.name() == name)
    }

    /// Whether the person is told of any new mail.
    pub fn is_on(self) -> bool {
        self != Self::Off
    }
}

/// What decides which new mail the person is told of: their choice, and the tabs the Inbox has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rule {
    pub notify: Notify,
    pub tabs: Tabs,
}

impl Rule {
    /// Whether the person is told of `message`, new mail in `store`.
    fn tells_of(self, store: &MailStore, message: &Message) -> bool {
        match self.notify {
            Notify::Off => false,
            Notify::Primary => store.tab_of(message, self.tabs) == Category::Primary,
            Notify::All => true,
        }
    }
}

/// A message told of on its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewMail {
    pub message: MessageId,
    pub account: AccountId,
    pub thread: ThreadId,
    /// Who sent it, by the name people recognise.
    pub sender: String,
    pub subject: String,
    pub preview: String,
}

/// Many messages that came together, told of as one: a notice each would be a storm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub account: AccountId,
    /// How many came.
    pub count: usize,
    /// The newest of them, newest first, up to [`SUMMARY_MESSAGES`].
    pub messages: Vec<MessageId>,
    /// The first few different senders, newest first, up to [`SUMMARY_SENDERS`].
    pub senders: Vec<String>,
    /// How many different senders in all.
    pub sender_count: usize,
}

/// What the new mail of one pass comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Announcement {
    /// Each message on its own, oldest first.
    Each(Vec<NewMail>),
    Summary(Summary),
}

/// Which notice a notice is: telling of a message again, or of another burst in its account, takes
/// the earlier one's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Notice {
    Message(MessageId),
    Summary(AccountId),
}

impl Announcement {
    /// Each notice it makes, with the messages it tells of.
    pub fn notices(&self) -> Vec<(Notice, Vec<MessageId>)> {
        match self {
            Self::Each(mail) => mail.iter().map(|mail| (Notice::Message(mail.message), vec![mail.message])).collect(),
            Self::Summary(summary) => vec![(Notice::Summary(summary.account), summary.messages.clone())],
        }
    }
}

/// What to tell of the messages that `arrived` in `account`, the pass having begun at `now`: None
/// when none is new mail `rule` tells of, or every one was told of before. All the new mail is
/// noted in `told`, what `rule` leaves out too, so that none of it is told of later.
pub fn announce(
    store: &MailStore,
    account: AccountId,
    arrived: &[MessageId],
    now: Timestamp,
    rule: Rule,
    told: &mut Told,
) -> Option<Announcement> {
    let owner = store.account(account)?;
    let mut fresh: Vec<&Message> = arrived
        .iter()
        .filter_map(|id| store.message(*id))
        .filter(|message| message.account == account && waits_in_inbox(store, message))
        .filter(|message| !owner.owns(&message.from.email) && is_recent(message.received, now))
        .collect();
    fresh.sort_by_key(|message| (message.received, message.id));
    fresh.retain(|message| told.admit(message) && rule.tells_of(store, message));
    if fresh.is_empty() {
        return None;
    }
    Some(if fresh.len() > BURST {
        Announcement::Summary(summary(account, &fresh))
    } else {
        Announcement::Each(fresh.into_iter().map(new_mail).collect())
    })
}

/// Whether `message` waits to be read in an Inbox: unread, not a draft, and filed in an Inbox and in
/// none of Junk, Trash, Sent or Drafts. Labels beside the Inbox leave it there.
pub fn waits_in_inbox(store: &MailStore, message: &Message) -> bool {
    if message.flags.contains(Flags::SEEN) || message.flags.contains(Flags::DRAFT) {
        return false;
    }
    let mut in_inbox = false;
    for mailbox in message.mailboxes.iter().filter_map(|id| store.mailbox(*id)) {
        match mailbox.role {
            MailboxRole::Inbox => in_inbox = true,
            MailboxRole::Junk | MailboxRole::Trash | MailboxRole::Sent | MailboxRole::Drafts => return false,
            _ => {}
        }
    }
    in_inbox
}

/// The newest of `account`'s mail in `store` that waits in its Inbox, as many as a summary names.
fn waiting(store: &MailStore, account: AccountId) -> Vec<MessageId> {
    let Some(inbox) = store.mailbox_with_role(account, MailboxRole::Inbox) else { return Vec::new() };
    let listed = store.messages_in(Scope::Mailbox(inbox.id));
    let waits = |id: &MessageId| store.message(*id).is_some_and(|message| waits_in_inbox(store, message));
    listed.iter().copied().filter(waits).take(SUMMARY_MESSAGES).collect()
}

/// Whether a message dated `received` is recent enough at `now` to be new mail. A date in the
/// future, by a sender's clock, counts as now: neither held against the message nor letting it pass
/// for newer than the mail that just came.
pub fn is_recent(received: Timestamp, now: Timestamp) -> bool {
    now.duration_since(received).max(SignedDuration::ZERO) <= RECENT
}

fn new_mail(message: &Message) -> NewMail {
    NewMail {
        message: message.id,
        account: message.account,
        thread: message.thread,
        sender: message.from.display_name().to_owned(),
        subject: message.subject.clone(),
        preview: message.preview.clone(),
    }
}

/// `account`'s burst of `messages`, oldest first, as one summary.
fn summary(account: AccountId, messages: &[&Message]) -> Summary {
    let mut written = HashSet::new();
    let mut senders = Vec::new();
    for message in messages.iter().rev() {
        if written.insert(message.from.email.trim().to_ascii_lowercase()) && senders.len() < SUMMARY_SENDERS {
            senders.push(message.from.display_name().to_owned());
        }
    }
    Summary {
        account,
        count: messages.len(),
        messages: messages.iter().rev().take(SUMMARY_MESSAGES).map(|message| message.id).collect(),
        senders,
        sender_count: written.len(),
    }
}

/// The new mail already met, told of or left out, so that none is told of twice, or late: a message
/// read again, or a copy of one delivered twice. Copies are known by their Message-ID; a message
/// without one by its own id. Remembers the last [`TOLD`].
#[derive(Debug, Default)]
pub struct Told {
    order: VecDeque<Known>,
    known: HashSet<Known>,
}

/// How a message met is known again.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Known {
    /// By its Message-ID, whatever its case, spaces and angle brackets.
    Header(String),
    /// By its own id, having no Message-ID.
    Local(MessageId),
}

impl Told {
    pub fn new() -> Self {
        Self::default()
    }

    /// Notes `message` as met: false when it, or a copy of it, was before.
    fn admit(&mut self, message: &Message) -> bool {
        let known = known(message);
        if !self.known.insert(known.clone()) {
            return false;
        }
        self.order.push_back(known);
        if self.order.len() > TOLD
            && let Some(oldest) = self.order.pop_front()
        {
            self.known.remove(&oldest);
        }
        true
    }
}

fn known(message: &Message) -> Known {
    let header = message.message_id.as_deref().unwrap_or_default();
    let header = header.trim().trim_start_matches('<').trim_end_matches('>').trim();
    if header.is_empty() { Known::Local(message.id) } else { Known::Header(header.to_lowercase()) }
}

/// The notices showing, each with the messages it tells of, until they go out of date. Keeps the
/// last [`POSTED`].
#[derive(Debug, Default)]
pub struct Posted {
    notices: BTreeMap<Notice, Showing>,
    /// How many notices have been kept, which orders them.
    kept: u64,
}

#[derive(Debug)]
struct Showing {
    messages: Vec<MessageId>,
    /// When it was kept, in [`Posted::kept`]'s count.
    order: u64,
}

impl Posted {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.notices.is_empty()
    }

    /// Keeps each notice `announcement` makes, in place of any by the same name.
    pub fn post(&mut self, announcement: &Announcement) {
        for (notice, messages) in announcement.notices() {
            self.keep(notice, messages);
        }
    }

    /// Keeps `notice`, which an earlier run left showing, unless this one posted it anew. What a
    /// summary told of isn't known any more: it stands for the mail of its account that waits in an
    /// Inbox of `store` now.
    pub fn take_up(&mut self, notice: Notice, store: &MailStore) {
        if self.notices.contains_key(&notice) {
            return;
        }
        let messages = match notice {
            Notice::Message(message) => vec![message],
            Notice::Summary(account) => waiting(store, account),
        };
        self.keep(notice, messages);
    }

    fn keep(&mut self, notice: Notice, messages: Vec<MessageId>) {
        self.kept += 1;
        self.notices.insert(notice, Showing { messages, order: self.kept });
        if self.notices.len() > POSTED {
            let oldest = self.notices.iter().min_by_key(|(_, showing)| showing.order).map(|(notice, _)| *notice);
            if let Some(oldest) = oldest {
                self.notices.remove(&oldest);
            }
        }
    }

    /// Forgets the notices none of whose messages still waits to be read in an Inbox of `store`:
    /// those to take back, in order. A summary stays while any of its messages waits.
    pub fn out_of_date(&mut self, store: &MailStore) -> Vec<Notice> {
        let waits = |id: &MessageId| store.message(*id).is_some_and(|message| waits_in_inbox(store, message));
        let gone: Vec<Notice> = self
            .notices
            .iter()
            .filter(|(_, showing)| !showing.messages.iter().any(waits))
            .map(|(notice, _)| *notice)
            .collect();
        for notice in &gone {
            self.notices.remove(notice);
        }
        gone
    }
}

#[cfg(test)]
mod tests;
