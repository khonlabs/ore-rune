//! The message list by conversation, as Gmail lists mail: one row a conversation, by its newest
//! message the list shows. What is done to the row is done to every message of its conversation
//! the list shows ([`Gathering`]), so archiving a conversation in the Inbox takes what is in the
//! Inbox out of it and leaves the person's own replies in Sent where they are; a mark, throwing it
//! away and leaving the Inbox go on the rest of the conversation too ([`Gathering::reach`]). What
//! the row says of it, and what opening it reads, is the whole conversation where it lies
//! ([`MailStore::conversation_at`]).
//!
//! A message held more than once ([`copies`](super::copies)) is one message to all of it: one row
//! by message, counted once in its conversation and read once in it, by the copy that shows it,
//! while what is done to it reaches every copy.

use std::ops::Deref;

use foldhash::{HashMap, HashSet};
use jiff::Timestamp;

use super::copies::Copies;
use super::index::order_key;
use crate::ids::each_once;
use crate::{Account, Action, MailStore, MailboxId, Message, MessageId, ThreadId};

/// What a list shows, as rows: one a message, or one a conversation, each row standing for the
/// messages the list shows of it: the copies of its message, or its conversation's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gathering {
    /// The rows, in the list's order.
    rows: Vec<MessageId>,
    /// The messages the rows stand for, one row's after another's, each row's oldest first.
    members: Vec<MessageId>,
    /// Where each row's end among them.
    ends: Vec<usize>,
    /// What each row is.
    each: Row,
}

/// What a row of a list is, and where each lies, by its place among the rows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    /// A message, with every copy of it the list shows: the row each of them lies under.
    Message(HashMap<MessageId, usize>),
    /// A conversation, with every message of it the list shows.
    Conversation(HashMap<ThreadId, usize>),
}

impl Default for Row {
    fn default() -> Self {
        Self::Message(HashMap::default())
    }
}

impl Gathering {
    /// The rows, in the list's order.
    pub fn rows(&self) -> &[MessageId] {
        &self.rows
    }

    /// What the rows of `chosen` show, each whole and oldest first, each message once: while the
    /// list is by conversation, the conversation each lies in where its row does
    /// ([`MailStore::conversation_at`]), as its row reads unread, flagged or important while any of
    /// that is; else each message with the copies of it the list shows. A message the list doesn't
    /// show, as a notification names one, goes by where it lies itself.
    pub fn whole_rows(&self, store: &MailStore, chosen: impl IntoIterator<Item = MessageId>) -> Vec<Vec<MessageId>> {
        let mut seen = HashSet::default();
        let mut whole = Vec::new();
        for id in chosen {
            // One of a row already gathered goes by that row.
            if seen.contains(&id) {
                continue;
            }
            let mut shown = match self.each {
                Row::Message(_) => self.stood_for(store, [id]),
                Row::Conversation(_) => store.conversation_at(self.lying_with(store, id)),
            };
            shown.retain(|id| seen.insert(*id));
            if !shown.is_empty() {
                whole.push(shown);
            }
        }
        whole
    }

    /// The messages a mark on `chosen` (read or unread, important or not) goes on, each once: what
    /// their rows show whole ([`whole_rows`](Self::whole_rows)).
    pub fn marked_together(&self, store: &MailStore, chosen: impl IntoIterator<Item = MessageId>) -> Vec<MessageId> {
        self.whole_rows(store, chosen).concat()
    }

    /// The messages `action` on `chosen` goes on: as far into what their rows show as it goes
    /// ([`MailStore::reach`]).
    pub fn reach(&self, store: &MailStore, action: &Action, chosen: &[MessageId]) -> Vec<MessageId> {
        store.reach(action, chosen, &self.whole_rows(store, chosen.iter().copied()))
    }

    /// The row that shows `message` of `store`, or the rest of its conversation where the list is by
    /// conversation and doesn't show that one. None where it shows neither.
    pub fn row_of(&self, store: &MailStore, message: MessageId) -> Option<MessageId> {
        self.place_of(store, message).map(|row| self.rows[row])
    }

    /// Where the row of `message`, one of `store` the list doesn't show, would lie: how many rows lie
    /// above it, newest first as they are. None once it is gone.
    pub fn gap_for(&self, store: &MailStore, message: MessageId) -> Option<usize> {
        let place = |id: MessageId| store.message(id).map(order_key);
        let key = place(message)?;
        Some(self.rows.partition_point(|&row| place(row).is_some_and(|row| row < key)))
    }

    /// The messages `chosen`, of `store`, stand for, each once, in turn: a message listed stands
    /// for every copy of it the list shows, and a message of a conversation listed (one of its
    /// rows, or one opened from it, as one cited) for every message the list shows of it, oldest
    /// first; any other, for itself.
    pub fn stood_for(&self, store: &MailStore, chosen: impl IntoIterator<Item = MessageId>) -> Vec<MessageId> {
        each_once(chosen.into_iter().flat_map(|id| match self.place_of(store, id) {
            Some(row) => self.members_of(row).to_vec(),
            None => vec![id],
        }))
        .collect()
    }

    /// The message that says which of its conversation `id` goes with ([`MailStore::conversation_at`]):
    /// its row; itself where that is what was thrown away of the conversation, and it wasn't.
    fn lying_with(&self, store: &MailStore, id: MessageId) -> MessageId {
        let thrown = |id: MessageId| store.message(id).is_some_and(|message| store.is_discarded(message));
        self.row_of(store, id).filter(|&row| thrown(id) || !thrown(row)).unwrap_or(id)
    }

    /// The row message `id` of `store` lies under, or its conversation does, by its place in
    /// [`rows`](Self::rows).
    pub fn place_of(&self, store: &MailStore, id: MessageId) -> Option<usize> {
        match &self.each {
            Row::Message(under) => under.get(&id).copied(),
            Row::Conversation(under) => under.get(&store.message(id)?.thread).copied(),
        }
    }

    /// The messages each row stands for, oldest first, in the rows' order. A row lies in the list by the
    /// last of them, which came later than the copy that shows it, it may be.
    pub fn members(&self) -> impl Iterator<Item = &[MessageId]> {
        (0..self.rows.len()).map(|row| self.members_of(row))
    }

    /// The messages row `row` stands for, oldest first.
    fn members_of(&self, row: usize) -> &[MessageId] {
        let start = row.checked_sub(1).map_or(0, |above| self.ends[above]);
        &self.members[start..self.ends[row]]
    }
}

impl Deref for Gathering {
    type Target = [MessageId];

    fn deref(&self) -> &[MessageId] {
        &self.rows
    }
}

/// What a conversation's row shows of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gathered {
    /// Whose messages it holds, by the name a list goes by, each once, the first to write first:
    /// "me" for the person, at any address they send from.
    pub senders: Vec<String>,
    /// How many messages it holds, each once however many copies of it are here.
    pub count: usize,
    /// Whether any of them is unread.
    pub unread: bool,
    /// Whether any of them is flagged.
    pub flagged: bool,
    /// Whether any of them is marked important; `None` where its account marks no importance.
    pub important: Option<bool>,
    /// Whether any of them carries files.
    pub files: bool,
    /// The labels the person made that any of them wears, in sidebar order
    /// ([`MailStore::labels_of`]).
    pub labels: Vec<MailboxId>,
    /// When the first of those its server keeps to send later goes
    /// ([`MailStore::scheduled_for`]); `None` where none waits.
    pub scheduled: Option<Timestamp>,
}

/// What a list calls the person among those who wrote.
pub(crate) const ME: &str = "me";

impl MailStore {
    /// `listed`, newest first, as one row a message: each message in place of its newest copy,
    /// by the copy that shows it, standing for every copy of it `listed` holds.
    pub fn gather_by_message(&self, listed: &[MessageId]) -> Gathering {
        let mut under = HashMap::with_capacity_and_hasher(listed.len(), Default::default());
        let (mut rows, mut members) = (Vec::with_capacity(listed.len()), Vec::with_capacity(listed.len()));
        let mut ends = Vec::with_capacity(listed.len());
        for Copies { shown, all } in self.by_copies(listed.iter().filter_map(|id| self.message(*id))) {
            under.extend(all.iter().map(|copy| (copy.id, rows.len())));
            rows.push(shown.id);
            members.extend(all.iter().rev().map(|copy| copy.id));
            ends.push(members.len());
        }
        Gathering { rows, members, ends, each: Row::Message(under) }
    }

    /// `listed`, newest first, as one row a conversation: its newest message, in place, by the copy
    /// of it that shows it, standing for every message of it `listed` holds.
    pub fn gather(&self, listed: &[MessageId]) -> Gathering {
        let listed: Vec<&Message> = listed.iter().filter_map(|id| self.message(*id)).collect();
        let mut under = HashMap::with_capacity_and_hasher(listed.len(), Default::default());
        let mut rows = Vec::new();
        // How many each row stands for, at first.
        let mut ends: Vec<usize> = Vec::new();
        let places: Vec<usize> = listed
            .iter()
            .map(|message| {
                let row = *under.entry(message.thread).or_insert(rows.len());
                if row == rows.len() {
                    rows.push(message.id);
                    ends.push(0);
                }
                ends[row] += 1;
                row
            })
            .collect();
        let mut end = 0;
        for count in &mut ends {
            end += *count;
            *count = end;
        }
        // Listed newest first, a row's messages go in from its end back.
        let mut starts = ends.clone();
        let mut members = vec![MessageId(0); listed.len()];
        for (message, row) in listed.iter().zip(places) {
            starts[row] -= 1;
            members[starts[row]] = message.id;
        }
        for (row, (start, end)) in rows.iter_mut().zip(starts.into_iter().zip(&ends)) {
            *row = self.shown_among(*row, &members[start..*end]);
        }
        Gathering { rows, members, ends, each: Row::Conversation(under) }
    }

    /// The conversation `message` belongs to, oldest first, as reading it shows it: each message
    /// once, by the copy that shows it, or by `message` itself where it is a copy. What was thrown
    /// away of it stays out, unless `message` was too: then what lies in Trash or Junk with it shows,
    /// as its row there does ([`conversation_at`](Self::conversation_at)), among the rest.
    pub fn conversation(&self, message: MessageId) -> Vec<MessageId> {
        let itself = |copy: &&Message| copy.id == message;
        let copies = self.by_copies(self.held_with(message));
        let mut shown: Vec<&Message> =
            copies.iter().map(|copies| copies.all.iter().copied().find(itself).unwrap_or(copies.shown)).collect();
        shown.sort_unstable_by_key(|message| (message.received, message.id));
        shown.into_iter().map(|message| message.id).collect()
    }

    /// Whether `message` is of the conversation `open` belongs to ([`conversation`]), as a message
    /// it shows or as another copy of one.
    ///
    /// [`conversation`]: Self::conversation
    pub fn is_in_conversation(&self, message: MessageId, open: MessageId) -> bool {
        self.held_with(open).any(|held| held.id == message)
    }

    /// Every message of the conversation `message` belongs to, each copy, in no order: what is kept
    /// of it, and what lies in Trash or Junk with `message`.
    pub fn held_in_conversation(&self, message: MessageId) -> Vec<MessageId> {
        self.held_with(message).map(|held| held.id).collect()
    }

    /// The messages of [`held_in_conversation`](Self::held_in_conversation).
    fn held_with(&self, message: MessageId) -> impl Iterator<Item = &Message> {
        let opened = self.message(message);
        let lies = opened.and_then(|opened| self.discarded(opened));
        let members = opened.map_or(&[][..], |opened| self.thread_members(opened.thread));
        members.iter().filter_map(|id| self.message(*id)).filter(move |held| {
            let lying = self.discarded(held);
            lying.is_none() || lying == lies
        })
    }

    /// The conversation row `row` shows, oldest first, every copy of each of its messages: the
    /// messages of it that lie as it does, kept, or thrown away to the same place. Kept mail's row
    /// never reaches what lies in Trash, and Trash's row never what is kept.
    pub fn conversation_at(&self, row: MessageId) -> Vec<MessageId> {
        self.lying_as(row).into_iter().map(|message| message.id).collect()
    }

    /// The messages of [`conversation_at`](Self::conversation_at).
    fn lying_as(&self, row: MessageId) -> Vec<&Message> {
        let Some(row) = self.message(row) else { return Vec::new() };
        let lies = self.discarded(row);
        let members = self.thread_members(row.thread).iter().filter_map(|id| self.message(*id));
        let mut lying: Vec<&Message> = members.filter(|message| self.discarded(message) == lies).collect();
        lying.sort_unstable_by_key(|message| (message.received, message.id));
        lying
    }

    /// The copy that shows `message`, of those among `conversation`, which holds it.
    fn shown_among(&self, message: MessageId, conversation: &[MessageId]) -> MessageId {
        let thread = |id| self.message(id).map(|message| message.thread);
        if conversation.len() == 1 || !thread(message).is_some_and(|thread| self.threads.may_hold_copies(thread)) {
            return message;
        }
        let copies = self.by_copies(conversation.iter().filter_map(|id| self.message(*id)));
        copies.iter().find(|copies| copies.holds(message)).map_or(message, |copies| copies.shown.id)
    }

    /// What row `row` shows of the conversation it stands for, seen from `now`. `None` once it is
    /// gone.
    pub fn gathered(&self, row: MessageId, now: Timestamp) -> Option<Gathered> {
        let messages = self.lying_as(row);
        let first = messages.first()?;
        let mine = |email: &str| self.accounts().iter().any(|account: &Account| account.can_send_from(email));
        let mut senders: Vec<String> = Vec::new();
        let mut emails: HashSet<String> = HashSet::default();
        for message in &messages {
            let from = &message.from;
            if !emails.insert(from.email.to_lowercase()) {
                continue;
            }
            let name = if mine(&from.email) { ME.to_owned() } else { from.display_name().to_owned() };
            if !senders.contains(&name) {
                senders.push(name);
            }
        }
        Some(Gathered {
            senders,
            count: self.by_copies(messages.iter().copied()).len(),
            unread: messages.iter().any(|m| !m.is_read()),
            flagged: messages.iter().any(|m| m.is_flagged()),
            important: self.importance(first).map(|_| messages.iter().any(|m| self.importance(m) == Some(true))),
            files: messages.iter().any(|m| m.has_files()),
            labels: self.labels_of(&messages).iter().map(|label| label.id).collect(),
            scheduled: messages.iter().filter_map(|m| self.scheduled_for(m, now)).min(),
        })
    }
}

#[cfg(test)]
mod tests;
