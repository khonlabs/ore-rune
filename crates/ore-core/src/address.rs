use std::borrow::Cow;
use std::fmt;

mod comments;
mod idna;
mod list;
mod typing;

pub use comments::without_comments;
pub use idna::ascii_domain;
pub(crate) use idna::{is_domain, to_ascii};
pub use list::{Typed, parse_typed, typed_entries, unescape_quoted_pairs};
pub use typing::{choosing_entry, finished_entries, is_complete_address, typing_entry};

/// A person or mailbox as a header names them: `Ploy Srisuk <ploy@example.com>`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Address {
    /// The display name, empty when the sender gave none.
    pub name: String,
    pub email: String,
}

impl Address {
    pub fn new(name: impl Into<String>, email: impl Into<String>) -> Self {
        Self { name: name.into(), email: email.into() }
    }

    /// An address without a display name.
    pub fn email(email: impl Into<String>) -> Self {
        Self { name: String::new(), email: email.into() }
    }

    /// The name people recognise: the display name, or the address when there is none.
    pub fn display_name(&self) -> &str {
        let name = self.name.trim();
        if name.is_empty() { &self.email } else { name }
    }

    /// Whether this is `email`, whatever its case and surrounding space.
    pub fn is(&self, email: &str) -> bool {
        same_email(&self.email, email)
    }

    /// Up to two letters that stand for them where their name doesn't fit, as on an avatar: the
    /// first letters of their name's first and last words ("Ploy Srisuk": "PS"), or, without a
    /// name, of the address's words before the `@` ("mika.lindqvist@…": "ML", "billing@…":
    /// "B"). Capitals where the script has them; empty when there is nothing to take one from.
    pub fn initials(&self) -> String {
        let named = initials(self.name.split_whitespace());
        if !named.is_empty() {
            return named;
        }
        let local = self.email.rsplit_once('@').map_or(self.email.as_str(), |(local, _)| local);
        // What follows a `+` tags the address, and is no part of whose it is.
        let local = local.split('+').next().unwrap_or_default();
        initials(local.split(['.', '_', '-']))
    }
}

impl fmt::Display for Address {
    /// The address as a person reads and types it, in the composer's fields and a forwarded
    /// message's header block: `Ploy Srisuk <ploy@example.com>`, or the address alone. The name
    /// reads as it is, never encoded, and is quoted where an address field would otherwise split or
    /// misread it. On one line, whatever received mail put in the name or the address.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mailbox = addr_spec(&self.email);
        match single_line(&self.name).trim() {
            "" => f.write_str(&mailbox),
            name => write!(f, "{} <{mailbox}>", phrase(name)),
        }
    }
}

/// `addresses` as a person reads and types them, separated by commas.
pub(crate) fn written(addresses: &[Address]) -> String {
    addresses.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

/// A display name as it can stand before `<address>`: as it is, or as a quoted-string (its quotes
/// and backslashes escaped) when it holds an RFC 5322 special such as a comma.
pub fn phrase(name: &str) -> Cow<'_, str> {
    if !name.contains(['(', ')', '<', '>', '[', ']', ':', ';', '@', '\\', ',', '.', '"']) {
        return Cow::Borrowed(name);
    }
    let mut quoted = String::with_capacity(name.len() + 2);
    quoted.push('"');
    for c in name.chars() {
        if c == '"' || c == '\\' {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    Cow::Owned(quoted)
}

/// `text` on one line: every C0/C1 control, DEL and Unicode line or paragraph separator becomes a
/// space. Text from received mail (a name, a subject) goes into the headers Ore writes and the
/// fields a person edits, where one line break would end the header or the field.
pub fn single_line(text: &str) -> String {
    text.chars().map(|c| if breaks_line(c) { ' ' } else { c }).collect()
}

/// Text pasted into a one-line field, such as a subject, as one line: its lines joined by single
/// spaces and blank ones left out, so the words either side of a break stay apart ("Q3 report\r\nfor
/// review" reads "Q3 report for review").
pub fn joined_lines(text: &str) -> String {
    lines(text).collect::<Vec<_>>().join(" ")
}

/// Text pasted into an address field, as its entries: a line each, as a list of addresses or a
/// column copied from a spreadsheet has them, separated by commas where the line didn't end one
/// already.
pub fn pasted_entries(text: &str) -> String {
    lines(text).fold(String::new(), |mut entries, line| {
        if !entries.is_empty() {
            entries.push_str(if entries.ends_with([',', ';', ':']) { " " } else { ", " });
        }
        entries.push_str(&line);
        entries
    })
}

/// Whether `c` ends a line of text, as Unicode's mandatory breaks do: LF, CR, NEL, a vertical tab,
/// a form feed, or a line or paragraph separator.
pub fn ends_line(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// The lines of `text` that hold anything, each on one line ([`single_line`]) and trimmed.
fn lines(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(ends_line).map(|line| single_line(line).trim().to_owned()).filter(|line| !line.is_empty())
}

/// Whether `c` could end a header line or a command: a control character (CR, LF, NUL, NEL…), DEL,
/// or a Unicode line or paragraph separator.
pub fn breaks_line(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

/// An addr-spec safe between angle brackets and after `MAIL FROM:` / `RCPT TO:`. Only what breaks
/// the line or the brackets is removed; anything else odd is left for the server to refuse visibly.
pub fn addr_spec(email: &str) -> String {
    let kept: String = email.chars().filter(|&c| !breaks_line(c) && c != '<' && c != '>').collect();
    kept.trim().to_owned()
}

/// The first letters of the first and last of `words` that have one.
fn initials<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let mut letters = words.filter_map(first_letter);
    let first = letters.next();
    let last = letters.last();
    first.into_iter().chain(last).flat_map(char::to_uppercase).collect()
}

/// The letter a word starts with to a reader: past quotes, brackets and emoji, and past the
/// vowels Thai and Lao write before the consonant they follow ("เมษา" starts with "ม").
fn first_letter(word: &str) -> Option<char> {
    const LEADING_VOWELS: [std::ops::RangeInclusive<char>; 2] = ['\u{0E40}'..='\u{0E44}', '\u{0EC0}'..='\u{0EC4}'];
    word.chars().find(|c| c.is_alphanumeric() && !LEADING_VOWELS.iter().any(|vowels| vowels.contains(c)))
}

/// Whether two addresses name the same mailbox. Domains are case-insensitive, and in practice so is
/// every local part a person types, so the whole address is compared without case; a domain beyond
/// ASCII is the same as its A-labels, as it goes out ([`ascii_domain`]).
pub fn same_email(a: &str, b: &str) -> bool {
    ascii_domain(a.trim()).eq_ignore_ascii_case(&ascii_domain(b.trim()))
}

/// Longest address a server is given (RFC 5321 §4.5.3.1.3, less its brackets).
const MAX_EMAIL_LEN: usize = 254;

/// Whether `email` is an address mail can go to, as far as can be told before a server is asked: a
/// mailbox's name, an `@` and a domain ([`is_local_part`], [`is_domain`]), no longer than a server
/// reads. It goes as it is into an SMTP forward- or reverse-path (`<email>`) and a header: it holds
/// nothing that would end the command or the brackets early, and turn what follows into parameters such
/// as `NOTIFY=`.
pub fn is_envelope_path(email: &str) -> bool {
    let Some((local, domain)) = email.rsplit_once('@') else { return false };
    is_local_part(local) && is_domain(domain) && ascii_domain(email).len() <= MAX_EMAIL_LEN
}

/// Whether `local` can name a mailbox: in quotes, or without a character only quotes may hold (RFC 5321
/// §4.1.2). Dots may stand anywhere, as they do in addresses Japan's mobile carriers gave out
/// (`a..b.@docomo.ne.jp`), and it may be longer than the standard has it, as the addresses made to answer a
/// notification are.
fn is_local_part(local: &str) -> bool {
    if local.is_empty() || local.contains(|c: char| c.is_whitespace() || c.is_control() || c == '<' || c == '>') {
        return false;
    }
    match local.strip_prefix('"') {
        Some(rest) => rest.strip_suffix('"').is_some_and(|quoted| {
            // An escape that is the last thing in the quotes escapes the quote that would close them.
            let mut escaped = false;
            quoted.chars().all(|c| {
                let ends = c == '"' && !escaped;
                escaped = c == '\\' && !escaped;
                !ends
            }) && !escaped
        }),
        None => !local.contains(['(', ')', '[', ']', ':', ';', '@', '\\', ',', '"']),
    }
}

#[cfg(test)]
mod tests;
