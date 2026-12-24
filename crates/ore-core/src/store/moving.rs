//! Moving mail to a mailbox the person points at: where messages can go ([`MailStore::move_targets`]),
//! what going there does ([`MailStore::move_to`]), picked in a menu, and what letting go of mail on it
//! does ([`MailStore::file_into`]). Pointing at a mailbox with a part of its own says what that part
//! does: in Trash mail is thrown away, in Junk the server's filter learns of it. How far into the
//! conversations they lie in such a change goes is [`MailStore::reach`]'s, however it is asked for.

use std::collections::BTreeSet;

use jiff::Timestamp;

use super::normalize_message_id;
use crate::ids::each_once;
use crate::{Action, MailIntent, MailStore, Mailbox, MailboxId, MailboxRole, Message, MessageId, Scope, ThreadId};

/// How much of a conversation the person had seen when they did something to it whole, which tells
/// what comes of it later that they did it to ([`MailStore::reach_brought`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    /// When they did it.
    pub at: Timestamp,
    /// When the newest message of it here from someone else had come: `None` where it had none. What
    /// they wrote themselves says nothing of what they had read.
    pub newest: Option<Timestamp>,
    /// The Message-IDs of the messages of it that were here, which it was done to then, normalised.
    pub held: BTreeSet<String>,
}

impl MailStore {
    /// The mailboxes `messages`, whose rows show `rows` whole, can be moved to together at `now`, in
    /// sidebar order: their account's that take moved mail ([`Mailbox::takes_moved_mail`]), but
    /// not one every message is in already, nor one that would change nothing, as archiving does to
    /// what the person sent. None when they are of more than one account, as each is moved among its
    /// own account's mailboxes, or when there are none.
    pub fn move_targets<'a>(
        &'a self,
        messages: &[&Message],
        rows: &[Vec<&Message>],
        now: Timestamp,
    ) -> Vec<&'a Mailbox> {
        self.targets(messages, rows, now).collect()
    }

    /// Whether there is any mailbox `messages` can be moved to ([`move_targets`](Self::move_targets)),
    /// without working out every one.
    pub fn can_move(&self, messages: &[&Message], rows: &[Vec<&Message>], now: Timestamp) -> bool {
        self.targets(messages, rows, now).next().is_some()
    }

    fn targets<'a>(
        &'a self,
        messages: &[&Message],
        rows: &[Vec<&Message>],
        now: Timestamp,
    ) -> impl Iterator<Item = &'a Mailbox> {
        let ids = |messages: &[&Message]| -> Vec<MessageId> { messages.iter().map(|message| message.id).collect() };
        let (moved, conversations) = (ids(messages), rows.iter().map(|row| ids(row)).collect::<Vec<_>>());
        // Mail always moves into the person's own mailbox it isn't in: only the rest is worked out.
        let leads_somewhere = move |mailbox: &Mailbox| {
            mailbox.role == MailboxRole::Custom
                || self.file_into(&moved, mailbox.id, Scope::AllMail, &conversations, now).is_some()
        };
        let of_account = messages.first().into_iter().flat_map(|first| self.mailboxes_of(first.account));
        of_account.filter(move |mailbox| takes(mailbox, messages) && leads_somewhere(mailbox))
    }

    /// What moving `messages` to mailbox `to` from the `open` scope is: what `to`'s role says is done
    /// to mail that goes there, as the command of that name does it, and into a folder or label of the
    /// person's a [`Action::Move`], where mail has labels, out of the open mailbox. `None` where mail
    /// isn't moved ([`MailboxRole::takes_moved_mail`]).
    pub fn move_to(&self, messages: &[MessageId], to: MailboxId, open: Scope) -> Option<MailIntent> {
        let action = match self.mailbox(to)?.role {
            MailboxRole::Inbox => Action::MoveToInbox,
            MailboxRole::Archive => Action::Archive,
            MailboxRole::Junk => Action::MarkJunk,
            MailboxRole::Trash => Action::Trash,
            MailboxRole::Custom => Action::Move { to, from: self.moved_out_of(messages, open) },
            MailboxRole::Flagged
            | MailboxRole::Important
            | MailboxRole::Drafts
            | MailboxRole::Sent
            | MailboxRole::AllMail => return None,
        };
        Some(MailIntent::new(action, messages.iter().copied()))
    }

    /// The mailbox moving `messages` from the `open` scope takes them out of: the open one, while any
    /// of them is in it.
    fn moved_out_of(&self, messages: &[MessageId], open: Scope) -> Option<MailboxId> {
        let Scope::Mailbox(open) = open else { return None };
        let holds = |id: &MessageId| self.message(*id).is_some_and(|message| message.mailboxes.contains(&open));
        messages.iter().any(holds).then_some(open)
    }

    /// What letting go of `messages`, carried out of the `open` scope, on mailbox `to` does at `now`:
    /// moves them there ([`move_to`](Self::move_to)), as far into `conversations`, what their rows show
    /// whole, as that goes ([`reach`](Self::reach)). `None` where they can't be moved together
    /// ([`move_targets`](Self::move_targets)), or nothing would change.
    pub fn file_into(
        &self,
        messages: &[MessageId],
        to: MailboxId,
        open: Scope,
        conversations: &[Vec<MessageId>],
        now: Timestamp,
    ) -> Option<MailIntent> {
        let mailbox = self.mailbox(to)?;
        let carried: Vec<&Message> = messages.iter().filter_map(|id| self.message(*id)).collect();
        if !takes(mailbox, &carried) {
            return None;
        }
        let ids: Vec<MessageId> = carried.iter().map(|message| message.id).collect();
        let MailIntent { action, messages } = self.move_to(&ids, to, open)?;
        let reached = self.reach(&action, &messages, conversations);
        let intent = MailIntent::new(action, reached);
        self.would_change(&intent, now).then_some(intent)
    }

    /// The messages `action` on `messages` goes on, as Gmail's go on a conversation whole, each
    /// once. `conversations` are what the rows of `messages` show, each whole
    /// ([`Gathering::whole_rows`](crate::Gathering::whole_rows)).
    ///
    /// What ends a mark ends it on all of a conversation, which shows it while any message of it does,
    /// listed or not. What starts one starts it as Gmail does: unread, on the newest message of each
    /// that is read, of those that came to the person; flagged, on the newest of each that shows none;
    /// important, on all of it but drafts. A label is one of these: taken off, it comes off all that
    /// wears it; put on, it goes on all but drafts.
    ///
    /// Trash and Junk go on all of it too, so a conversation thrown away leaves no row in Sent, though
    /// Trash leaves a draft of an answer still being written, and Junk whatever the person wrote
    /// ([`apply`](Self::apply)). What takes it out of the Inbox (archive, move, snooze, mute) goes on
    /// `messages` and on whatever of it is in an Inbox or to come back to one, so a conversation chosen
    /// in Sent or under a label leaves the Inbox too, and one the person has dealt with doesn't come
    /// back; and a move, on whatever is in the mailbox it moves out of. What brings it back to the Inbox
    /// goes on all of it that lies in Trash or in Junk, as what deletes it for good does, and, where
    /// mail has labels, on all that is kept too, wherever else it is; out of a folder, on `messages`.
    /// The person's own stays in Sent. What sorts mail into the Inbox's tabs goes on `messages` alone.
    pub fn reach(&self, action: &Action, messages: &[MessageId], conversations: &[Vec<MessageId>]) -> Vec<MessageId> {
        let whole = || conversations.iter().flatten().copied();
        let unread = |id: &MessageId| self.message(*id).is_some_and(|message| !message.is_read());
        let flagged = |id: &MessageId| self.message(*id).is_some_and(Message::is_flagged);
        let held = |ids: &Vec<MessageId>| ids.iter().filter_map(|id| self.message(*id)).collect::<Vec<_>>();
        let written = |message: &Message| !self.lies_in(message, MailboxRole::Drafts);
        let received = |message: &Message| written(message) && !self.is_theirs(message);
        let with: &dyn Fn(&Message) -> bool = match action {
            Action::MarkRead(true) | Action::MarkImportant(false) => return whole().collect(),
            Action::MarkRead(false) => {
                let read = conversations.iter().filter(|conversation| !conversation.iter().any(unread));
                return read.flat_map(|conversation| self.newest_of(conversation, &[&received, &written])).collect();
            }
            Action::Flag(false) => return whole().filter(flagged).collect(),
            Action::Flag(true) => {
                let unflagged = conversations.iter().filter(|conversation| !conversation.iter().any(flagged));
                return unflagged.flat_map(|conversation| self.newest_of(conversation, &[&written])).collect();
            }
            Action::MarkImportant(true) => {
                let marked = conversations.iter().flat_map(|conversation| self.but_drafts(&held(conversation)));
                return marked.map(|message| message.id).collect();
            }
            Action::Trash => &written,
            Action::MarkJunk => &|_| true,
            Action::Archive | Action::Snooze { .. } | Action::Mute(_) => &|message| self.is_for_the_inbox(message),
            Action::Move { from, .. } => {
                &|message| self.is_for_the_inbox(message) || from.is_some_and(|from| message.mailboxes.contains(&from))
            }
            Action::MoveToInbox => &|message| self.is_discarded(message) || self.wears_labels(message),
            Action::DeleteForever => &|message| self.is_discarded(message),
            Action::Labels { add, remove } => {
                let labelled = |conversation: &Vec<MessageId>| {
                    let messages = held(conversation);
                    let put_on = if add.is_empty() { Vec::new() } else { self.but_drafts(&messages) };
                    let wears = |message: &Message| message.mailboxes.iter().any(|label| remove.contains(label));
                    let goes_on = |message: &&Message| put_on.contains(message) || wears(message);
                    messages.into_iter().filter(goes_on).map(|message| message.id).collect::<Vec<_>>()
                };
                return conversations.iter().flat_map(labelled).collect();
            }
            Action::Sort(_) => return messages.to_vec(),
        };
        let with = |id: &MessageId| self.message(*id).is_some_and(with);
        each_once(messages.iter().copied().chain(whole().filter(with))).collect()
    }

    /// What the person has seen of conversation `thread` at `at`.
    pub fn seen_of(&self, thread: ThreadId, at: Timestamp) -> Seen {
        let members = || self.thread_members(thread).iter().filter_map(|id| self.message(*id));
        Seen {
            at,
            newest: members().filter(|message| !self.is_theirs(message)).map(|message| message.received).max(),
            held: members().filter_map(identity).collect(),
        }
    }

    /// Those of `brought`, messages that came of a conversation since, that `action` goes on too,
    /// done to it whole once the person had `seen` that much of it: as far as it would have gone had
    /// they been here ([`reach`](Self::reach)), but only on what they did it to. That is no message
    /// that came after, nor an unread one newer than all they had from anyone else, which was on its
    /// way here and is still news to them; nor one that was here under another name, moved since on
    /// another device to where they want it.
    pub fn reach_brought(&self, action: &Action, brought: &[MessageId], seen: &Seen) -> Vec<MessageId> {
        if !action.needs_every_message() {
            return Vec::new();
        }
        let covered = |message: &Message| {
            let known = message.is_read() || self.is_theirs(message);
            message.received <= seen.at
                && (known || seen.newest.is_some_and(|newest| message.received <= newest))
                && identity(message).is_none_or(|id| !seen.held.contains(&id))
        };
        let there = brought.iter().copied().filter(|id| self.message(*id).is_some_and(covered)).collect();
        self.reach(action, &[], &[there])
    }

    /// Whether the person wrote `message` themself.
    pub(super) fn is_theirs(&self, message: &Message) -> bool {
        self.account(message.account).is_some_and(|account| account.owns(&message.from.email))
    }

    /// Whether `message` is in an Inbox, or snoozed, to come back to one.
    pub(super) fn is_for_the_inbox(&self, message: &Message) -> bool {
        self.lies_in(message, MailboxRole::Inbox) || self.snoozed_until(message.id).is_some()
    }

    /// The newest message of `conversation`, oldest first, by every copy of it, of those that are as
    /// `sought` first asks; where none is, as it asks next, and in the end whatever it is.
    fn newest_of(&self, conversation: &[MessageId], sought: &[&dyn Fn(&Message) -> bool]) -> Vec<MessageId> {
        let messages = self.by_copies(conversation.iter().filter_map(|id| self.message(*id)));
        let that =
            |is: &&dyn Fn(&Message) -> bool| messages.iter().rfind(|copies| copies.all.iter().all(|copy| is(copy)));
        let newest = sought.iter().find_map(that).or(messages.last());
        newest.map(|copies| copies.all.iter().map(|copy| copy.id).collect()).unwrap_or_default()
    }

    /// The messages of `conversation` but its drafts, which take no mark or label put on it; those too
    /// where it holds nothing else.
    pub(super) fn but_drafts<'a>(&self, conversation: &[&'a Message]) -> Vec<&'a Message> {
        let is_draft = |message: &&&Message| self.lies_in(message, MailboxRole::Drafts);
        let rest: Vec<&Message> = conversation.iter().filter(|message| !is_draft(message)).copied().collect();
        if rest.is_empty() { conversation.to_vec() } else { rest }
    }
}

/// The Message-ID `message` is known by wherever it is filed, normalised, when it has one.
fn identity(message: &Message) -> Option<String> {
    message.message_id.as_deref().map(normalize_message_id).filter(|id| !id.is_empty())
}

/// Whether `mailbox` takes `messages` moved together: it is of the account of each, takes moved mail
/// and doesn't hold them all already.
fn takes(mailbox: &Mailbox, messages: &[&Message]) -> bool {
    mailbox.takes_moved_mail()
        && messages.iter().all(|message| message.account == mailbox.account)
        && !messages.iter().all(|message| message.mailboxes.contains(&mailbox.id))
}

#[cfg(test)]
mod tests;
