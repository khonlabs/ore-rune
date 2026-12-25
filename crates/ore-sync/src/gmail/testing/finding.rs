//! (Tests only.) Gmail's search words, as far as Ore writes them, and what they find: words and
//! phrases anywhere in a message, the fields it names (`from:`, `subject:` and the like), marks
//! (`is:unread`, `is:starred`, `has:attachment`), moments in seconds (`after:`, `before:`), a
//! Message-ID (`rfc822msgid:`), any of several in braces, all of several in brackets, and a word left
//! out (`-`).

use ore_mime::message::HeaderSummary;

use super::Kept;
use crate::gmail::labels::{STARRED, UNREAD};

/// One of the search's words.
#[derive(Debug)]
enum Word {
    /// `field:value`, or just a value (field empty), left out when negated.
    Term { negated: bool, field: String, value: String },
    /// Any of these.
    Any(Vec<Word>),
    /// All of these.
    All(Vec<Word>),
}

/// Whether every word of `search` finds `kept`.
pub(super) fn finds(search: &str, kept: &Kept) -> bool {
    let mut chars = search.chars().peekable();
    words(&mut chars).iter().all(|word| matches(word, kept))
}

/// The words up to the end, or to what closes a group.
fn words(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Vec<Word> {
    let mut words = Vec::new();
    loop {
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        match chars.peek() {
            None => return words,
            Some('}' | ')') => {
                chars.next();
                return words;
            }
            Some('{') => {
                chars.next();
                words.push(Word::Any(self::words(chars)));
            }
            Some('(') => {
                chars.next();
                words.push(Word::All(self::words(chars)));
            }
            Some(_) => words.push(term(chars)),
        }
    }
}

/// One term: a sign, a field and a value, the value quoted or running to the next space, brace or
/// bracket.
fn term(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Word {
    let negated = chars.next_if_eq(&'-').is_some();
    let mut field = String::new();
    let mut value = String::new();
    loop {
        match chars.peek().copied() {
            None | Some(' ' | '{' | '}' | '(' | ')') => break,
            Some('"') => {
                chars.next();
                value.extend(chars.by_ref().take_while(|c| *c != '"'));
            }
            Some(':') if field.is_empty() && !value.is_empty() => {
                chars.next();
                field = std::mem::take(&mut value);
            }
            Some(c) => {
                chars.next();
                value.push(c);
            }
        }
    }
    Word::Term { negated, field, value }
}

fn matches(word: &Word, kept: &Kept) -> bool {
    match word {
        Word::Any(words) => words.iter().any(|word| matches(word, kept)),
        Word::All(words) => words.iter().all(|word| matches(word, kept)),
        Word::Term { negated, field, value } => found(field, value, kept) != *negated,
    }
}

fn found(field: &str, value: &str, kept: &Kept) -> bool {
    let summary = HeaderSummary::of_message(&kept.source);
    let holds = |text: &str| text.to_lowercase().contains(&value.to_lowercase());
    let names = |addresses: &[ore_core::Address]| addresses.iter().any(|a| holds(&a.name) || holds(&a.email));
    let second = kept.received.as_second();
    let has = |label: &str| kept.labels.iter().any(|on| on == label);
    match (field, value) {
        ("before", at) => at.parse().is_ok_and(|at: i64| second < at),
        ("after", at) => at.parse().is_ok_and(|at: i64| second >= at),
        ("rfc822msgid", id) => summary.message_id.as_deref() == Some(id),
        ("in", "anywhere") => true,
        ("is", "unread") => has(UNREAD),
        ("is", "read") => !has(UNREAD),
        ("is", "starred") => has(STARRED),
        ("has", "attachment") => summary.likely_has_attachments,
        ("from", _) => names(&summary.from),
        ("to", _) => names(&summary.to),
        ("cc", _) => names(&summary.cc),
        ("subject", _) => holds(&summary.subject),
        _ => holds(&String::from_utf8_lossy(&kept.source)),
    }
}
