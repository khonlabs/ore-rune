//! A message's MIME tree as BODYSTRUCTURE describes it (RFC 3501 §7.4.2 and the `body` rule of
//! §9): what each part is and how large, without its bytes. Extension data Ore doesn't read (MD5,
//! language, location) is passed over, and so is the tree inside an attached message, which is a
//! file of its own.
//!
//! Servers write it loosely: iCloud leaves a space where a list ends or parameters would come, others
//! leave out how many lines a text has, or what an attached message is. What a part is, how it is
//! encoded and how large it is must be there; what is missing past that costs itself alone.

use crate::Error;
use crate::parse::Cursor;

/// How deeply parts may nest: deeper than any mail program writes, shallow enough that a hostile
/// server can't exhaust the stack.
const MAX_DEPTH: usize = 24;

/// The parameters of a header field, in order: their names as sent, and their values unquoted but
/// otherwise as sent, in whatever charset and encoding (RFC 2231, RFC 2047 or none) their sender
/// wrote them.
pub type Parameters = Vec<(String, Vec<u8>)>;

/// One node of a message's MIME tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Structure {
    /// `multipart/<subtype>`, its parts in order.
    Multipart {
        /// In lowercase: `mixed`, `alternative`, `related`.
        subtype: String,
        /// Its Content-Type's (`boundary`, `start`).
        params: Parameters,
        parts: Vec<Structure>,
    },
    Single(Single),
}

/// A part that isn't multipart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Single {
    /// `type/subtype`, in lowercase.
    pub mime_type: String,
    /// Its Content-Type's (`charset`, `name`).
    pub params: Parameters,
    /// Its Content-ID, as sent.
    pub id: Option<String>,
    /// Its Content-Transfer-Encoding, in lowercase.
    pub encoding: String,
    /// How many bytes its body takes as sent, encoded.
    pub size: u64,
    pub disposition: Option<Disposition>,
}

/// A part's Content-Disposition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disposition {
    /// `attachment` or `inline`, in lowercase.
    pub value: String,
    /// Its own (`filename`).
    pub params: Parameters,
}

/// A body structure, at its opening parenthesis.
pub(crate) fn structure(cursor: &mut Cursor<'_>) -> Result<Structure, Error> {
    cursor.among_strings(|cursor| node(cursor, 0))
}

fn node(cursor: &mut Cursor<'_>, depth: usize) -> Result<Structure, Error> {
    if depth > MAX_DEPTH {
        return Err(cursor.garbled("parts nested less deeply"));
    }
    cursor.expect(b'(')?;
    let structure = if cursor.peek() == Some(b'(') { multipart(cursor, depth)? } else { single(cursor)? };
    // What a newer server adds, Ore passes over.
    while more(cursor) {
        cursor.skip_value()?;
    }
    cursor.expect(b')')?;
    Ok(structure)
}

/// Whether a list goes on, past the space before its next value.
fn more(cursor: &mut Cursor<'_>) -> bool {
    let is_apart = cursor.eat(b' ');
    cursor.spaces();
    is_apart && cursor.peek() != Some(b')')
}

/// Its parts, its subtype, then any parameters; past the opening parenthesis.
fn multipart(cursor: &mut Cursor<'_>, depth: usize) -> Result<Structure, Error> {
    let mut parts = Vec::new();
    // RFC 3501 runs the parts together; some servers put a space between them.
    while cursor.peek() == Some(b'(') {
        parts.push(node(cursor, depth + 1)?);
        cursor.spaces();
    }
    let subtype = text(cursor.string()?).to_ascii_lowercase();
    let params = if more(cursor) { parameters(cursor)? } else { Vec::new() };
    Ok(Structure::Multipart { subtype, params, parts })
}

/// Its type, fields and what its type adds, then its disposition; past the opening parenthesis.
fn single(cursor: &mut Cursor<'_>) -> Result<Structure, Error> {
    let kind = word(cursor)?;
    cursor.space()?;
    let subtype = word(cursor)?;
    cursor.space()?;
    let params = parameters(cursor)?;
    cursor.space()?;
    let id = cursor.nstring()?.map(text);
    cursor.space()?;
    // The description, which nothing shows.
    cursor.nstring()?;
    cursor.space()?;
    // A server that doesn't know the encoding may say NIL: the bytes are as they are.
    let encoding = cursor.nstring()?.map_or_else(|| "7bit".to_owned(), |encoding| text(encoding).to_ascii_lowercase());
    cursor.space()?;
    let size = if cursor.eat_word(b"NIL") { 0 } else { cursor.number()? };
    if kind == "message" && matches!(subtype.as_str(), "rfc822" | "global") {
        // The attached message's envelope, its own structure and its lines: none of them where the server
        // couldn't read it.
        cursor.attempt(|cursor| {
            for _ in 0..2 {
                cursor.space()?;
                cursor.skip_value()?;
            }
            cursor.space()?;
            cursor.number()
        });
    } else if kind == "text" {
        // Its lines, which some servers don't count.
        cursor.attempt(|cursor| {
            cursor.space()?;
            cursor.number()
        });
    }
    // The MD5, which Ore doesn't check, then the disposition.
    let mut disposition = None;
    if more(cursor) {
        cursor.skip_value()?;
        if more(cursor) {
            disposition = cursor.attempt(disposition_of);
            if disposition.is_none() {
                cursor.skip_value()?;
            }
        }
    }
    // Of a Content-Type that names no type, a server may say so by an empty string: it is
    // `text/plain` as one left out is (RFC 2045 §5.2).
    let mime_type =
        if kind.is_empty() || subtype.is_empty() { "text/plain".into() } else { format!("{kind}/{subtype}") };
    Ok(Structure::Single(Single { mime_type, params, id, encoding, size, disposition }))
}

/// A type or a subtype, in lowercase: empty for none.
fn word(cursor: &mut Cursor<'_>) -> Result<String, Error> {
    Ok(cursor.nstring()?.map(text).unwrap_or_default().to_ascii_lowercase())
}

/// `("attachment" ("filename" "a.pdf"))`.
fn disposition_of(cursor: &mut Cursor<'_>) -> Result<Disposition, Error> {
    cursor.expect(b'(')?;
    let value = text(cursor.string()?).to_ascii_lowercase();
    let params = if more(cursor) { parameters(cursor)? } else { Vec::new() };
    cursor.spaces();
    cursor.expect(b')')?;
    Ok(Disposition { value, params })
}

/// `("charset" "utf-8" "name" "a.pdf")`, or NIL for none.
fn parameters(cursor: &mut Cursor<'_>) -> Result<Parameters, Error> {
    if cursor.eat_word(b"NIL") {
        return Ok(Vec::new());
    }
    cursor.expect(b'(')?;
    cursor.spaces();
    let mut params = Vec::new();
    while !cursor.eat(b')') {
        let name = text(cursor.string()?);
        cursor.space()?;
        let value = cursor.nstring()?.unwrap_or_default();
        cursor.spaces();
        params.push((name, value));
    }
    Ok(params)
}

/// Bytes a server sent as a string that should be ASCII, as text.
fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned())
}

#[cfg(test)]
mod tests;
