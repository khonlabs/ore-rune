//! Address lists (RFC 5322 §3.4) and message ids (§3.6.4), read leniently and written strictly.

use ore_core::Address;

use crate::encoded_word::{self, MAX_UNENCODED_LEN};
use crate::headers::unescape_quoted_pairs;
use crate::safety::{addr_spec, single_line};

/// Longest message id kept: a header line holds at most 998 characters (RFC 5322 §2.1.1), so
/// anything longer is noise, such as a run of unclosed brackets.
pub const MAX_MESSAGE_ID_LEN: usize = 998;

/// Most References ids kept from one header: the conversation's root and the newest ancestors, as
/// clients that shorten the header keep them (RFC 5537 §3.4.4). Honest mail stays well inside it.
pub const MAX_REFERENCES: usize = 62;

/// The addresses of an address-list value: `"Doe, Jane" <jane@x.com>, bob@y.com (Bob),
/// Team: a@b.com;`. Entries that name no address are left out.
pub fn parse_list(raw: &str) -> Vec<Address> {
    split_entries(raw).into_iter().filter_map(parse_mailbox).collect()
}

/// One entry of an address field as the person typed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    Address(Address),
    /// Text that names no address, such as a name alone or an address missing its "@", trimmed.
    Unreadable(String),
}

/// An address field the person typed (the composer's To, Cc and Bcc), entry by entry: what
/// [`parse_list`] finds, and each entry it would leave out without a word. Blank entries and empty
/// groups ("undisclosed-recipients:;") name no one, so they are neither.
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

/// `address` for a header: a non-ASCII or overlong name as encoded-words, one with specials as a
/// quoted-string. Never holds a line break, whatever received mail put in the name or address.
pub fn format(address: &Address) -> String {
    let mailbox = addr_spec(&address.email);
    let name = single_line(&address.name);
    let name = name.trim();
    if name.is_empty() {
        return mailbox;
    }
    // Room left for the name once " <" + addr-spec + ">" share its line.
    let room = MAX_UNENCODED_LEN.saturating_sub(mailbox.len() + 3);
    let written = if name.is_ascii() && !encoded_word::looks_encoded(name) {
        let written = if needs_quotes(name) { quoted_string(name) } else { name.to_owned() };
        if written.len() <= room { written } else { encoded_word::encode(name) }
    } else {
        encoded_word::encode(name)
    };
    format!("{written} <{mailbox}>")
}

/// `address` for a person to read and edit (the composer's fields, a forwarded header block): the
/// name as it reads, never encoded, quoted where [`parse_list`] would otherwise split or misread it.
pub fn display_format(address: &Address) -> String {
    let mailbox = addr_spec(&address.email);
    let name = single_line(&address.name);
    let name = name.trim();
    match name {
        "" => mailbox,
        _ if needs_quotes(name) => format!("{} <{mailbox}>", quoted_string(name)),
        _ => format!("{name} <{mailbox}>"),
    }
}

/// The ids of a Message-ID, In-Reply-To or References value: its `<id>` tokens, or the value
/// itself when it is one bare id.
pub fn message_ids(raw: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let mut open = None;
    for (index, c) in raw.char_indices() {
        match c {
            '<' => open = Some(index + 1),
            '>' => {
                if let Some(start) = open.take() {
                    let id = &raw[start..index];
                    if !id.is_empty() && id.len() <= MAX_MESSAGE_ID_LEN {
                        ids.push(id.to_owned());
                    }
                }
            }
            _ => {}
        }
    }
    let bare = raw.trim();
    if ids.is_empty()
        && !bare.is_empty()
        && bare.len() <= MAX_MESSAGE_ID_LEN
        && !bare.contains(|c: char| c.is_whitespace() || c == '<' || c == '>')
    {
        ids.push(bare.to_owned());
    }
    ids
}

/// `ids` cut down to [`MAX_REFERENCES`]: the first, the conversation's root, and the newest.
pub fn trim_references(mut ids: Vec<String>) -> Vec<String> {
    if ids.len() > MAX_REFERENCES {
        ids.drain(1..ids.len() - (MAX_REFERENCES - 1));
    }
    ids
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
    // "Name <address>", the last bracket being the address's.
    if let Some(open) = text.rfind('<')
        && let Some(length) = text[open..].find('>')
    {
        let email = text[open + 1..open + length].trim();
        return email.contains('@').then(|| Address::new(clean_name(&text[..open]), email));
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

/// "Team:" with nothing after the colon: a group that lists no one.
fn is_empty_group(text: &str) -> bool {
    index_outside_quotes(text, ':').is_some_and(|colon| text[colon + 1..].trim().is_empty())
}

/// A display name as it reads: unquoted, its encoded-words decoded, on one line. Encoded-words can
/// carry CR, LF and other controls, and a name is always one line.
fn clean_name(raw: &str) -> String {
    let name = raw.trim();
    let name = match name.strip_prefix('"').and_then(|inner| inner.strip_suffix('"')) {
        Some(quoted) => unescape_quoted_pairs(quoted),
        None => name.to_owned(),
    };
    let name = single_line(&encoded_word::decode(&name));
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

/// Whether a name holds an RFC 5322 special, which only a quoted-string can carry.
fn needs_quotes(name: &str) -> bool {
    name.contains(['(', ')', '<', '>', '[', ']', ':', ';', '@', '\\', ',', '.', '"'])
}

/// `text` as a quoted-string, its quotes and backslashes escaped so a trailing backslash can't
/// swallow the closing quote.
fn quoted_string(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for c in text.chars() {
        if c == '"' || c == '\\' {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests;
