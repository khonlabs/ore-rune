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

/// Reads one response from `reader`, CRLF and literals included.
pub(crate) fn read_response(reader: &mut impl BufRead) -> Result<Vec<u8>, Error> {
    let mut response = Vec::new();
    loop {
        let start = response.len();
        let read = reader.take(MAX_LINE as u64 + 1).read_until(b'\n', &mut response).map_err(broken)?;
        if read == 0 {
            return Err(Error::Closed("The server closed the connection.".to_owned()));
        }
        if !response.ends_with(b"\n") {
            return Err(if read > MAX_LINE {
                Error::TooLarge
            } else {
                Error::Closed("The server closed the connection mid-answer.".to_owned())
            });
        }
        let Some(size) = announced_literal(&response[start..]) else { return Ok(response) };
        if size > MAX_LITERAL {
            return Err(Error::TooLarge);
        }
        let at = response.len();
        response.resize(at + size, 0);
        reader.read_exact(&mut response[at..]).map_err(broken)?;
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
    match error.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => {
            Error::Closed("The server took too long to answer.".to_owned())
        }
        io::ErrorKind::UnexpectedEof => Error::Closed("The server closed the connection mid-answer.".to_owned()),
        _ => Error::Closed(format!("The connection to the server broke: {error}")),
    }
}

#[cfg(test)]
mod tests;
