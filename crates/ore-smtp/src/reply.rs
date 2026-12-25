//! What a server answers each command with: a three-digit code, and text on one line or more
//! (`250-…` until `250 …`). A reply longer than a server has reason to send is refused before it
//! is read whole.

use std::fmt;
use std::io::{BufRead, Read};

use crate::Error;

/// The longest one line of a reply runs: RFC 5321 asks for 512 octets at most.
const MAX_LINE: usize = 4096;

/// The most lines one reply runs to: an EHLO answer names a few dozen extensions.
const MAX_LINES: usize = 256;

/// A server's reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub code: u16,
    /// Its text, a line each, without the code.
    pub lines: Vec<String>,
}

/// What a reply has to say for the conversation to go on, by the first digit of its code: the one a
/// client acts on, whatever the others are (RFC 5321 §4.3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wanted {
    /// The command is done (2yz).
    Done,
    /// The server waits for the rest: the message, a username, a password (3yz).
    More,
}

impl Reply {
    /// This reply where the conversation wants `wanted`: a no (4yz, 5yz) is [`Error::Refused`], and
    /// a yes to something else isn't an answer.
    pub(crate) fn wanted(self, wanted: Wanted) -> Result<Self, Error> {
        match (self.code / 100, wanted) {
            (2, Wanted::Done) | (3, Wanted::More) => Ok(self),
            (4 | 5, _) => Err(Error::Refused(self)),
            _ => Err(Error::Garbled(format!("It said “{self}” out of turn."))),
        }
    }

    /// Whether the server may do better later (4xx): busy, greylisting, a mailbox it can't reach
    /// now.
    pub fn is_transient(&self) -> bool {
        (400..500).contains(&self.code)
    }

    /// Whether it turns down the account's credentials, or asks for some (530, 534, 535).
    pub fn refuses_sign_in(&self) -> bool {
        matches!(self.code, 530 | 534 | 535)
    }

    /// Whether it says the message has more recipients than the server takes, temporary as its code
    /// may be: by the enhanced code X.5.3 (RFC 3463 §3.6), or in words, from a server without
    /// enhanced codes, under the codes RFC 5321 §4.5.3.1.10 names for it (452, and 552 of old).
    pub(crate) fn is_too_many_recipients(&self) -> bool {
        let coded = |line: &str| ["4.5.3", "5.5.3"].iter().any(|code| line.trim().starts_with(code));
        let worded = |line: &str| line.to_ascii_lowercase().contains("too many recipients");
        self.lines.iter().any(|line| coded(line) || matches!(self.code, 452 | 552) && worded(line))
    }
}

impl fmt::Display for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.code)?;
        for line in self.lines.iter().map(|line| line.trim()).filter(|line| !line.is_empty()) {
            write!(f, " {line}")?;
        }
        Ok(())
    }
}

/// Reads one reply from `reader`.
pub(crate) fn read(reader: &mut impl BufRead) -> Result<Reply, Error> {
    let mut code = None;
    let mut lines = Vec::new();
    loop {
        let mut line = Vec::new();
        let read = reader.take(MAX_LINE as u64 + 1).read_until(b'\n', &mut line).map_err(broken)?;
        if read == 0 {
            return Err(Error::Closed("The server closed the connection.".to_owned()));
        }
        if !line.ends_with(b"\n") {
            return Err(if read > MAX_LINE {
                Error::Garbled("A line of its reply ran past what a server sends.".to_owned())
            } else {
                Error::Closed("The server closed the connection mid-answer.".to_owned())
            });
        }
        let line = String::from_utf8_lossy(&line);
        let line = line.trim_end_matches(['\r', '\n']);
        let (this, last, text) = parse_line(line).ok_or_else(|| garbled(line))?;
        if *code.get_or_insert(this) != this {
            return Err(garbled(line));
        }
        lines.push(text.to_owned());
        if last {
            return Ok(Reply { code: this, lines });
        }
        if lines.len() == MAX_LINES {
            return Err(Error::Garbled("Its reply ran past what a server sends.".to_owned()));
        }
    }
}

/// A line's code, whether it is the reply's last, and its text: `250-PIPELINING`, `250 OK`, `354`.
fn parse_line(line: &str) -> Option<(u16, bool, &str)> {
    let digits = line.get(..3)?;
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) || !(b'2'..=b'5').contains(&digits.as_bytes()[0]) {
        return None;
    }
    let code = digits.parse().ok()?;
    match line.as_bytes().get(3) {
        None => Some((code, true, "")),
        Some(b' ') => Some((code, true, &line[4..])),
        Some(b'-') => Some((code, false, &line[4..])),
        Some(_) => None,
    }
}

fn garbled(line: &str) -> Error {
    let line: String = line.chars().take(200).collect();
    Error::Garbled(format!("A reply’s line was “{line}”."))
}

/// A connection that broke, or kept silent too long, as Ore's error.
pub(crate) fn broken(error: std::io::Error) -> Error {
    Error::Closed(ore_net::stream::broke(&error))
}

#[cfg(test)]
mod tests;
