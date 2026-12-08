//! Address fields read entry by entry (RFC 5322 §3.4), leniently, as people type them and mail in
//! the wild writes them: `"Doe, Jane" <jane@x.com>, bob@y.com (Bob), Team: a@b.com;`.

use super::{Address, single_line};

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
    split_entries(raw)
        .into_iter()
        .filter_map(|entry| {
            let text = entry.trim();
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

/// Entries split at commas and semicolons outside quotes, angle brackets and comments.
fn split_entries(raw: &str) -> Vec<&str> {
    let mut entries = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    let mut escaped = false;
    let mut angles = 0_usize;
    let mut comments = 0_usize;
    for (index, c) in raw.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' if comments == 0 => quoted = !quoted,
            '<' if !quoted && comments == 0 => angles += 1,
            '>' if !quoted && comments == 0 => angles = angles.saturating_sub(1),
            '(' if !quoted => comments += 1,
            ')' if !quoted => comments = comments.saturating_sub(1),
            ',' | ';' if !quoted && angles == 0 && comments == 0 => {
                entries.push(&raw[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    entries.push(&raw[start..]);
    entries
}

fn parse_mailbox(raw: &str) -> Option<Address> {
    let mut text = raw.trim();
    // Group syntax, "Team: a@b.com": the group's name goes.
    if let Some(colon) = index_outside_quotes(text, ':') {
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
            let email = text[open + 1..close].trim();
            return email.contains('@').then(|| Address::new(clean_name(&text[..open]), email));
        }
        Brackets::Unclear => return None,
        Brackets::None => {}
    }
    // A bare address, with an optional "(Comment Name)".
    let (email, name) = match (text.find('('), text.rfind(')')) {
        (Some(open), Some(close)) if open < close => {
            (format!("{}{}", &text[..open], &text[close + 1..]), clean_name(&text[open + 1..close]))
        }
        _ => (text.to_owned(), String::new()),
    };
    let email = email.trim();
    email.contains('@').then(|| Address::new(name, email))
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

/// The brackets of a mailbox entry, outside its quoted-strings and comments. A quote or comment
/// that never closes quotes nothing: the brackets are read as if it weren't there.
fn brackets(text: &str) -> Brackets {
    scan_brackets(text, true).or_else(|| scan_brackets(text, false)).unwrap_or(Brackets::Unclear)
}

/// The brackets of `text`, skipping its quoted-strings and comments when `quoting`. `None` when
/// one of them never closes.
fn scan_brackets(text: &str, quoting: bool) -> Option<Brackets> {
    let (mut quoted, mut comments, mut escaped) = (false, 0_usize, false);
    let (mut open, mut close) = (None, None);
    for (index, c) in text.char_indices() {
        if escaped {
            escaped = false;
        } else if quoted || comments > 0 {
            match c {
                '\\' => escaped = true,
                '"' if quoted => quoted = false,
                '(' if !quoted => comments += 1,
                ')' if !quoted => comments -= 1,
                _ => {}
            }
        } else if c.is_whitespace() {
        } else if c == '(' && quoting {
            comments = 1;
        } else if close.is_some() {
            return Some(Brackets::Unclear);
        } else {
            match c {
                '"' if quoting => quoted = true,
                '<' if open.is_none() => open = Some(index),
                '>' if open.is_some() => close = Some(index),
                '<' | '>' => return Some(Brackets::Unclear),
                _ => {}
            }
        }
    }
    if quoted || comments > 0 {
        return None;
    }
    Some(match (open, close) {
        (None, _) => Brackets::None,
        (Some(open), Some(close)) => Brackets::One { open, close },
        (Some(_), None) => Brackets::Unclear,
    })
}

/// "Team:" with nothing after the colon: a group that lists no one.
fn is_empty_group(text: &str) -> bool {
    index_outside_quotes(text, ':').is_some_and(|colon| text[colon + 1..].trim().is_empty())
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

fn index_outside_quotes(text: &str, target: char) -> Option<usize> {
    let mut quoted = false;
    let mut escaped = false;
    for (index, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if c == target && !quoted => return Some(index),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests;
