//! What a model answered in a chat, read for Ore to show: what it says, and the emails it wrote,
//! which Ore offers as drafts.
//!
//! An answer is read the same while it is still coming as once it is whole, so the chat shows it
//! as it is written: an email the model hasn't finished is a draft already, and a tag half
//! written shows as nothing.

use std::ops::Range;

use crate::text::{Text, tidy};

/// A chat answer, in the parts Ore shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply(Vec<Part>);

/// One part of a chat answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// What the model says.
    Said(Text),
    /// The body of an email it wrote for the person to send.
    Draft(String),
}

const OPEN: &str = "<email>";
const CLOSE: &str = "</email>";

impl Reply {
    /// The parts `answer` is written in.
    pub fn parse(answer: &str) -> Self {
        let answer = whole_tags(&tidy_start(answer));
        let lower = answer.to_ascii_lowercase();
        let mut parts = Vec::new();
        let mut from = 0;
        while let Some(at) = lower[from..].find(OPEN) {
            said(&answer[from..from + at], &mut parts);
            let start = from + at + OPEN.len();
            let end = lower[start..].find(CLOSE).map_or(answer.len(), |end| start + end);
            let draft = tidy(&answer[start..end]);
            if !draft.is_empty() {
                parts.push(Part::Draft(draft));
            }
            from = (end + CLOSE.len()).min(answer.len());
        }
        said(&answer[from..], &mut parts);
        Self(parts)
    }

    pub fn parts(&self) -> &[Part] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The emails it wrote, in order.
    pub fn drafts(&self) -> impl Iterator<Item = &str> {
        self.0.iter().filter_map(|part| match part {
            Part::Draft(draft) => Some(draft.as_str()),
            Part::Said(_) => None,
        })
    }

    /// The answer as plain text, for the clipboard.
    pub fn plain(&self) -> String {
        let parts: Vec<String> = self
            .0
            .iter()
            .map(|part| match part {
                Part::Said(text) => text.plain(),
                Part::Draft(draft) => draft.clone(),
            })
            .collect();
        parts.join("\n\n")
    }
}

/// Takes `text` in as something said, when it says anything.
fn said(text: &str, parts: &mut Vec<Part>) {
    let text = Text::parse(text);
    if !text.is_empty() {
        parts.push(Part::Said(text));
    }
}

/// `answer` without the reasoning some local models write out ahead of it: gone once it is
/// closed, and all there is while it is still being written.
fn tidy_start(answer: &str) -> String {
    let trimmed = answer.trim_start();
    match trimmed.strip_prefix("<think>") {
        Some(rest) => rest.split_once("</think>").map_or_else(String::new, |(_, answer)| answer.to_owned()),
        None => answer.to_owned(),
    }
}

/// `answer` without the start of an email tag it ends in: one still being written.
fn whole_tags(answer: &str) -> String {
    let Some(at) = answer.rfind('<') else { return answer.to_owned() };
    let tail = answer[at..].to_ascii_lowercase();
    let half = |tag: &str| tag.len() > tail.len() && tag.starts_with(&tail);
    if half(OPEN) || half(CLOSE) { answer[..at].to_owned() } else { answer.to_owned() }
}

/// Where `text` cites messages, and by which numbers: `[3]`, or several at once as `[3, 5]`. Each
/// number's place takes in its brackets when it stands alone in them.
pub fn cites(text: &str) -> Vec<(Range<usize>, u32)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(open) = text[from..].find('[').map(|at| from + at) {
        let Some(close) = text[open..].find(']').map(|at| open + at) else { break };
        let inside = &text[open + 1..close];
        let numbers = numbers(inside, open + 1);
        match numbers.as_slice() {
            [] => from = open + 1,
            [(_, number)] => {
                found.push((open..close + 1, *number));
                from = close + 1;
            }
            _ => {
                found.extend(numbers);
                from = close + 1;
            }
        }
    }
    found
}

/// The numbers `inside` a pair of brackets lists, with where each stands, `inside` starting at
/// `offset`; none unless it lists numbers alone.
fn numbers(inside: &str, offset: usize) -> Vec<(Range<usize>, u32)> {
    let mut found = Vec::new();
    let mut at = 0;
    for piece in inside.split(',') {
        let number = piece.trim();
        let start = at + (piece.len() - piece.trim_start().len());
        at += piece.len() + 1;
        match number.parse::<u32>() {
            Ok(value) if number.len() <= 4 && number.bytes().all(|byte| byte.is_ascii_digit()) => {
                found.push((offset + start..offset + start + number.len(), value));
            }
            _ => return Vec::new(),
        }
    }
    found
}

#[cfg(test)]
mod tests;
