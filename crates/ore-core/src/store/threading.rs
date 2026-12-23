//! Conversations. A message joins the conversation its provider puts it in (Gmail's `threadId`),
//! or the one its `References` and `In-Reply-To` name under the same subject. Message ids alone
//! are the sender's word, and public (every list post's are), so they never pull a message into a
//! conversation about something else, nor join two the provider keeps apart: a message written here,
//! which the provider has given no id yet, may name mail of both.

use std::collections::HashMap;

use crate::{AccountId, Message, MessageId, NewMessage, ThreadId};

/// Message ids beyond this many in a `References` header are ignored, except the root: a long
/// list conversation names hundreds, and the root and the nearest ancestors decide it.
const MAX_REFERENCES: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Token {
    /// The provider's conversation id.
    Native(String),
    /// A normalised `Message-ID`.
    MessageId(String),
}

#[derive(Clone, Debug)]
struct Thread {
    account: AccountId,
    /// The base subject of the message that started it.
    subject: String,
    hint: Option<String>,
    members: Vec<MessageId>,
    tokens: Vec<Token>,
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
    by_token: HashMap<(AccountId, Token), ThreadId>,
    /// The messages that have each `Message-ID`, normalised, rather than name it: those whose word
    /// on it counts, junk's left out.
    carriers: HashMap<(AccountId, String), Vec<MessageId>>,
    threads: HashMap<ThreadId, Thread>,
}

impl Threads {
    /// Puts `id` in a conversation. `trusted` is false for mail filed as junk, whose references
    /// could be forged to slip it into a real conversation: it joins only by the provider's id.
    pub fn join(&mut self, id: MessageId, message: Named<'_>, trusted: bool) -> Joined {
        let account = message.account;
        let hint = message.hint.map(str::trim).filter(|h| !h.is_empty()).map(str::to_owned);
        let tokens = tokens(message, hint.as_deref(), trusted);
        let subject = base_subject(message.subject);

        // The provider's id of the conversation the message goes to: its own, or else that of the first
        // one it joins which has one. What it names in others the provider keeps apart stays there.
        let mut belongs = hint.clone();
        let mut candidates: Vec<ThreadId> = Vec::new();
        for token in &tokens {
            let Some(&id) = self.by_token.get(&(account, token.clone())) else { continue };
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

        let mut moved = Vec::new();
        let winner = match candidates.split_first() {
            None => self.open(account, subject.clone(), hint.clone()),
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
        }
        // A Message-ID belongs to the conversation of the message that has it, whichever message,
        // about something else, named it before that one came.
        let own = message.message_id.filter(|_| trusted).map(normalize_message_id).filter(|own| !own.is_empty());
        let comes_first = own.as_ref().is_some_and(|own| self.carriers(account, own).is_empty());
        for token in tokens {
            let is_own = matches!((&token, &own), (Token::MessageId(id), Some(own)) if id == own);
            if (is_own && comes_first) || !self.by_token.contains_key(&(account, token.clone())) {
                self.claim(account, token, winner);
            }
        }
        if let Some(own) = own {
            self.carriers.entry((account, own)).or_default().push(id);
        }
        Joined { thread: winner, moved }
    }

    /// Has `token` lead to `thread`, and to no other.
    fn claim(&mut self, account: AccountId, token: Token, thread: ThreadId) {
        let was = self.by_token.insert((account, token.clone()), thread);
        if was == Some(thread) {
            return;
        }
        if let Some(was) = was.and_then(|was| self.threads.get_mut(&was)) {
            was.tokens.retain(|t| *t != token);
        }
        if let Some(thread) = self.threads.get_mut(&thread) {
            thread.tokens.push(token);
        }
    }

    /// Takes `message` out of its conversation, forgetting that once it is empty.
    pub fn leave(&mut self, message: &Message) {
        if let Some(own) = message.message_id.as_deref().map(normalize_message_id) {
            let key = (message.account, own);
            if let Some(carriers) = self.carriers.get_mut(&key) {
                carriers.retain(|id| *id != message.id);
                if carriers.is_empty() {
                    self.carriers.remove(&key);
                }
            }
        }
        let thread = message.thread;
        let Some(t) = self.threads.get_mut(&thread) else { return };
        t.members.retain(|id| *id != message.id);
        if t.members.is_empty()
            && let Some(t) = self.threads.remove(&thread)
        {
            for token in t.tokens {
                self.by_token.remove(&(t.account, token));
            }
        }
    }

    /// Forgets every conversation of `account`: the account is gone. Conversations never span
    /// accounts, so no other's changes.
    pub fn forget(&mut self, account: AccountId) {
        self.threads.retain(|_, thread| thread.account != account);
        self.by_token.retain(|(of, _), _| *of != account);
        self.carriers.retain(|(of, _), _| *of != account);
    }

    pub fn members(&self, thread: ThreadId) -> &[MessageId] {
        self.threads.get(&thread).map_or(&[], |t| t.members.as_slice())
    }

    /// `account`'s messages whose `Message-ID` is `message_id`, junk's left out.
    pub fn carriers(&self, account: AccountId, message_id: &str) -> &[MessageId] {
        self.carriers.get(&(account, normalize_message_id(message_id))).map_or(&[], Vec::as_slice)
    }

    fn open(&mut self, account: AccountId, subject: String, hint: Option<String>) -> ThreadId {
        self.next += 1;
        let id = ThreadId(self.next);
        self.threads.insert(id, Thread { account, subject, hint, members: Vec::new(), tokens: Vec::new() });
        id
    }

    /// Moves every message and token of `from` into `into`; returns the moved messages.
    fn merge(&mut self, from: ThreadId, into: ThreadId) -> Vec<MessageId> {
        if from == into || !self.threads.contains_key(&into) {
            return Vec::new();
        }
        let Some(loser) = self.threads.remove(&from) else { return Vec::new() };
        for token in &loser.tokens {
            self.by_token.insert((loser.account, token.clone()), into);
        }
        if let Some(winner) = self.threads.get_mut(&into) {
            winner.members.extend(&loser.members);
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
fn tokens(message: Named<'_>, hint: Option<&str>, trusted: bool) -> Vec<Token> {
    let mut tokens = Vec::new();
    if let Some(hint) = hint {
        tokens.push(Token::Native(hint.to_owned()));
    }
    if !trusted {
        return tokens;
    }
    let refs = message.references;
    let (root, nearest) = if refs.len() > MAX_REFERENCES + 1 {
        (&refs[..1], &refs[refs.len() - MAX_REFERENCES..])
    } else {
        (&refs[..0], refs)
    };
    let references = nearest.iter().rev().chain(root).map(String::as_str);
    let ids = message.message_id.into_iter().chain(message.in_reply_to).chain(references);
    for raw in ids {
        let id = normalize_message_id(raw);
        if id.is_empty() {
            continue;
        }
        let token = Token::MessageId(id);
        if !tokens.contains(&token) {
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
    let mut rest = subject;
    loop {
        rest = rest.trim_start();
        if rest.starts_with('[')
            && let Some(close) = rest.find(']')
        {
            rest = &rest[close + 1..];
            continue;
        }
        let head: String = rest.chars().take(12).collect();
        let Some(colon) = head.find(':') else { break };
        let word = head[..colon].to_lowercase();
        let stem_len = word.find(|c: char| !c.is_alphabetic()).unwrap_or(word.len());
        let (stem, counter) = word.split_at(stem_len);
        let is_counter = counter.is_empty() || counter.starts_with('[') || counter.starts_with('(');
        if !PREFIXES.contains(&stem) || !is_counter {
            break;
        }
        rest = &rest[colon + 1..];
    }
    rest.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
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
