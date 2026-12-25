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

/// What a reply comes to, by the first digit of its code alone: a server may answer with a code
/// no one has listed, and means by it what every other of that digit does (RFC 5321 §4.2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 2yz: it did what was asked.
    Done,
    /// 3yz: it waits for the rest of what it was asked.
    GoOn,
    /// 4yz: it won't now, and may later: busy, greylisting, a mailbox it can't reach.
    NotNow,
    /// 5yz: it won't, however often it is asked.
    Never,
}

impl Reply {
    /// What it comes to.
    pub fn kind(&self) -> Kind {
        match self.code {
            ..300 => Kind::Done,
            300..400 => Kind::GoOn,
            400..500 => Kind::NotNow,
            500.. => Kind::Never,
        }
    }

    /// Whether the server says no, for now or for good.
    pub(crate) fn is_refusal(&self) -> bool {
        matches!(self.kind(), Kind::NotNow | Kind::Never)
    }

    /// Whether it is about the connection rather than what was asked, which a server may answer
    /// anything with: it is closing it (421, RFC 5321 §3.8), or wants Ore signed in.
    pub(crate) fn is_about_the_connection(&self) -> bool {
        self.code == 421 || self.refuses_sign_in()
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
