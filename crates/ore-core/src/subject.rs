//! What a message is about: its subject as shown, as an answer to it is headed, and as it names a
//! conversation. A mail client says what it answers or forwards before the subject, in whatever
//! language it speaks ("Re:", "AW:", "ตอบ:", "回复："), so all of them are read.

use crate::search::is_thai;

/// What a mail client puts before a subject.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Prefix {
    Reply,
    Forward,
}

/// The words before a reply's subject, in lowercase: what the clients people write with put there.
/// "VS" answers in Finnish and forwards in Danish; either way, it isn't what the message is about.
const REPLIES: &[&str] = &[
    "re",
    "aw",
    "antw",
    "sv",
    "vs",
    "rif",
    "res",
    "odp",
    "ynt",
    "vá",
    "απ",
    "رد",
    "ตอบ",
    "ตอบกลับ",
    "回复",
    "回覆",
    "答复",
    "答覆",
    "返信",
    "회신",
    "답장",
];

/// The words before a forward's.
const FORWARDS: &[&str] = &["fwd", "fw", "wg", "tr", "rv", "enc", "ilt", "πρθ", "ส่งต่อ", "转发", "轉寄", "転送", "전달"];

/// A prefix ends before this many characters, whatever number it carries.
const LONGEST: usize = 12;

/// The prefix `subject` starts with, and what comes after it: a word, how often it was said where the
/// client counts ("Re[2]:", "Re (3):"), and a colon, as wide as the script it is written in.
fn prefix(subject: &str) -> Option<(Prefix, &str)> {
    let (at, colon) = subject.char_indices().take(LONGEST).find(|&(_, c)| matches!(c, ':' | '：'))?;
    let word = subject[..at].split(['[', '(']).next().unwrap_or_default().trim();
    let is_among = |known: &[&str]| known.iter().any(|known| is_same_word(word, known));
    let prefix = if is_among(REPLIES) {
        Prefix::Reply
    } else if is_among(FORWARDS) {
        Prefix::Forward
    } else {
        return None;
    };
    Some((prefix, &subject[at + colon.len_utf8()..]))
}

/// Whether `word`, in any case, is `known`, in lowercase.
fn is_same_word(word: &str, known: &str) -> bool {
    word.eq_ignore_ascii_case(known)
        || (!word.is_ascii() && word.chars().flat_map(char::to_lowercase).eq(known.chars()))
}

/// A subject as rows and headers show it.
pub fn display_subject(subject: &str) -> &str {
    let subject = subject.trim();
    if subject.is_empty() { "(No subject)" } else { subject }
}

/// A reply's subject: "Re: " before the original's, unless that says it is one already.
pub fn reply_subject(subject: &str) -> String {
    prefixed(subject, Prefix::Reply, "Re:")
}

/// A forward's subject: "Fwd: " before the original's, unless that says it is one already.
pub fn forward_subject(subject: &str) -> String {
    prefixed(subject, Prefix::Forward, "Fwd:")
}

fn prefixed(subject: &str, wanted: Prefix, written: &str) -> String {
    let subject = subject.trim();
    if prefix(subject).is_some_and(|(found, _)| found == wanted) {
        subject.to_owned()
    } else if subject.is_empty() {
        written.to_owned()
    } else {
        format!("{written} {subject}")
    }
}

/// A subject reduced to what names the conversation: list tags (`[dev]`) and what says it answers or
/// forwards dropped, whitespace runs made one space, any case.
pub fn base_subject(subject: &str) -> String {
    let mut rest = subject;
    loop {
        rest = rest.trim_start();
        if rest.starts_with('[')
            && let Some(close) = rest.find(']')
        {
            rest = &rest[close + 1..];
            continue;
        }
        let Some((_, after)) = prefix(rest) else { break };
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

#[cfg(test)]
mod tests;
