//! The client's side of a connection: the greeting and EHLO, making the connection private, and
//! signing in. Each command waits for its reply before the next goes.

use std::io::{BufReader, Read, Write};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use ore_net::stream::{Private, Wait};

use crate::Error;
use crate::reply::{self, Reply};

/// How the client names itself: an address literal, which RFC 5321 §4.1.4 lets a client without
/// a name of its own send. `localhost` would be a name that isn't the client's, which some servers
/// score as spam.
const HELLO: &str = "EHLO [127.0.0.1]";

/// How long a server may take to say goodbye. What was asked of it is answered by then, and whoever
/// asked waits to hear.
const QUIT_TIMEOUT: Duration = Duration::from_secs(3);

/// A conversation with a server over `S`.
pub struct Client<S: Read + Write> {
    pub(crate) connection: BufReader<S>,
    /// What the server offers, from its answer to EHLO: a keyword each, with its parameters.
    extensions: Vec<String>,
}

impl<S: Read + Write> Client<S> {
    /// Reads the server's greeting off `connection` and says hello, learning what it offers.
    pub fn greet(connection: S) -> Result<Self, Error> {
        let mut client = Self { connection: BufReader::new(connection), extensions: Vec::new() };
        client.expect(&[220])?;
        client.hello()?;
        Ok(client)
    }

    /// The client for `connection` once [`start_tls`](Self::start_tls) made it private: it says
    /// hello again, and what the server offers is learnt anew (RFC 3207 §4.2).
    pub fn after_start_tls(connection: S) -> Result<Self, Error> {
        let mut client = Self { connection: BufReader::new(connection), extensions: Vec::new() };
        client.hello()?;
        Ok(client)
    }

    fn hello(&mut self) -> Result<(), Error> {
        let reply = self.command(HELLO, &[250])?;
        // The first line names the server; each one after names an extension.
        self.extensions = reply.lines.into_iter().skip(1).collect();
        Ok(())
    }

    /// The connection, to set how long it waits.
    pub fn connection(&self) -> &S {
        self.connection.get_ref()
    }

    /// Whether the server offers `keyword` (`STARTTLS`, `SMTPUTF8`).
    pub fn offers(&self, keyword: &str) -> bool {
        self.parameters(keyword).is_some()
    }

    /// The parameters of the extension called `keyword`, as the server wrote them.
    pub(crate) fn parameters(&self, keyword: &str) -> Option<&str> {
        self.extensions.iter().find_map(|line| {
            let (name, parameters) = line.split_once(' ').unwrap_or((line, ""));
            name.eq_ignore_ascii_case(keyword).then_some(parameters)
        })
    }

    /// The largest message the server takes, in bytes, where it says (SIZE).
    pub fn size_limit(&self) -> Option<u64> {
        self.parameters("SIZE")?.trim().parse().ok().filter(|&limit| limit > 0)
    }

    /// The ways of signing in the server offers (`PLAIN`, `LOGIN`), as `AUTH` or the older
    /// `AUTH=` names them.
    fn mechanisms(&self) -> impl Iterator<Item = &str> {
        self.extensions.iter().flat_map(|line| {
            let parameters = match line.get(..5) {
                Some(head) if head.eq_ignore_ascii_case("AUTH ") || head.eq_ignore_ascii_case("AUTH=") => &line[5..],
                _ => "",
            };
            parameters.split_ascii_whitespace()
        })
    }

    /// Asks the server to make the connection private, and gives the connection back to be made
    /// so ([`Plain::secure`](ore_net::stream::Plain::secure)), and carried on with
    /// [`after_start_tls`](Self::after_start_tls).
    pub fn start_tls(mut self) -> Result<S, Error> {
        if !self.offers("STARTTLS") {
            return Err(Error::Unsupported("The server doesn’t offer to make the connection private.".to_owned()));
        }
        self.command("STARTTLS", &[220])?;
        // Anything already read came before privacy, and may be a stranger's.
        if !self.connection.buffer().is_empty() {
            return Err(Error::Garbled("The server said more than it should before going private.".to_owned()));
        }
        Ok(self.connection.into_inner())
    }

    /// Sends `line` and reads its reply, which must have one of the `expected` codes.
    pub(crate) fn command(&mut self, line: &str, expected: &[u16]) -> Result<Reply, Error> {
        self.write(format!("{line}\r\n").as_bytes())?;
        self.expect(expected)
    }

    /// Reads a reply, which must have one of the `expected` codes.
    pub(crate) fn expect(&mut self, expected: &[u16]) -> Result<Reply, Error> {
        let reply = reply::read(&mut self.connection)?;
        if expected.contains(&reply.code) { Ok(reply) } else { Err(Error::Refused(reply)) }
    }

    pub(crate) fn write(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let connection = self.connection.get_mut();
        connection.write_all(bytes).and_then(|()| connection.flush()).map_err(reply::broken)
    }
}

impl<S: Read + Write + Wait> Client<S> {
    /// Ends the conversation, politely: the server's answer, or its silence, changes nothing, so
    /// neither is waited for longer than [`QUIT_TIMEOUT`].
    pub fn quit(mut self) {
        self.connection().wait_up_to(Some(QUIT_TIMEOUT)).ok();
        self.command("QUIT", &[221]).ok();
    }
}

impl<S: Private> Client<S> {
    /// Signs in as `username` with `password`: AUTH PLAIN where the server offers it, AUTH LOGIN
    /// otherwise.
    pub fn sign_in(&mut self, username: &str, password: &str) -> Result<(), Error> {
        let offers = |wanted: &str| self.mechanisms().any(|mechanism| mechanism.eq_ignore_ascii_case(wanted));
        if offers("PLAIN") {
            let token = BASE64.encode(format!("\0{username}\0{password}"));
            self.command(&format!("AUTH PLAIN {token}"), &[235]).map(drop)
        } else if offers("LOGIN") {
            self.command("AUTH LOGIN", &[334])?;
            self.command(&BASE64.encode(username), &[334])?;
            self.command(&BASE64.encode(password), &[235]).map(drop)
        } else {
            Err(Error::Unsupported("The server doesn’t take a password to sign in with.".to_owned()))
        }
    }
}

#[cfg(test)]
mod tests;
