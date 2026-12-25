//! Header fields (RFC 5322 §2.2) and structured values with parameters (RFC 2045 §5.1, RFC 2231).

use std::borrow::Cow;
use std::collections::HashMap;

use ore_core::charset::decode_unlabeled;
use ore_core::without_comments;

use crate::transfer::hex_pair;
use crate::{charset, encoded_word};

/// A header block: fields in order, names compared without case. Values are unfolded and trimmed,
/// but not decoded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Headers {
    fields: Vec<Field>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub value: String,
}

impl Headers {
    /// Reads a header block with CRLF or bare LF line endings.
    ///
    /// A bare CR becomes a space: RFC 5322 has CR only as part of CRLF, and one left in a value
    /// would carry into reply recipients, the headers Ore writes and SMTP commands.
    pub fn parse(block: &[u8]) -> Self {
        let text = block_text(block);
        let mut fields: Vec<Field> = Vec::new();
        for line in text.split('\n') {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let line: Cow<'_, str> = if line.contains('\r') { line.replace('\r', " ").into() } else { line.into() };
            if line.starts_with([' ', '\t']) {
                // A folded continuation of the field before.
                let continuation = line.trim();
                if let Some(last) = fields.last_mut().filter(|_| !continuation.is_empty()) {
                    if !last.value.is_empty() {
                        last.value.push(' ');
                    }
                    last.value.push_str(continuation);
                }
                continue;
            }
            let Some((name, value)) = line.split_once(':') else { continue };
            let name = name.trim();
            if !name.is_empty() {
                fields.push(Field { name: name.to_owned(), value: value.trim().to_owned() });
            }
        }
        Self { fields }
    }

    pub fn fields(&self) -> &[Field] {
        &self.fields
    }

    /// The first field named `name`.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.all(name).next()
    }

    /// Every field named `name`, in order.
    pub fn all<'h>(&'h self, name: &str) -> impl Iterator<Item = &'h str> {
        self.fields.iter().filter(move |field| field.name.eq_ignore_ascii_case(name)).map(|field| field.value.as_str())
    }

    /// The first field named `name`, its encoded-words decoded.
    pub fn decoded(&self, name: &str) -> Option<Cow<'_, str>> {
        self.get(name).map(encoded_word::decode)
    }
}

impl FromIterator<Field> for Headers {
    fn from_iter<I: IntoIterator<Item = Field>>(fields: I) -> Self {
        Self { fields: fields.into_iter().collect() }
    }
}

/// A header block as text: as UTF-8 when it is, as nearly every block is. Otherwise line by line,
/// so raw 8-bit text in one field (an unencoded TIS-620 subject, common in older Thai mail) reads
/// as what it most likely is and garbles no other field.
fn block_text(block: &[u8]) -> Cow<'_, str> {
    match std::str::from_utf8(block) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => {
            let lines: Vec<String> = block.split(|&b| b == b'\n').map(decode_unlabeled).collect();
            Cow::Owned(lines.join("\n"))
        }
    }
}

/// A structured value: `text/html; charset="utf-8"` or `attachment; filename*=UTF-8''…`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Params {
    /// The main value in lowercase: `text/html`, `attachment`.
    pub value: String,
    /// Parameters by lowercase name, with RFC 2231 continuations and charsets resolved and
    /// encoded-words decoded.
    params: HashMap<String, String>,
}

impl Params {
    pub fn parse(raw: &str) -> Self {
        let (plain, comments) = without_comments(raw);
        let plain = plain.trim_start();
        // The value is one word: what follows it is parameters, even where their `;` is left out.
        let end = plain.find([';', ' ', '\t']).unwrap_or(plain.len());
        let mut params = attributes(&plain[end..]);
        // A file named without the quotes it needs keeps its parentheses: `filename=report (1).pdf`.
        if !comments.is_empty() {
            let named: Vec<_> = attributes(raw).into_iter().filter(|(name, _)| names_a_file(name)).collect();
            if !named.is_empty() {
                params.retain(|(name, _)| !names_a_file(name));
                params.extend(named);
            }
        }
        Self::from_attributes(plain[..end].to_lowercase(), params)
    }

    /// The Content-Type `raw`, `None` where a part has no such field. One that isn't there is
    /// `text/plain`, and so is one that names no type or only half of one (RFC 2045 §5.2); its
    /// parameters stay, so that what it names is still a file.
    pub fn content_type(raw: Option<&str>) -> Self {
        let mut content_type = Self::parse(raw.unwrap_or("text/plain; charset=us-ascii"));
        if !content_type.value.split_once('/').is_some_and(|(kind, subtype)| !kind.is_empty() && !subtype.is_empty()) {
            "text/plain".clone_into(&mut content_type.value);
        }
        content_type
    }

    /// Resolves already split, unquoted `name`/`value` pairs, as an IMAP BODYSTRUCTURE lists them.
    ///
    /// RFC 2231 §4: the extended form (`filename*=`) says what the plain one (`filename=`) can only
    /// approximate, so it wins whichever comes first; continuations (`filename*0*=`,
    /// `filename*1=`) win over both.
    pub fn from_attributes(value: String, attributes: impl IntoIterator<Item = (String, String)>) -> Self {
        let mut params: HashMap<String, String> = HashMap::new();
        let mut extended: HashMap<String, Option<String>> = HashMap::new();
        let mut continuations: HashMap<String, Vec<Continuation>> = HashMap::new();
        for (name, text) in attributes {
            let name = name.trim().to_lowercase();
            let (name, encoded) = match name.strip_suffix('*') {
                Some(base) => (base.to_owned(), true),
                None => (name, false),
            };
            let section = name.split_once('*').and_then(|(base, index)| Some((base, index.parse::<u32>().ok()?)));
            if let Some((base, index)) = section {
                continuations.entry(base.to_owned()).or_default().push(Continuation { index, text, encoded });
            } else if encoded {
                let (charset, text) = split_extended(&text);
                params.insert(name.clone(), charset::decode(&percent_decoded(text), Some(charset.unwrap_or("utf-8"))));
                extended.insert(name, charset.map(str::to_owned));
            } else if !extended.contains_key(&name) {
                params.insert(name, text);
            }
        }
        for (name, mut pieces) in continuations {
            pieces.sort_by_key(|piece| piece.index);
            let mut charset = None;
            let mut bytes = Vec::new();
            for piece in &pieces {
                if piece.encoded {
                    let text = if piece.index == 0 {
                        let (label, text) = split_extended(&piece.text);
                        charset = label;
                        text
                    } else {
                        &piece.text
                    };
                    bytes.extend(percent_decoded(text));
                } else {
                    bytes.extend_from_slice(piece.text.as_bytes());
                }
            }
            let charset = charset.or_else(|| extended.get(&name).and_then(Option::as_deref)).unwrap_or("utf-8");
            params.insert(name, charset::decode(&bytes, Some(charset)));
        }
        // Many mailers write encoded-words where RFC 2231 has its own encoding, and cut them anywhere
        // between continuations: they are read once each value is whole.
        for value in params.values_mut().filter(|value| encoded_word::looks_encoded(value)) {
            *value = encoded_word::decode_parameter(value).into_owned();
        }
        Self { value, params }
    }

    /// The parameter `name`, whatever its case.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.params.get(&name.to_lowercase()).map(String::as_str)
    }
}

/// Whether the parameter `name` is a file's name as it is: one encoded has no parentheses.
fn names_a_file(name: &str) -> bool {
    name.eq_ignore_ascii_case("filename") || name.eq_ignore_ascii_case("name")
}

/// The `name=value` pairs of `raw`, separated by `;`. A quoted value ends at its closing quote,
/// whatever follows it up to the next `;`; one never closed ends at that `;` too.
fn attributes(raw: &str) -> Vec<(String, String)> {
    let mut attributes = Vec::new();
    let mut rest = raw;
    while let Some(end) = rest.find(['=', ';']) {
        let (name, after) = (rest[..end].trim(), &rest[end + 1..]);
        if rest.as_bytes()[end] == b';' {
            rest = after;
            continue;
        }
        let after = after.trim_start();
        let (value, after) = after.strip_prefix('"').and_then(quoted).unwrap_or_else(|| {
            let end = after.find(';').unwrap_or(after.len());
            (after[..end].trim().trim_start_matches('"').to_owned(), &after[end..])
        });
        attributes.push((name.to_owned(), value));
        rest = after.find(';').map_or("", |next| &after[next + 1..]);
    }
    attributes
}

/// The quoted string `text` starts inside, and what follows its closing quote. A `\` escapes only a
/// quote or another `\`: any other is itself, as in a path a sender on Windows wrote.
fn quoted(text: &str) -> Option<(String, &str)> {
    let mut value = String::new();
    let mut chars = text.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        match c {
            '"' => return Some((value, &text[index + 1..])),
            '\\' => value.push(chars.next_if(|(_, next)| matches!(next, '"' | '\\')).map_or(c, |(_, next)| next)),
            _ => value.push(c),
        }
    }
    None
}

/// One section of a parameter split across several (`name*N` or `name*N*`).
struct Continuation {
    index: u32,
    text: String,
    encoded: bool,
}

/// `charset'language'text`: the charset, when named, and the text.
fn split_extended(value: &str) -> (Option<&str>, &str) {
    let mut parts = value.splitn(3, '\'');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(charset), Some(_language), Some(text)) => (Some(charset).filter(|c| !c.is_empty()), text),
        _ => (None, value),
    }
}

/// `%XX` escapes as the bytes they stand for. A `%` not followed by two hex digits is kept, and
/// so is what follows it ("100%_off").
pub(crate) fn percent_decoded(text: &str) -> Vec<u8> {
    let input = text.as_bytes();
    let mut bytes = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        let escaped = (input[index] == b'%').then(|| input.get(index + 1..index + 3).and_then(hex_pair)).flatten();
        match escaped {
            Some(byte) => {
                bytes.push(byte);
                index += 3;
            }
            None => {
                bytes.push(input[index]);
                index += 1;
            }
        }
    }
    bytes
}

#[cfg(test)]
mod tests;
