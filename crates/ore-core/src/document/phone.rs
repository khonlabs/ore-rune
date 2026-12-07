//! Phone numbers: those written out in text ("call +66 2 123 4567"), found as a person reads them,
//! and what a `tel:` link may hold.
//!
//! A date, a time, a price, a meeting's ID and its PIN are written in digits too, and a press on a
//! number places a call, so what reads as one is kept narrow:
//!
//! - an international number: `+`, then 7 to 15 digits (E.164), any trunk `(0)` after the country
//!   code aside: `+66 2 123 4567`, `+44 (0)20 7946 0958`, `+1 (800) 555-0199`;
//! - a national number, from its trunk prefix: `0`, a digit other than `0`, 9 to 12 digits in all
//!   and at least two to each group: `02-123-4567`, `081 234 5678`, `0812345678`, `(02) 123 4567`;
//! - a North American number: three digits, three and four, apart by `-` or `.`, or the first
//!   three in brackets, after a `1` or not: `415-555-0123`, `(415) 555-0123`, `1-800-555-0199`.
//!
//! Digits are grouped by one space, `-` or `.`, or by brackets. Groups apart by spaces alone are
//! a meeting's ID or PIN as often as a North American number, and only make up the other two. A
//! number stands apart from the words around it: a Latin letter, a digit of any script, or what
//! joins digits into an address, an amount or a code (`@`, `/`, `#`, `%`, …) right before or after
//! it makes it no number. A letter of a script written without spaces, as Thai is, may touch it.

use std::ops::{Range, RangeInclusive};

/// Most digits a number has (E.164).
const MAX_DIGITS: usize = 15;
/// Fewest digits an international number has, its country code among them.
const MIN_INTERNATIONAL: usize = 7;
/// How many digits a national number has, its trunk prefix among them.
const NATIONAL: RangeInclusive<usize> = 9..=12;
/// Most digits brackets close in: an area code or a trunk prefix.
const MAX_BRACKETED: usize = 5;

/// Where the phone numbers in `text` are, in order. Linear however the text is crafted.
pub fn phone_numbers(text: &str) -> impl Iterator<Item = Range<usize>> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if !starts_run(bytes, at) || !stands_apart_before(text, at) {
            at += 1;
            continue;
        }
        let run = Run::read(bytes, at);
        found.extend(run.numbers(text));
        at = run.end().max(at + 1);
    }
    found.into_iter()
}

/// Whether `number`, what follows `tel:`, is a number to call: digits, after a `+` when
/// international, grouped by `-`, `.` or brackets, 3 to 15 of them; then what is dialled once the
/// call connects, after a pause (`,`): digits, `*` and `#`; then parameters (`;ext=12`).
pub(crate) fn is_dialable(number: &str) -> bool {
    let mut parts = number.split(';');
    let dialled = parts.next().unwrap_or_default();
    let (number, keyed) = dialled.split_once(',').unwrap_or((dialled, ""));
    let digits = number.strip_prefix('+').unwrap_or(number);
    let count = digits.bytes().filter(u8::is_ascii_digit).count();
    (3..=MAX_DIGITS).contains(&count)
        && digits.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'.' | b'(' | b')'))
        && keyed.bytes().all(|b| b.is_ascii_digit() || matches!(b, b',' | b'*' | b'#'))
        && parts.all(|parameter| {
            !parameter.is_empty()
                && parameter.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'=' | b'%' | b'+'))
        })
}

/// `written`, a number as text writes it, as it is dialled: its digits, after a `+` when
/// international, without the trunk `(0)` an international number may keep for reading at home.
pub(crate) fn dialled(written: &str) -> String {
    let international = written.trim_start().starts_with('+');
    let written = if international { written.replacen("(0)", "", 1) } else { written.to_owned() };
    let digits = written.chars().filter(char::is_ascii_digit);
    if international { std::iter::once('+').chain(digits).collect() } else { digits.collect() }
}

/// Whether a run of digit groups may start at `at`: a `+` or a digit, or brackets around an area
/// code with the number going on after them.
fn starts_run(bytes: &[u8], at: usize) -> bool {
    match bytes[at] {
        b'+' | b'0'..=b'9' => true,
        b'(' => Group::read(bytes, at).is_some_and(|group| match bytes.get(group.range.end) {
            Some(b' ') => bytes.get(group.range.end + 1).is_some_and(u8::is_ascii_digit),
            Some(b) => b.is_ascii_digit(),
            None => false,
        }),
        _ => false,
    }
}

/// Whether what comes before `at` leaves a number starting there a word of its own. A `.` or a
/// `:` may end the word before ("Tel.", "โทร:"), unless a digit comes before it, in a decimal or
/// a time.
fn stands_apart_before(text: &str, at: usize) -> bool {
    let mut before = text[..at].chars().rev();
    match before.next() {
        None => true,
        Some('.' | ':') => before.next().is_none_or(|c| !c.is_numeric()),
        Some(c) => !joins(c),
    }
}

/// Whether what comes at `at` leaves a number ending there a word of its own.
fn stands_apart_after(text: &str, at: usize) -> bool {
    text[at..].chars().next().is_none_or(|c| !joins(c))
}

/// Whether `c`, touching a number, makes it part of something longer: a word in Latin letters, a
/// longer number in any script's digits, an address, an amount or a code.
fn joins(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || c.is_numeric()
        || matches!(c, '+' | '-' | '_' | '/' | '\\' | '@' | '#' | '*' | '=' | '&' | '%')
        || matches!(c, '$' | '€' | '£' | '¥' | '฿' | '₹' | '₩')
}

/// Digits apart from those around them: `081`, or `(02)` in brackets.
#[derive(Clone, Debug)]
struct Group {
    /// Where it is, its brackets included.
    range: Range<usize>,
    /// How many digits it has.
    digits: usize,
    bracketed: bool,
    /// What sets it apart from the group before: a space, `-` or `.`, or nothing next to brackets.
    after: Option<u8>,
}

impl Group {
    /// The group at `at`, set apart from any before it by nothing.
    fn read(bytes: &[u8], at: usize) -> Option<Self> {
        let bracketed = *bytes.get(at)? == b'(';
        let first = at + usize::from(bracketed);
        let digits = bytes[first..].iter().take_while(|b| b.is_ascii_digit()).count();
        let mut end = first + digits;
        if bracketed {
            if !(1..=MAX_BRACKETED).contains(&digits) || bytes.get(end) != Some(&b')') {
                return None;
            }
            end += 1;
        }
        (digits > 0).then_some(Self { range: at..end, digits, bracketed, after: None })
    }

    /// Its first digit.
    fn first(&self, bytes: &[u8]) -> u8 {
        bytes[self.range.start + usize::from(self.bracketed)]
    }

    /// Whether it is `(0)`, the trunk prefix an international number may keep for reading at home.
    fn is_trunk(&self, bytes: &[u8]) -> bool {
        self.bracketed && self.digits == 1 && self.first(bytes) == b'0'
    }
}

/// Digit groups one after another, from where a number may start: the numbers among them.
struct Run {
    /// Where it starts, at its `+` if it has one.
    start: usize,
    plus: bool,
    groups: Vec<Group>,
}

impl Run {
    /// The groups from `start`, as many as follow one another.
    fn read(bytes: &[u8], start: usize) -> Self {
        let plus = bytes[start] == b'+';
        let mut groups = Vec::new();
        let mut at = start + usize::from(plus);
        while at < bytes.len() {
            let last = groups.last().map(|group: &Group| group.bracketed);
            let after = match (last, bytes[at]) {
                (None, _) => None,
                (Some(_), b @ (b' ' | b'-' | b'.')) => Some(b),
                (Some(_), b'(') => None,
                // Digits run on from brackets alone: other digits were part of the group before.
                (Some(bracketed), b) if bracketed && b.is_ascii_digit() => None,
                _ => break,
            };
            let Some(mut group) = Group::read(bytes, at + usize::from(after.is_some())) else { break };
            group.after = after;
            at = group.range.end;
            groups.push(group);
        }
        Self { start, plus, groups }
    }

    /// Where it ends.
    fn end(&self) -> usize {
        self.groups.last().map_or(self.start, |group| group.range.end)
    }

    /// The numbers among its groups, in order: from each group a word could start at, the longest
    /// number there.
    fn numbers(&self, text: &str) -> Vec<Range<usize>> {
        let mut numbers = Vec::new();
        let mut first = 0;
        while first < self.groups.len() {
            let group = &self.groups[first];
            let starts_word = first == 0 || group.after == Some(b' ') || self.groups[first - 1].bracketed;
            let plus = first == 0 && self.plus;
            let found = starts_word.then(|| self.longest(text, first, plus)).flatten();
            match found {
                Some(count) => {
                    let start = if plus { self.start } else { group.range.start };
                    numbers.push(start..self.groups[first + count - 1].range.end);
                    first += count;
                }
                None => first += 1,
            }
        }
        numbers
    }

    /// How many groups from `first` make the longest number there, if any do: a number goes on to
    /// the end of the run, or stops before a space. Once a number has grouped its digits by `-` or
    /// `.`, a space ends it: "+1 513-516-2459 520 437 117" is a number and a PIN.
    fn longest(&self, text: &str, first: usize, plus: bool) -> Option<usize> {
        let bytes = text.as_bytes();
        let (mut digits, mut dashed) = (0, false);
        let fitting = self.groups[first..]
            .iter()
            .enumerate()
            .take_while(|&(index, group)| {
                if index > 0 && group.after == Some(b' ') && dashed {
                    return false;
                }
                dashed |= index > 0 && matches!(group.after, Some(b'-' | b'.'));
                digits += group.digits;
                digits <= MAX_DIGITS + 1
            })
            .count();
        (1..=fitting).rev().find(|&count| {
            let groups = &self.groups[first..first + count];
            let ends = match self.groups.get(first + count) {
                Some(next) => next.after == Some(b' '),
                None => stands_apart_after(text, self.end()),
            };
            ends && is_number(bytes, plus, groups)
        })
    }
}

/// Whether `groups`, after a `+` when `plus`, make up a phone number.
fn is_number(bytes: &[u8], plus: bool, groups: &[Group]) -> bool {
    let digits: usize = groups.iter().map(|group| group.digits).sum();
    if plus {
        let trunk = groups.get(1).is_some_and(|group| group.is_trunk(bytes));
        return (MIN_INTERNATIONAL..=MAX_DIGITS).contains(&(digits - usize::from(trunk)));
    }
    is_national(bytes, groups, digits) || is_north_american(bytes, groups)
}

/// `0`, a digit other than `0`, and the rest, at least two digits to a group.
fn is_national(bytes: &[u8], groups: &[Group], digits: usize) -> bool {
    let first = &groups[0];
    NATIONAL.contains(&digits)
        && groups.iter().all(|group| group.digits >= 2)
        && first.first(bytes) == b'0'
        && bytes[first.range.start + usize::from(first.bracketed) + 1] != b'0'
}

/// An area code, an exchange and a line, 3, 3 and 4 digits, the first two not starting with `0` or
/// `1`, after a `1` or not: apart by the same `-` or `.`, or the area code in brackets.
fn is_north_american(bytes: &[u8], groups: &[Group]) -> bool {
    let (lead, groups) = match groups {
        [lead, rest @ ..] if rest.len() == 3 => (Some(lead), rest),
        _ => (None, groups),
    };
    let [area, exchange, line] = groups else { return false };
    let shaped = [area.digits, exchange.digits, line.digits] == [3, 3, 4]
        && !exchange.bracketed
        && !line.bracketed
        && area.first(bytes) >= b'2'
        && exchange.first(bytes) >= b'2';
    let apart = if area.bracketed {
        matches!(exchange.after, None | Some(b' ')) && line.after.is_some()
    } else {
        matches!(exchange.after, Some(b'-' | b'.')) && line.after == exchange.after
    };
    let led = lead.is_none_or(|lead| {
        !lead.bracketed
            && lead.digits == 1
            && lead.first(bytes) == b'1'
            && (if area.bracketed { area.after != Some(b'.') } else { area.after == exchange.after })
    });
    shaped && apart && led
}

#[cfg(test)]
mod tests;
