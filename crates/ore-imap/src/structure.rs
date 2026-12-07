//! A message's MIME tree as BODYSTRUCTURE describes it (RFC 3501 §7.4.2 and the `body` rule of
//! §9): what each part is and how large, without its bytes. Extension data Ore doesn't read (MD5,
//! language, location) is passed over, and so is the tree inside an attached message, which is a
//! file of its own.

use crate::Error;
use crate::parse::Cursor;

/// How deeply parts may nest: deeper than any mail program writes, shallow enough that a hostile
/// server can't exhaust the stack.
const MAX_DEPTH: usize = 24;

/// One node of a message's MIME tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Structure {
    /// `multipart/<subtype>`, its parts in order.
    Multipart {
        /// In lowercase: `mixed`, `alternative`, `related`.
        subtype: String,
        /// Its Content-Type parameters (`boundary`, `start`), names as sent.
        params: Vec<(String, String)>,
        parts: Vec<Structure>,
    },
    Single(Single),
}

/// A part that isn't multipart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Single {
    /// `type/subtype`, in lowercase.
    pub mime_type: String,
    /// Its Content-Type parameters (`charset`, `name`), names as sent and values unquoted, still
    /// encoded as RFC 2231 or RFC 2047 encodes them.
    pub params: Vec<(String, String)>,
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
    /// Its parameters (`filename`), names as sent and values still encoded, as a part's are.
    pub params: Vec<(String, String)>,
}

/// A body structure, at its opening parenthesis.
pub(crate) fn structure(cursor: &mut Cursor<'_>) -> Result<Structure, Error> {
    node(cursor, 0)
}

fn node(cursor: &mut Cursor<'_>, depth: usize) -> Result<Structure, Error> {
    if depth > MAX_DEPTH {
        return Err(cursor.garbled("parts nested less deeply"));
    }
    cursor.expect(b'(')?;
    let structure = if cursor.peek() == Some(b'(') { multipart(cursor, depth)? } else { single(cursor)? };
    // What a newer server adds, Ore passes over.
    while cursor.eat(b' ') {
        cursor.skip_value()?;
    }
    cursor.expect(b')')?;
    Ok(structure)
}

/// Its parts, its subtype, then any parameters; past the opening parenthesis.
fn multipart(cursor: &mut Cursor<'_>, depth: usize) -> Result<Structure, Error> {
    let mut parts = Vec::new();
    // RFC 3501 runs the parts together; some servers put a space between them.
    while cursor.peek() == Some(b'(') {
        parts.push(node(cursor, depth + 1)?);
        if cursor.looking_at(b" (") {
            cursor.space()?;
        }
    }
    cursor.space()?;
    let subtype = text(cursor.string()?).to_ascii_lowercase();
    let params = if cursor.eat(b' ') { parameters(cursor)? } else { Vec::new() };
    Ok(Structure::Multipart { subtype, params, parts })
}

/// Its type, fields and what its type adds, then its disposition; past the opening parenthesis.
fn single(cursor: &mut Cursor<'_>) -> Result<Structure, Error> {
    let kind = text(cursor.string()?).to_ascii_lowercase();
    cursor.space()?;
    let subtype = text(cursor.string()?).to_ascii_lowercase();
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
    let size = cursor.number()?;
    if kind == "message" && matches!(subtype.as_str(), "rfc822" | "global") {
        // The attached message's envelope, its own structure and its lines.
        for _ in 0..3 {
            cursor.space()?;
            cursor.skip_value()?;
        }
    } else if kind == "text" {
        // Its lines.
        cursor.space()?;
        cursor.number()?;
    }
    let mut disposition = None;
    // The MD5, which Ore doesn't check, then the disposition.
    if cursor.eat(b' ') {
        cursor.skip_value()?;
        if cursor.eat(b' ') {
            disposition = disposition_of(cursor)?;
        }
    }
    let mime_type = format!("{kind}/{subtype}");
    Ok(Structure::Single(Single { mime_type, params, id, encoding, size, disposition }))
}

/// `("attachment" ("filename" "a.pdf"))`, or NIL.
fn disposition_of(cursor: &mut Cursor<'_>) -> Result<Option<Disposition>, Error> {
    if cursor.eat_word(b"NIL") {
        return Ok(None);
    }
    cursor.expect(b'(')?;
    let value = text(cursor.string()?).to_ascii_lowercase();
    let params = if cursor.eat(b' ') { parameters(cursor)? } else { Vec::new() };
    cursor.expect(b')')?;
    Ok(Some(Disposition { value, params }))
}

/// `("charset" "utf-8" "name" "a.pdf")`, or NIL for none.
fn parameters(cursor: &mut Cursor<'_>) -> Result<Vec<(String, String)>, Error> {
    if cursor.eat_word(b"NIL") {
        return Ok(Vec::new());
    }
    cursor.expect(b'(')?;
    let mut params = Vec::new();
    while !cursor.eat(b')') {
        if !params.is_empty() {
            cursor.space()?;
        }
        let name = text(cursor.string()?);
        cursor.space()?;
        let value = cursor.nstring()?.map(text).unwrap_or_default();
        params.push((name, value));
    }
    Ok(params)
}

/// Bytes a server sent as a string, as text: raw 8-bit text in a parameter is read as UTF-8 as far
/// as it is.
fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned())
}

#[cfg(test)]
mod tests;
