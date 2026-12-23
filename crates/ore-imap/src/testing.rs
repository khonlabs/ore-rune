//! A connection for tests: what the server says is scripted, and what the client sends is kept.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::time::Duration;

use ore_net::stream::{Private, Wait};

use crate::response::{self, Response};
use crate::{Client, Error, reader};

/// Where a script has the server keep quiet: the read there waits in vain, as one past its time
/// limit does, and the script goes on after it.
pub(crate) const QUIET: char = '\0';

/// Where a script has the server say the rest later: what comes before it is read apart from
/// what comes after.
pub(crate) const LATER: char = '\u{1}';

/// A connection whose server says its script, and keeps what the client sends.
pub(crate) struct Wire {
    script: VecDeque<Part>,
    sent: Vec<u8>,
    /// Each time limit the client set on its reads, in order: `None` for the usual one.
    waits: RefCell<Vec<Option<Duration>>>,
}

/// A stretch of the script.
enum Part {
    /// What the server says, read without a break.
    Says(io::Cursor<Vec<u8>>),
    /// A wait in vain.
    Quiet,
}

impl Wire {
    /// A connection whose server says `script`, keeping [`QUIET`] where it marks it, and saying
    /// the rest [`LATER`] where it marks that.
    pub(crate) fn new(script: &str) -> Self {
        let mut parts = VecDeque::new();
        let mut says = String::new();
        for c in script.chars() {
            if c == QUIET || c == LATER {
                parts.push_back(Part::Says(io::Cursor::new(std::mem::take(&mut says).into_bytes())));
            }
            if c == QUIET {
                parts.push_back(Part::Quiet);
            } else if c != LATER {
                says.push(c);
            }
        }
        parts.push_back(Part::Says(io::Cursor::new(says.into_bytes())));
        Self { script: parts, sent: Vec::new(), waits: RefCell::default() }
    }

    /// What the client sent, as text.
    pub(crate) fn sent(&self) -> String {
        String::from_utf8_lossy(&self.sent).into_owned()
    }

    /// Each time limit the client set on its reads, in order.
    pub(crate) fn waits(&self) -> Vec<Option<Duration>> {
        self.waits.borrow().clone()
    }
}

impl Read for Wire {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while let Some(part) = self.script.front_mut() {
            match part {
                Part::Says(said) => {
                    let read = said.read(buf)?;
                    if read > 0 {
                        return Ok(read);
                    }
                    self.script.pop_front();
                }
                Part::Quiet => {
                    self.script.pop_front();
                    return Err(io::ErrorKind::WouldBlock.into());
                }
            }
        }
        Ok(0)
    }
}

impl Write for Wire {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.sent.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Private for Wire {}

impl Wait for Wire {
    fn wait_up_to(&self, limit: Option<Duration>) -> io::Result<()> {
        self.waits.borrow_mut().push(limit);
        Ok(())
    }
}

/// A client greeted by a server that then says `script`, and offers `capabilities`.
pub(crate) fn client(capabilities: &str, script: &str) -> Client<Wire> {
    let wire = Wire::new(&format!("* OK [CAPABILITY IMAP4rev1 {capabilities}] ready\r\n{script}"));
    match Client::greet(wire) {
        Ok(client) => client,
        Err(error) => panic!("the greeting is read: {error}"),
    }
}

/// What `wire`, a whole response, says, as it is read off a connection.
pub(crate) fn parse(wire: &[u8]) -> Result<Response, Error> {
    response::parse(reader::read_response(&mut io::BufReader::new(wire))?)
}

/// What `client` sent.
pub(crate) fn sent(client: &Client<Wire>) -> String {
    client.connection().sent()
}
