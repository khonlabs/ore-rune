//! Conversations. A message joins the conversation its provider puts it in (Gmail's `threadId`),
//! or the one its `References` and `In-Reply-To` name under the same subject. Message ids alone
//! are the sender's word, and public (every list post's are), so they never pull a message into a
//! conversation about something else, nor join two the provider keeps apart: a message written here,
//! which the provider has given no id yet, may name mail of both.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use foldhash::HashMap;

use crate::search::is_thai;
use crate::{AccountId, Message, MessageId, NewMessage, ThreadId};

/// Message ids beyond this many in a `References` header are ignored, except the root: a long
/// list conversation names hundreds, and the root and the nearest ancestors decide it.
const MAX_REFERENCES: usize = 20;

/// A `Message-ID` as conversations go by it: the same in any case.
#[derive(Clone, Debug)]
struct Name(Arc<str>);

impl Name {
    /// The name that `raw` is, by the same `Arc` where that is no more than the name; none for a
    /// blank one.
    fn of(raw: &Arc<str>) -> Option<Self> {
        let bare = bare_message_id(raw);
        // Any other letter is lowered here, for the rest to be told apart by the case of ASCII alone.
        let name = if bare.is_ascii() { read_out_of(raw, bare) } else { bare.to_lowercase().into() };
        (!bare.is_empty()).then_some(Self(name))
    }
}

impl PartialEq for Name {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0.eq_ignore_ascii_case(&other.0)
    }
}

impl Eq for Name {}

impl Hash for Name {
    /// The cases of a letter differ in one bit, which is set here in every byte: a hash may take more to
    /// be alike than are.
    fn hash<H: Hasher>(&self, state: &mut H) {
        for bytes in self.0.as_bytes().chunks(8) {
            let mut word = [0; 8];
            word[..bytes.len()].copy_from_slice(bytes);
            state.write_u64(u64::from_ne_bytes(word) | u64::from_ne_bytes([0x20; 8]));
        }
    }
}

#[derive(Clone, Debug)]
struct Thread {
    account: AccountId,
    /// The base subject of the message that started it.
    subject: Box<str>,
    /// The provider's id of it.
    hint: Option<Arc<str>>,
    members: Vec<MessageId>,
    /// The names that lead to it.
    names: Vec<Name>,
    /// Whether two of them may have one `Message-ID`.
    may_hold_copies: bool,
}

/// What a message says of the conversation it belongs to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Named<'a> {
    account: AccountId,
    subject: &'a str,
    /// The provider's conversation id.
    hint: Option<&'a Arc<str>>,
    message_id: Option<&'a Arc<str>>,
    in_reply_to: Option<&'a Arc<str>>,
    references: &'a [Arc<str>],
}

impl<'a> From<&'a Message> for Named<'a> {
    fn from(message: &'a Message) -> Self {
        Self {
            account: message.account,
            subject: &message.subject,
            hint: message.thread_hint.as_ref(),
            message_id: message.message_id.as_ref(),
            in_reply_to: message.in_reply_to.as_ref(),
            references: &message.references,
        }
    }
}

/// Where a new message went: its conversation, and the messages of conversations it joined
/// together, which now belong to it too.
pub(crate) struct Joined {
    pub thread: ThreadId,
    pub moved: Vec<MessageId>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Threads {
    next: u64,
    threads: HashMap<ThreadId, Thread>,
    /// What each account's mail names: conversations never span accounts.
    names: HashMap<AccountId, Names>,
}

/// What an account's mail names, each kept once: the messages that name it share it.
#[derive(Clone, Debug, Default)]
struct Names {
    /// The conversation that each of the provider's ids is of.
    hints: HashMap<Arc<str>, ThreadId>,
    messages: HashMap<Name, Known>,
}

/// What is known of a message by its name.
#[derive(Clone, Debug, Default)]
struct Known {
    /// The conversation the name leads to.
    thread: Option<ThreadId>,
    /// The messages that have it, rather than name it: those whose word on it counts, junk's left out.
    carriers: Vec<MessageId>,
}

impl Names {
    /// Has `change` change what is known of `name`, which goes once it leads nowhere and is no message's.
    fn know(&mut self, name: &Name, change: impl FnOnce(&mut Known)) {
        let Some(known) = self.messages.get_mut(name) else { return };
        change(known);
        if known.thread.is_none() && known.carriers.is_empty() {
            self.messages.remove(name);
        }
    }
}

impl Threads {
    /// Has `message` name each message and conversation as the store does: without angle brackets, and by
    /// the same `Arc`.
    pub fn share_names(&self, message: &mut NewMessage) {
        let names = self.names.get(&message.account);
        let share = |id: &mut Arc<str>| {
            *id = read_out_of(id, bare_message_id(id));
            let known = Name::of(id).and_then(|name| names?.messages.get_key_value(&name));
            if let Some((Name(known), _)) = known.filter(|(known, _)| known.0 == *id) {
                id.clone_from(known);
            }
        };
        message.message_id.iter_mut().chain(&mut message.in_reply_to).for_each(share);
        if let Some(references) = Arc::get_mut(&mut message.references) {
            references.iter_mut().for_each(share);
        }
        if let Some(hint) = &mut message.thread_hint
            && let Some((known, _)) = names.and_then(|names| names.hints.get_key_value(hint))
        {
            hint.clone_from(known);
        }
    }

    /// Puts `id` in a conversation. `trusted` is false for mail filed as junk, whose references
    /// could be forged to slip it into a real conversation: it joins only by the provider's id.
    pub fn join(&mut self, id: MessageId, message: Named<'_>, trusted: bool) -> Joined {
        let hint = message.hint.map(|hint| read_out_of(hint, hint.trim())).filter(|hint| !hint.is_empty());
        // A Message-ID belongs to the conversation of the message that has it, whichever message,
        // about something else, named it before that one came.
        let own = message.message_id.filter(|_| trusted).and_then(Name::of);
        let named = if trusted { message.names() } else { Vec::new() };
        let subject = base_subject(message.subject);
        let names = self.names.entry(message.account).or_default();

        // The provider's id of the conversation the message goes to: its own, or else that of the first
        // one it joins which has one. What it names in others the provider keeps apart stays there.
        let mut belongs = hint.clone();
        let hinted = hint.as_ref().and_then(|hint| names.hints.get(hint));
        let mut candidates: Vec<ThreadId> = hinted.copied().into_iter().collect();
        for id in named.iter().filter_map(|name| names.messages.get(name)?.thread) {
            let Some(thread) = self.threads.get(&id).filter(|_| !candidates.contains(&id)) else { continue };
            let kept_apart = belongs.is_some() && thread.hint.is_some() && belongs != thread.hint;
            if !kept_apart && same_conversation(&thread.subject, &subject) {
                belongs = belongs.or_else(|| thread.hint.clone());
                candidates.push(id);
            }
        }

        let is_carried = |own| names.messages.get(own).is_some_and(|known| !known.carriers.is_empty());
        let comes_first = own.as_ref().is_some_and(|own| !is_carried(own));
        let mut moved = Vec::new();
        let winner = match candidates.split_first() {
            None => self.open(message.account, subject),
            Some((&winner, losers)) => {
                // Two halves of one conversation, bridged by a reply that arrived before its
                // parent. Ids alone never fuse conversations: they share this subject.
                if !subject.is_empty() {
                    for loser in losers {
                        moved.extend(self.merge(*loser, winner));
                    }
                }
                winner
            }
        };
        for name in named {
            let is_own = own.as_ref() == Some(&name);
            let known = self.lead(message.account, name, winner, is_own && comes_first);
            if is_own {
                push_exactly(&mut known.carriers, id);
            }
        }
        if let Some(thread) = self.threads.get_mut(&winner) {
            if let Some(hint) = hint.filter(|_| thread.hint.is_none()) {
                self.names.entry(message.account).or_default().hints.insert(Arc::clone(&hint), winner);
                thread.hint = Some(hint);
            }
            push_exactly(&mut thread.members, id);
            thread.may_hold_copies |= message.message_id.is_some() && !comes_first;
        }
        Joined { thread: winner, moved }
    }

    /// Has `name` lead to `thread`, and to no other: where it leads to one already, only when it is
    /// `taken` from that. Gives what is known of it.
    fn lead(&mut self, account: AccountId, name: Name, thread: ThreadId, taken: bool) -> &mut Known {
        let known = self.names.entry(account).or_default().messages.entry(name.clone()).or_default();
        if known.thread.is_none() || (taken && known.thread != Some(thread)) {
            let was = known.thread.replace(thread);
            if let Some(was) = was.and_then(|was| self.threads.get_mut(&was)) {
                was.names.retain(|known| *known != name);
            }
            if let Some(thread) = self.threads.get_mut(&thread) {
                push_exactly(&mut thread.names, name);
            }
        }
        known
    }

    /// Takes `message` out of its conversation, forgetting that once it is empty.
    pub fn leave(&mut self, message: &Message) {
        let Some(names) = self.names.get_mut(&message.account) else { return };
        if let Some(own) = message.message_id.as_ref().and_then(Name::of) {
            names.know(&own, |known| known.carriers.retain(|id| *id != message.id));
        }
        let Some(thread) = self.threads.get_mut(&message.thread) else { return };
        thread.members.retain(|id| *id != message.id);
        if thread.members.is_empty() {
            thread.names.iter().for_each(|name| names.know(name, |known| known.thread = None));
            thread.hint.iter().for_each(|hint| _ = names.hints.remove(hint));
            self.threads.remove(&message.thread);
        }
    }

    /// Forgets every conversation of `account`: the account is gone.
    pub fn forget(&mut self, account: AccountId) {
        self.threads.retain(|_, thread| thread.account != account);
        self.names.remove(&account);
    }

    pub fn members(&self, thread: ThreadId) -> &[MessageId] {
        self.threads.get(&thread).map_or(&[], |t| t.members.as_slice())
    }

    /// Whether two messages of `thread` may have one `Message-ID`: a conversation where none came under
    /// one that another had holds no copies, and needn't be looked through for them.
    pub fn may_hold_copies(&self, thread: ThreadId) -> bool {
        self.threads.get(&thread).is_some_and(|thread| thread.may_hold_copies)
    }

    /// `account`'s messages whose `Message-ID` is `message_id`, junk's left out.
    pub fn carriers(&self, account: AccountId, message_id: &str) -> &[MessageId] {
        let known = Name::of(&message_id.into()).and_then(|name| self.names.get(&account)?.messages.get(&name));
        known.map_or(&[], |known| &known.carriers)
    }

    fn open(&mut self, account: AccountId, subject: String) -> ThreadId {
        self.next += 1;
        let id = ThreadId(self.next);
        let subject = subject.into_boxed_str();
        let thread =
            Thread { account, subject, hint: None, members: Vec::new(), names: Vec::new(), may_hold_copies: false };
        self.threads.insert(id, thread);
        id
    }

    /// Moves every message and name of `from` into `into`; returns the moved messages.
    fn merge(&mut self, from: ThreadId, into: ThreadId) -> Vec<MessageId> {
        if from == into || !self.threads.contains_key(&into) {
            return Vec::new();
        }
        let Some(loser) = self.threads.remove(&from) else { return Vec::new() };
        let names = self.names.entry(loser.account).or_default();
        loser.names.iter().for_each(|name| names.know(name, |known| known.thread = Some(into)));
        names.hints.extend(loser.hint.iter().map(|hint| (Arc::clone(hint), into)));
        if let Some(winner) = self.threads.get_mut(&into) {
            winner.members.extend(&loser.members);
            winner.may_hold_copies |= loser.may_hold_copies;
            winner.names.extend(loser.names);
            winner.hint = winner.hint.take().or(loser.hint);
        }
        loser.members
    }
}

impl Named<'_> {
    /// The names a message can join a conversation by, those that decide first: its own and its parent's,
    /// then its ancestors' from the nearest up, and the root's.
    fn names(&self) -> Vec<Name> {
        let refs = self.references;
        let (root, nearest) = if refs.len() > MAX_REFERENCES + 1 {
            (&refs[..1], &refs[refs.len() - MAX_REFERENCES..])
        } else {
            (&refs[..0], refs)
        };
        let mut names = Vec::new();
        let named = self.message_id.into_iter().chain(self.in_reply_to).chain(nearest.iter().rev()).chain(root);
        for name in named.filter_map(Name::of) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }
}

/// Pushes `item`, making room for it alone where there is none: most conversations are of one message, and
/// most messages have an id of their own.
fn push_exactly<T>(items: &mut Vec<T>, item: T) {
    if items.is_empty() {
        items.reserve_exact(1);
    }
    items.push(item);
}

/// A `Message-ID` without the angle brackets and space around it, as its message wrote it.
pub(crate) fn bare_message_id(raw: &str) -> &str {
    let is_around = |c: char, bracket: char| c == bracket || c.is_whitespace();
    raw.trim_start_matches(|c| is_around(c, '<')).trim_end_matches(|c| is_around(c, '>'))
}

/// A `Message-ID` as compared: no angle brackets or surrounding space, any case. Only to compare by:
/// what goes out names a message as it was written ([`Message::message_id`]), which is what others
/// compare, case and all.
pub fn normalize_message_id(raw: &str) -> String {
    bare_message_id(raw).to_lowercase()
}

/// `read`, what `raw` says once it is read: the same `Arc` where that is `raw` as it stands.
pub(super) fn read_out_of(raw: &Arc<str>, read: &str) -> Arc<str> {
    if **raw == *read { Arc::clone(raw) } else { read.into() }
}

/// Whether `a` and `b` are one `Message-ID`, however either is written.
pub(crate) fn same_message_id(a: &str, b: &str) -> bool {
    normalize_message_id(a) == normalize_message_id(b)
}

/// A subject reduced to what names the conversation: list tags (`[dev]`) and reply or forward
/// prefixes (`Re:`, `RE[2]:`, `Fwd:`, `AW:`…) dropped, whitespace runs made one space, any case.
pub fn base_subject(subject: &str) -> String {
    const PREFIXES: &[&str] = &["re", "fw", "fwd", "aw", "wg", "sv", "vs", "antw", "tr", "rif", "res"];
    /// A prefix ends before this many characters, whatever number it carries.
    const LONGEST: usize = 12;
    let mut rest = subject;
    loop {
        rest = rest.trim_start();
        if rest.starts_with('[')
            && let Some(close) = rest.find(']')
        {
            rest = &rest[close + 1..];
            continue;
        }
        let Some((word, after)) = rest.split_once(':').filter(|(word, _)| word.chars().count() < LONGEST) else {
            break;
        };
        let (stem, counter) = word.split_at(word.find(|c: char| !c.is_alphabetic()).unwrap_or(word.len()));
        let is_counter = counter.is_empty() || counter.starts_with(['[', '(']);
        if !is_counter || !PREFIXES.iter().any(|prefix| stem.eq_ignore_ascii_case(prefix)) {
            break;
        }
        rest = after;
    }
    let mut base = String::with_capacity(rest.len());
    for word in rest.split_whitespace() {
        if !base.is_empty() {
            base.push(' ');
        }
        base.push_str(word);
    }
    // Thai has no case, and most mail has no letters but it and ASCII's.
    if base.chars().all(|c| c.is_ascii() || is_thai(c)) {
        base.make_ascii_lowercase();
        return base;
    }
    base.to_lowercase()
}

/// Whether two base subjects name one conversation: the same, or one extends the other with words
/// after a break ("budget" → "budget - revised"), as a reply with an edited subject does.
fn same_conversation(a: &str, b: &str) -> bool {
    a == b || extends(a, b) || extends(b, a)
}

fn extends(subject: &str, edited: &str) -> bool {
    !subject.is_empty()
        && edited.len() > subject.len()
        && edited.starts_with(subject)
        && edited[subject.len()..].chars().next().is_some_and(|c| !c.is_alphanumeric())
}
