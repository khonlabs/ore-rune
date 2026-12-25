//! Reading what a server says, a whole response at a time: its line, and each literal the line
//! announces (`{n}` at its end) with the rest of the line after it, so that the parser never
//! waits on the connection. A response bigger than Ore reads is refused before it is read
//! whole.

use std::io::{self, BufRead, Read};

use crate::Error;

/// The longest one line of a response runs, its literals aside: room for a search that names
/// several hundred thousand messages.
pub const MAX_LINE: usize = 8 << 20;

/// The most bytes one literal holds: a message whole, files and all.
pub const MAX_LITERAL: usize = 256 << 20;

/// A response as it came. Its literals are apart from its line, so that a message, files and all,
/// is handed on as it was read, never copied.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Received {
    /// Its line, CRLF included, as if nothing came between a literal's `{n}`, with the line end
    /// after it, and the rest of the line.
    pub line: Vec<u8>,
    /// Each literal, with where in the line it came, in order.
    pub literals: Vec<(usize, Vec<u8>)>,
}

/// Reads one response from `reader`.
pub(crate) fn read_response(reader: &mut impl BufRead) -> Result<Received, Error> {
    let mut response = Received::default();
    loop {
        let line = &mut response.line;
        let start = line.len();
        let read = reader.take(MAX_LINE as u64 + 1).read_until(b'\n', line).map_err(broken)?;
        if read == 0 {
            return Err(Error::Closed("The server closed the connection.".to_owned()));
        }
        if !line.ends_with(b"\n") {
            return Err(if read > MAX_LINE {
                Error::TooLarge
            } else {
                Error::Closed("The server closed the connection mid-answer.".to_owned())
            });
        }
        // A server may leave a blank line between two responses.
        if response.literals.is_empty() && matches!(line.as_slice(), b"\r\n" | b"\n") {
            line.clear();
            continue;
        }
        let Some(size) = announced_literal(&line[start..]) else { return Ok(response) };
        if size > MAX_LITERAL {
            return Err(Error::TooLarge);
        }
        let mut literal = vec![0; size];
        reader.read_exact(&mut literal).map_err(broken)?;
        response.literals.push((line.len(), literal));
    }
}

/// The size of the literal `line` ends by announcing: `{n}` (or `{n+}`) just before its line end.
fn announced_literal(line: &[u8]) -> Option<usize> {
    let line = line.strip_suffix(b"\n")?;
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let inner = line.strip_suffix(b"}")?;
    let open = inner.iter().rposition(|&byte| byte == b'{')?;
    let digits = &inner[open + 1..];
    let digits = digits.strip_suffix(b"+").unwrap_or(digits);
    if digits.is_empty() || digits.len() > 12 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(digits).ok()?.parse().ok()
}

/// A connection that broke, or kept silent too long, as Ore's error.
pub(crate) fn broken(error: io::Error) -> Error {
    Error::Closed(ore_net::stream::broke(&error))
}

#[cfg(test)]
mod tests;
