//! Address fields read entry by entry (RFC 5322 §3.4), leniently, as people type them and mail in
//! the wild writes them: `"Doe, Jane" <jane@x.com>, bob@y.com (Bob), Team: a@b.com;`.

use std::collections::HashMap;
use std::ops::Range;

use super::{Address, breaks_line, is_complete_address, is_envelope_path, single_line, without_comments};
use crate::filename::is_hidden;

/// One entry of an address field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    Address(Address),
    /// Text that names no address, such as a name alone or an address missing its "@", trimmed.
    Unreadable(String),
}

impl Typed {
    /// The address the entry names, if it names one.
    pub fn address(self) -> Option<Address> {
        match self {
            Self::Address(address) => Some(address),
            Self::Unreadable(_) => None,
        }
    }
}

/// An address field entry by entry, as a person typed it (the composer's To, Cc and Bcc) or a
/// header wrote it: each address, and each entry that names none. Blank entries and empty groups
/// ("undisclosed-recipients:;") name no one, so they are neither. Names come unquoted and on one
/// line; encoded-words in them are left for whoever reads headers to decode.
pub fn parse_typed(raw: &str) -> Vec<Typed> {
    split_outside_quotes(raw, &[',', ';'])
        .into_iter()
        .filter_map(|entry| {
            let text = raw[entry].trim();
            if text.is_empty() {
                return None;
            }
            match parse_mailbox(text) {
                Some(address) => Some(Typed::Address(address)),
                None if is_empty_group(text) => None,
                None => Some(Typed::Unreadable(text.to_owned())),
            }
        })
        .collect()
}

/// The entries of an address field a person types or pastes into, and where each stands in `raw`:
/// read as [`parse_typed`] reads a header, and further, where people write lists no header would
/// hold, so that no one in them is missed:
///
/// - addresses apart by spaces alone, each behind the name before it, if any (`a@x.com b@y.com`,
///   `Jane Doe jane@x.com`), as copied from a page or a spreadsheet's row;
/// - names with a comma in a list apart by semicolons (`Doe, Jane <jane@x.com>; …`), as Outlook
///   copies one.
///
/// Only what a server would take is an address ([`is_envelope_path`]): `ploy@` is words still.
pub fn typed_entries(raw: &str) -> Vec<(Range<usize>, Typed)> {
    let lists = split_outside_quotes(raw, &[';']);
    let semicolons = lists.len() > 1;
    let mut entries = Vec::new();
    for list in lists {
        let named_with_comma = semicolons
            && envelope(&raw[list.clone()])
                .is_some_and(|address| address.name.contains(',') && !address.name.contains('@'));
        let separators: &[char] = if named_with_comma { &[] } else { &[','] };
        for entry in split_outside_quotes(&raw[list.clone()], separators) {
            let entry = trimmed(raw, list.start + entry.start..list.start + entry.end);
            let text = &raw[entry.clone()];
            match envelope(text) {
                Some(address) => entries.push((entry, Typed::Address(address))),
                None if text.is_empty() || is_empty_group(text) => {}
                None => split_at_addresses(raw, entry, &mut entries),
            }
        }
    }
    entries
}

/// Adds to `entries` those `entry` of `raw` holds with nothing but spaces between them: each ends
/// with an address in full or a bracket closed, and starts with the name before it. What is left
/// after the last names no one. Each word is looked at once, however many name no one.
fn split_at_addresses(raw: &str, entry: Range<usize>, entries: &mut Vec<(Range<usize>, Typed)>) {
    let (mut start, mut end) = (entry.start, entry.start);
    // Where the last bracket opened that hasn't closed.
    let mut bracket = None;
    for word in raw[entry.clone()].split_inclusive(char::is_whitespace) {
        bracket = word.rfind('<').map(|at| end + at).or(bracket);
        end += word.len();
        let word = word.trim_end();
        let address = if word.ends_with('>') {
            bracket.take().and_then(|open| named_in_brackets(&raw[start..end], open - start))
        } else {
            named_by_last_word(&raw[start..end], word)
        };
        if let Some(address) = address {
            entries.push((trimmed(raw, start..end), Typed::Address(address)));
            (start, bracket) = (end, None);
        }
    }
    let rest = trimmed(raw, start..entry.end);
    if !rest.is_empty() {
        entries.push((rest.clone(), Typed::Unreadable(raw[rest].to_owned())));
    }
}

/// The address `text` ends with in the brackets it opens at `open`, behind the name before them: none
/// while they hold no address.
fn named_in_brackets(text: &str, open: usize) -> Option<Address> {
    let email = clean_email(text[open + 1..].trim_end().strip_suffix('>')?);
    let is_address = email.contains('@') && is_envelope_path(&email);
    is_address.then(|| envelope(text).unwrap_or_else(|| Address::new(clean_name(&text[..open]), email)))
}

/// The address `text` ends with in its last word `word`, in no brackets, behind the name before it:
/// none while the word is no address.
fn named_by_last_word(text: &str, word: &str) -> Option<Address> {
    let name = text.trim().strip_suffix(word)?;
    let email = clean_email(word);
    let email = email.trim_matches(['"', '\'', '(', ')', '[', ']']);
    is_complete_address(email).then(|| Address::new(clean_name(name), email))
}

/// The one mailbox `text` names, if a server would take its address.
fn envelope(text: &str) -> Option<Address> {
    parse_mailbox(text).filter(|address| is_envelope_path(&address.email))
}

/// `range` of `raw` without the whitespace at its ends.
fn trimmed(raw: &str, range: Range<usize>) -> Range<usize> {
    let text = &raw[range.clone()];
    let start = range.start + text.len() - text.trim_start().len();
    start..start + text.trim().len()
}

/// The content of an RFC 5322 quoted-string with its quoted-pairs undone: `\"` is `"`, `\\` is
/// `\`, and a backslash before anything else stands for that character.
pub fn unescape_quoted_pairs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut escaped = false;
    for c in text.chars() {
        if c == '\\' && !escaped {
            escaped = true;
        } else {
            escaped = false;
            out.push(c);
        }
    }
    out
}

/// Where the parts of `raw` between `separators` stand, those in quotes, angle brackets and comments
/// separating nothing.
fn split_outside_quotes(raw: &str, separators: &[char]) -> Vec<Range<usize>> {
    let mut cuts: Vec<Range<usize>> = Vec::new();
    // How many there were when the last bracket opened: those since are inside it, once it closes. One
    // that never does holds nothing.
    let mut bracket = None;
    for (index, c) in outside_quotes(raw) {
        match c {
            '<' => bracket = Some(cuts.len()),
            '>' => cuts.truncate(bracket.take().unwrap_or(cuts.len())),
            _ if separators.contains(&c) => cuts.push(index..index + c.len_utf8()),
            _ => {}
        }
    }
    let starts = std::iter::once(0).chain(cuts.iter().map(|cut| cut.end));
    let ends = cuts.iter().map(|cut| cut.start).chain([raw.len()]);
    starts.zip(ends).map(|(start, end)| start..end).collect()
}

/// The characters of `text` outside its quoted-strings and comments, and where each stands: of a
/// quoted-string its opening quote alone, of a comment nothing. A quote or a comment that never closes
/// holds nothing, or everyone named after it would go unread.
fn outside_quotes(text: &str) -> impl Iterator<Item = (usize, char)> {
    let ends = quoted_ends(text);
    let mut from = 0;
    text.char_indices().filter(move |&(index, c)| {
        if index < from {
            return false;
        }
        match ends.get(&index) {
            Some(&end) => {
                from = end;
                c == '"'
            }
            None => true,
        }
    })
}

/// Where what starts at each quote and each parenthesis of `text` ends, by where it starts, if it does.
fn quoted_ends(text: &str) -> HashMap<usize, usize> {
    let mut ends = HashMap::new();
    let (mut quote, mut comments, mut escaped) = (None, Vec::new(), false);
    for (index, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => {
                if let Some(open) = quote.replace(index) {
                    ends.insert(open, index + 1);
                }
            }
            '(' => comments.push(index),
            ')' => {
                if let Some(open) = comments.pop() {
                    ends.insert(open, index + 1);
                }
            }
            _ => {}
        }
    }
    ends
}

fn parse_mailbox(raw: &str) -> Option<Address> {
    let mut text = raw.trim();
    // Group syntax, "Team: a@b.com": the group's name goes.
    if let Some(colon) = group_colon(text) {
        let before_address = text.find(['<', '@']).is_none_or(|first| colon < first);
        if before_address {
            text = text[colon + 1..].trim();
        }
    }
    if text.is_empty() {
        return None;
    }
    match brackets(text) {
        // "Name <address>".
        Brackets::One { open, close } => {
            let (email, _) = without_comments(&text[open + 1..close]);
            let email = clean_email(&joined(&email));
            return email.contains('@').then(|| Address::new(clean_name(&text[..open]), email));
        }
        Brackets::Unclear => return None,
        Brackets::None => {}
    }
    // A bare address, with an optional "(Comment Name)".
    let (email, comments) = without_comments(text);
    let name = comments.first().copied().map(clean_name).unwrap_or_default();
    let email = if comments.is_empty() { email } else { joined(&email).into() };
    let email = clean_email(&email);
    email.contains('@').then(|| Address::new(name, email))
}

/// An address as it reads, without what comes along from where it was copied: the marks of direction and
/// zero-width spaces no one sees, the quotes around it, the `mailto:` of its link, the full stop of its
/// sentence. No server takes mail for an address with them. Joiners stay: a domain may be spelled with
/// them.
fn clean_email(raw: &str) -> String {
    const QUOTES: [(char, char); 4] = [('"', '"'), ('\'', '\''), ('“', '”'), ('‘', '’')];
    const LINK: &str = "mailto:";
    let seen: String = raw.chars().filter(|&c| breaks_line(c) || !is_hidden(c)).collect();
    let email = seen.trim();
    let quoted = QUOTES.iter().find_map(|&(open, close)| email.strip_prefix(open)?.strip_suffix(close));
    let email = quoted.unwrap_or(email);
    let email = match email.split_at_checked(LINK.len()) {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case(LINK) => rest,
        _ => email,
    };
    email.strip_suffix(['.', '。']).unwrap_or(email).trim().to_owned()
}

/// An address without the spaces a header may have around its dots and its `@` (RFC 5322 §4.4), where
/// one too long for its line is folded.
fn joined(email: &str) -> String {
    let joins = |c: char| c == '.' || c == '@';
    let mut words = email.split_whitespace();
    let mut joined = words.next().unwrap_or_default().to_owned();
    for word in words {
        if !joined.ends_with(joins) && !word.starts_with(joins) {
            joined.push(' ');
        }
        joined.push_str(word);
    }
    joined
}

/// Where an entry's `<address>` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Brackets {
    /// It has none: it is a bare address, if anything.
    None,
    /// One, from `open` to `close`, with a display name before it and nothing but comments after.
    One { open: usize, close: usize },
    /// More than one, one never closed, or words after it: the entry names more than one mailbox,
    /// and taking one of them would leave the others out unseen ("Jane <jane@x.com> bob@y.com").
    Unclear,
}

/// The brackets of a mailbox entry, outside its quoted-strings and comments.
fn brackets(text: &str) -> Brackets {
    let (mut open, mut close) = (None, None);
    for (index, c) in outside_quotes(text).filter(|(_, c)| !c.is_whitespace()) {
        match c {
            _ if close.is_some() => return Brackets::Unclear,
            '<' if open.is_none() => open = Some(index),
            '>' if open.is_some() => close = Some(index),
            '<' | '>' => return Brackets::Unclear,
            _ => {}
        }
    }
    match (open, close) {
        (None, _) => Brackets::None,
        (Some(open), Some(close)) => Brackets::One { open, close },
        (Some(_), None) => Brackets::Unclear,
    }
}

/// "Team:" with nothing after the colon: a group that lists no one.
fn is_empty_group(text: &str) -> bool {
    group_colon(text).is_some_and(|colon| text[colon + 1..].trim().is_empty())
}

/// A display name as it reads: unquoted, on one line, without the single quotes some mailers
/// wrap names in.
fn clean_name(raw: &str) -> String {
    let name = raw.trim();
    let name = match name.strip_prefix('"').and_then(|inner| inner.strip_suffix('"')) {
        Some(quoted) => unescape_quoted_pairs(quoted),
        None => name.to_owned(),
    };
    let name = single_line(&name);
    let name = name.trim();
    name.strip_prefix('\'').and_then(|inner| inner.strip_suffix('\'')).unwrap_or(name).to_owned()
}

/// Where the colon after a group's name stands in `text`, if it has one.
fn group_colon(text: &str) -> Option<usize> {
    outside_quotes(text).find_map(|(index, c)| (c == ':').then_some(index))
}

#[cfg(test)]
mod tests;
