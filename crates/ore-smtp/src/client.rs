//! The client's side of a connection: the greeting and EHLO, making the connection private, and
//! signing in. Each command waits for its reply before the next goes.

use std::io::{self, BufReader, Read, Write};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use ore_net::stream::{Private, Wait};

use crate::Error;
use crate::reply::{self, Kind, Reply};

/// How the client names itself: an address literal, which RFC 5321 §4.1.4 lets a client without
/// a name of its own send. `localhost` would be a name that isn't the client's, which some servers
/// score as spam.
const HELLO: &str = "EHLO [127.0.0.1]";

/// The longest command line every server reads, its line break included (RFC 5321 §4.5.3.1.4).
const MAX_COMMAND: usize = 512;

/// How long what a server said before it stopped taking what it was sent may take to be read: it is
/// here already, or it never was said.
const LAST_WORDS_TIMEOUT: Duration = Duration::from_secs(3);

/// A conversation with a server over `S`.
pub struct Client<S: Read + Write + Wait> {
    pub(crate) connection: BufReader<S>,
    /// What the server offers, from its answer to EHLO: a keyword each, with its parameters.
    extensions: Vec<String>,
}

impl<S: Read + Write + Wait> Client<S> {
    /// Reads the server's greeting off `connection` and says hello, learning what it offers.
    pub fn greet(connection: S) -> Result<Self, Error> {
        let mut client = Self { connection: BufReader::new(connection), extensions: Vec::new() };
        client.expect(Kind::Done)?;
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
        let reply = self.command(HELLO, Kind::Done)?;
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
        self.command("STARTTLS", Kind::Done)?;
        // Anything already read came before privacy, and may be a stranger's.
        if !self.connection.buffer().is_empty() {
            return Err(Error::Garbled("The server said more than it should before going private.".to_owned()));
        }
        Ok(self.connection.into_inner())
    }

    /// Sends `line` and reads its reply, which must be of the `hoped` kind.
    pub(crate) fn command(&mut self, line: &str, hoped: Kind) -> Result<Reply, Error> {
        self.say(&format!("{line}\r\n"))?;
        self.expect(hoped)
    }

    /// Says `lines`, a command or several, each with its line break, whose replies are to be read.
    pub(crate) fn say(&mut self, lines: &str) -> Result<(), Error> {
        self.expect_nothing()?;
        self.write(lines.as_bytes()).map_err(|error| self.last_words(error))
    }

    /// Reads a reply, which must be of the `hoped` kind.
    pub(crate) fn expect(&mut self, hoped: Kind) -> Result<Reply, Error> {
        let reply = reply::read(&mut self.connection)?;
        if reply.kind() == hoped { Ok(reply) } else { Err(not_hoped(reply)) }
    }

    /// Makes sure the server has said nothing it wasn't asked: read as the answer to what is said
    /// next, it would have a message that never went taken for one that did.
    pub(crate) fn expect_nothing(&mut self) -> Result<(), Error> {
        if self.connection.buffer().is_empty() {
            return Ok(());
        }
        // A server that hangs up may say so before it is asked anything.
        reply::read(&mut self.connection).and_then(|reply| Err(not_hoped(reply)))
    }

    /// Why the server took no more of what it was sent, which failed with `error`: what it said
    /// before it stopped, where it did (`552 5.3.4 Message too big`).
    pub(crate) fn last_words(&mut self, error: io::Error) -> Error {
        self.connection().wait_up_to(Some(LAST_WORDS_TIMEOUT)).ok();
        match reply::read(&mut self.connection) {
            Ok(reply) if reply.is_refusal() => Error::Refused(reply),
            _ => reply::broken(error),
        }
    }

    pub(crate) fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let connection = self.connection.get_mut();
        connection.write_all(bytes)?;
        connection.flush()
    }

    /// Ends the conversation. The server's goodbye isn't waited for: it changes nothing, and
    /// whoever sent a message waits to hear that it went.
    pub fn quit(mut self) {
        self.write(b"QUIT\r\n").ok();
    }
}

/// What a reply of another kind than hoped for comes to.
pub(crate) fn not_hoped(reply: Reply) -> Error {
    if reply.is_refusal() {
        Error::Refused(reply)
    } else {
        Error::Garbled(format!("It said “{reply}” out of turn."))
    }
}

impl<S: Private + Wait> Client<S> {
    /// Signs in as `username` with `password`: AUTH PLAIN where the server offers it, AUTH LOGIN
    /// otherwise.
    pub fn sign_in(&mut self, username: &str, password: &str) -> Result<(), Error> {
        let offers = |wanted: &str| self.mechanisms().any(|mechanism| mechanism.eq_ignore_ascii_case(wanted));
        if offers("PLAIN") {
            let token = BASE64.encode(format!("\0{username}\0{password}"));
            let at_once = format!("AUTH PLAIN {token}");
            // Longer than a line the server reads, it goes once asked for (RFC 4954 §4).
            if at_once.len() + 2 <= MAX_COMMAND {
                return self.command(&at_once, Kind::Done).map(drop);
            }
            self.command("AUTH PLAIN", Kind::GoOn)?;
            self.command(&token, Kind::Done).map(drop)
        } else if offers("LOGIN") {
            self.command("AUTH LOGIN", Kind::GoOn)?;
            self.command(&BASE64.encode(username), Kind::GoOn)?;
            self.command(&BASE64.encode(password), Kind::Done).map(drop)
        } else {
            Err(Error::Unsupported("The server doesn’t take a password to sign in with.".to_owned()))
        }
    }
}

#[cfg(test)]
mod tests;
