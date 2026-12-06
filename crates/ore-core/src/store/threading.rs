//! Conversations. A message joins the conversation its provider puts it in (Gmail's `threadId`),
//! or the one its `References` and `In-Reply-To` name under the same subject. Message ids alone
//! are the sender's word, and public (every list post's are), so they never pull a message into a
//! conversation about something else.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use crate::{AccountId, MessageId, NewMessage, ThreadId};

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
    threads: HashMap<ThreadId, Thread>,
}

impl Threads {
    /// Puts `id` in a conversation. `trusted` is false for mail filed as junk, whose references
    /// could be forged to slip it into a real conversation: it joins only by the provider's id.
    pub fn join(&mut self, id: MessageId, message: &NewMessage, trusted: bool) -> Joined {
        let account = message.account;
        let hint = message.thread_hint.as_deref().map(str::trim).filter(|h| !h.is_empty()).map(str::to_owned);
        let tokens = tokens(message, hint.as_deref(), trusted);
        let subject = base_subject(&message.subject);

        let mut candidates: Vec<ThreadId> = Vec::new();
        for token in &tokens {
            let Some(&thread) = self.by_token.get(&(account, token.clone())) else { continue };
            if candidates.contains(&thread) {
                continue;
            }
            let accepted = match token {
                Token::Native(_) => true,
                Token::MessageId(_) => self.threads.get(&thread).is_some_and(|t| {
                    let hints_agree = match (&t.hint, &hint) {
                        (Some(a), Some(b)) => a == b,
                        _ => true,
                    };
                    hints_agree && same_conversation(&t.subject, &subject)
                }),
            };
            if accepted {
                candidates.push(thread);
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
            for token in tokens {
                if let Entry::Vacant(slot) = self.by_token.entry((account, token.clone())) {
                    slot.insert(winner);
                    thread.tokens.push(token);
                }
            }
        }
        Joined { thread: winner, moved }
    }

    /// Takes `id` out of `thread`, forgetting the conversation once it is empty.
    pub fn leave(&mut self, id: MessageId, thread: ThreadId) {
        let Some(t) = self.threads.get_mut(&thread) else { return };
        t.members.retain(|m| *m != id);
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
    }

    pub fn members(&self, thread: ThreadId) -> &[MessageId] {
        self.threads.get(&thread).map_or(&[], |t| t.members.as_slice())
    }

    /// The members of `account`'s conversation that `message_id`, normalised, belongs to or is
    /// named by: where a message of that id is, when one is.
    pub fn conversation_naming(&self, account: AccountId, message_id: &str) -> &[MessageId] {
        let token = (account, Token::MessageId(message_id.to_owned()));
        self.by_token.get(&token).map_or(&[], |&thread| self.members(thread))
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

/// The tokens a message can join a conversation by: the provider's id first, then its own id and
/// its parent, then the root and nearest ancestors. Untrusted mail offers only the provider's id.
fn tokens(message: &NewMessage, hint: Option<&str>, trusted: bool) -> Vec<Token> {
    let mut tokens = Vec::new();
    if let Some(hint) = hint {
        tokens.push(Token::Native(hint.to_owned()));
    }
    if !trusted {
        return tokens;
    }
    let refs = &message.references;
    let references: Vec<&String> = if refs.len() > MAX_REFERENCES + 1 {
        refs.iter().take(1).chain(&refs[refs.len() - MAX_REFERENCES..]).collect()
    } else {
        refs.iter().collect()
    };
    let ids = message.message_id.iter().chain(message.in_reply_to.iter()).chain(references);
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

/// A `Message-ID` as compared: no angle brackets or surrounding space, any case.
pub fn normalize_message_id(raw: &str) -> String {
    raw.trim().trim_start_matches('<').trim_end_matches('>').trim().to_lowercase()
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
