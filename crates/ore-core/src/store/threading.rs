//! Conversations. A message joins the conversation its provider puts it in (Gmail's `threadId`),
//! or the one its `References` and `In-Reply-To` name under the same subject. Message ids alone
//! are the sender's word, and public (every list post's are), so they never pull a message into a
//! conversation about something else, nor join two the provider keeps apart: a message written here,
//! which the provider has given no id yet, may name mail of both.

use std::sync::Arc;

use foldhash::HashMap;

use crate::{AccountId, Message, MessageId, NewMessage, ThreadId};

/// Message ids beyond this many in a `References` header are ignored, except the root: a long
/// list conversation names hundreds, and the root and the nearest ancestors decide it.
const MAX_REFERENCES: usize = 20;

/// A name that leads to a conversation. Kept once, however many places know a conversation by it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Token {
    /// The provider's conversation id.
    Native(Arc<str>),
    /// A normalised `Message-ID`.
    MessageId(Arc<str>),
}

#[derive(Clone, Debug)]
struct Thread {
    account: AccountId,
    /// The base subject of the message that started it.
    subject: String,
    hint: Option<Arc<str>>,
    members: Vec<MessageId>,
    tokens: Vec<Token>,
    /// Whether two of them may have one `Message-ID`.
    may_hold_copies: bool,
}

/// What a message says of the conversation it belongs to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Named<'a> {
    account: AccountId,
    subject: &'a str,
    /// The provider's conversation id.
    hint: Option<&'a str>,
    message_id: Option<&'a str>,
    in_reply_to: Option<&'a str>,
    references: &'a [String],
}

impl<'a> From<&'a NewMessage> for Named<'a> {
    fn from(message: &'a NewMessage) -> Self {
        Self {
            account: message.account,
            subject: &message.subject,
            hint: message.thread_hint.as_deref(),
            message_id: message.message_id.as_deref(),
            in_reply_to: message.in_reply_to.as_deref(),
            references: &message.references,
        }
    }
}

impl<'a> From<&'a Message> for Named<'a> {
    fn from(message: &'a Message) -> Self {
        Self {
            account: message.account,
            subject: &message.subject,
            hint: message.thread_hint.as_deref(),
            message_id: message.message_id.as_deref(),
            in_reply_to: message.in_reply_to.as_deref(),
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

/// What an account's mail names.
#[derive(Clone, Debug, Default)]
struct Names {
    /// The conversation each token leads to.
    threads: HashMap<Token, ThreadId>,
    /// The messages that have each `Message-ID`, normalised, rather than name it: those whose word
    /// on it counts, junk's left out.
    carriers: HashMap<Arc<str>, Vec<MessageId>>,
}

impl Threads {
    /// Puts `id` in a conversation. `trusted` is false for mail filed as junk, whose references
    /// could be forged to slip it into a real conversation: it joins only by the provider's id.
    pub fn join(&mut self, id: MessageId, message: Named<'_>, trusted: bool) -> Joined {
        let account = message.account;
        let hint: Option<Arc<str>> = message.hint.map(str::trim).filter(|h| !h.is_empty()).map(Arc::from);
        // A Message-ID belongs to the conversation of the message that has it, whichever message,
        // about something else, named it before that one came.
        let own = message.message_id.filter(|_| trusted).map(normalize_message_id).filter(|own| !own.is_empty());
        let own: Option<Arc<str>> = own.map(Arc::from);
        let tokens = tokens(message, hint.clone(), own.clone(), trusted);
        let subject = base_subject(message.subject);
        let names = self.names.entry(account).or_default();

        // The provider's id of the conversation the message goes to: its own, or else that of the first
        // one it joins which has one. What it names in others the provider keeps apart stays there.
        let mut belongs = hint.clone();
        let mut candidates: Vec<ThreadId> = Vec::new();
        for token in &tokens {
            let Some(&id) = names.threads.get(token) else { continue };
            let Some(thread) = self.threads.get(&id).filter(|_| !candidates.contains(&id)) else { continue };
            let accepted = match token {
                Token::Native(_) => true,
                Token::MessageId(_) => {
                    let kept_apart = belongs.is_some() && thread.hint.is_some() && belongs != thread.hint;
                    !kept_apart && same_conversation(&thread.subject, &subject)
                }
            };
            if accepted {
                belongs = belongs.or_else(|| thread.hint.clone());
                candidates.push(id);
            }
        }

        let comes_first = own.as_ref().is_some_and(|own| !names.carriers.contains_key(own));
        let may_be_a_copy = message.message_id.is_some() && !comes_first;
        if let Some(own) = &own {
            names.carriers.entry(Arc::clone(own)).or_default().push(id);
        }
        let mut moved = Vec::new();
        let winner = match candidates.split_first() {
            None => self.open(account, subject, hint.clone()),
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
        if let Some(thread) = self.threads.get_mut(&winner) {
            if thread.hint.is_none() {
                thread.hint = hint;
            }
            thread.members.push(id);
            thread.may_hold_copies |= may_be_a_copy;
        }
        for token in tokens {
            let is_own = matches!((&token, &own), (Token::MessageId(id), Some(own)) if id == own);
            self.claim(account, token, winner, is_own && comes_first);
        }
        Joined { thread: winner, moved }
    }

    /// Has `token` lead to `thread`, and to no other: where it leads to one already, only when it is
    /// `taken` from that.
    fn claim(&mut self, account: AccountId, token: Token, thread: ThreadId, taken: bool) {
        let threads = &mut self.names.entry(account).or_default().threads;
        let was = threads.get(&token).copied();
        if was == Some(thread) || (was.is_some() && !taken) {
            return;
        }
        threads.insert(token.clone(), thread);
        if let Some(was) = was.and_then(|was| self.threads.get_mut(&was)) {
            was.tokens.retain(|t| *t != token);
        }
        if let Some(thread) = self.threads.get_mut(&thread) {
            thread.tokens.push(token);
        }
    }

    /// Takes `message` out of its conversation, forgetting that once it is empty.
    pub fn leave(&mut self, message: &Message) {
        let Some(names) = self.names.get_mut(&message.account) else { return };
        if let Some(own) = message.message_id.as_deref().map(normalize_message_id)
            && let Some(carriers) = names.carriers.get_mut(own.as_str())
        {
            carriers.retain(|id| *id != message.id);
            if carriers.is_empty() {
                names.carriers.remove(own.as_str());
            }
        }
        let Some(thread) = self.threads.get_mut(&message.thread) else { return };
        thread.members.retain(|id| *id != message.id);
        if thread.members.is_empty() {
            for token in &thread.tokens {
                names.threads.remove(token);
            }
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
        let carriers = self.names.get(&account).map(|names| &names.carriers);
        carriers.and_then(|c| c.get(normalize_message_id(message_id).as_str())).map_or(&[], Vec::as_slice)
    }

    fn open(&mut self, account: AccountId, subject: String, hint: Option<Arc<str>>) -> ThreadId {
        self.next += 1;
        let id = ThreadId(self.next);
        let thread = Thread { account, subject, hint, members: Vec::new(), tokens: Vec::new(), may_hold_copies: false };
        self.threads.insert(id, thread);
        id
    }

    /// Moves every message and token of `from` into `into`; returns the moved messages.
    fn merge(&mut self, from: ThreadId, into: ThreadId) -> Vec<MessageId> {
        if from == into || !self.threads.contains_key(&into) {
            return Vec::new();
        }
        let Some(loser) = self.threads.remove(&from) else { return Vec::new() };
        let names = self.names.entry(loser.account).or_default();
        names.threads.extend(loser.tokens.iter().map(|token| (token.clone(), into)));
        if let Some(winner) = self.threads.get_mut(&into) {
            winner.members.extend(&loser.members);
            winner.may_hold_copies |= loser.may_hold_copies;
            winner.tokens.extend(loser.tokens);
            if winner.hint.is_none() {
                winner.hint = loser.hint;
            }
        }
        loser.members
    }
}

/// The tokens a message can join a conversation by, those that decide first: the provider's id, then
/// its own id and its parent, then its ancestors from the nearest up, and the root. Untrusted mail
/// offers only the provider's id.
fn tokens(message: Named<'_>, hint: Option<Arc<str>>, own: Option<Arc<str>>, trusted: bool) -> Vec<Token> {
    let mut tokens: Vec<Token> = hint.map(Token::Native).into_iter().collect();
    if !trusted {
        return tokens;
    }
    tokens.extend(own.map(Token::MessageId));
    let refs = message.references;
    let (root, nearest) = if refs.len() > MAX_REFERENCES + 1 {
        (&refs[..1], &refs[refs.len() - MAX_REFERENCES..])
    } else {
        (&refs[..0], refs)
    };
    let references = nearest.iter().rev().chain(root).map(String::as_str);
    for named in message.in_reply_to.into_iter().chain(references) {
        let id = normalize_message_id(named);
        let token = Token::MessageId(id.as_str().into());
        if !id.is_empty() && !tokens.contains(&token) {
            tokens.push(token);
        }
    }
    tokens
}

/// A `Message-ID` without the angle brackets and space around it, as its message wrote it.
pub(crate) fn bare_message_id(raw: &str) -> &str {
    raw.trim().trim_start_matches('<').trim_end_matches('>').trim()
}

/// A `Message-ID` as compared: no angle brackets or surrounding space, any case. Only to compare by:
/// what goes out names a message as it was written ([`Message::message_id`]), which is what others
/// compare, case and all.
pub fn normalize_message_id(raw: &str) -> String {
    bare_message_id(raw).to_lowercase()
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
