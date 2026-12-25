//! Address lists (RFC 5322 §3.4) and message ids (§3.6.4) in headers, read leniently and written
//! strictly. The list syntax itself is the domain's ([`ore_core::parse_typed`]), shared with what a
//! person types; headers add encoded-words.

use std::borrow::Cow;

use ore_core::{Address, Typed, addr_spec, ascii_domain, parse_typed, phrase, single_line};

use crate::encoded_word::{self, MAX_UNENCODED_LEN};

/// Longest message id kept: a header line holds at most 998 characters (RFC 5322 §2.1.1), so
/// anything longer is noise, such as a run of unclosed brackets.
pub const MAX_MESSAGE_ID_LEN: usize = 998;

/// Most References ids kept from one header: the conversation's root and the newest ancestors, as
/// clients that shorten the header keep them (RFC 5537 §3.4.4). Honest mail stays well inside it.
pub const MAX_REFERENCES: usize = 62;

/// The addresses of an address-list value: `"Doe, Jane" <jane@x.com>, bob@y.com (Bob),
/// Team: a@b.com;`, read as [`parse_typed`] reads them, their names' encoded-words decoded.
/// Entries that name no address are left out.
pub fn parse_list(raw: &str) -> Vec<Address> {
    parse_typed(raw)
        .into_iter()
        .filter_map(Typed::address)
        .map(|address| Address { name: decoded_name(address.name), ..address })
        .collect()
}

/// `address` for a header: a non-ASCII or overlong name as encoded-words, one with specials as a
/// quoted-string, the address as [`mailbox`] writes it. Its only line breaks are folds, whatever
/// received mail put in the name or address.
pub fn format(address: &Address) -> String {
    let mailbox = mailbox(&address.email);
    let name = single_line(&address.name);
    let name = name.trim();
    if name.is_empty() {
        return mailbox;
    }
    // Room left for the name once " <" + addr-spec + ">" share its line.
    let room = MAX_UNENCODED_LEN.saturating_sub(mailbox.len() + 3);
    if name.is_ascii() && !encoded_word::looks_encoded(name) {
        let written = phrase(name);
        if written.len() <= room {
            return format!("{written} <{mailbox}>");
        }
    }
    // On a line of its own: one that holds an encoded word is short (RFC 2047 §2).
    format!("{}\r\n <{mailbox}>", encoded_word::encode(name))
}

/// `email` as it goes into a header or the envelope: an [`addr_spec`], its domain as A-labels
/// ([`ascii_domain`]), so only a mailbox whose own name is more than ASCII needs a server that takes
/// SMTPUTF8.
pub fn mailbox(email: &str) -> String {
    ascii_domain(&addr_spec(email)).into_owned()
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
                    // An id has no spaces of its own: a fold put them there.
                    let id: String = raw[start..index].split_whitespace().collect();
                    if (1..=MAX_MESSAGE_ID_LEN).contains(&id.len()) {
                        ids.push(id);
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

/// A display name with its encoded-words decoded, on one line: encoded-words can carry CR, LF and
/// other controls, and a name is always one line.
fn decoded_name(name: String) -> String {
    match encoded_word::decode(&name) {
        Cow::Borrowed(_) => name,
        Cow::Owned(decoded) => single_line(&decoded).trim().to_owned(),
    }
}

#[cfg(test)]
mod tests;
