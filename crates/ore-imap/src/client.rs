//! The client's side of a connection: one command at a time, each sent under a tag of its own
//! and read until the server gives its outcome, with the untagged data that came on the way.
//! Signing in and making the connection private are here too, since what follows each starts
//! the conversation over. Waiting for the server to say when mail comes is apart ([`idle`]).

mod idle;

use std::io::{BufReader, Read, Write};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use ore_net::stream::Private;

use crate::command::{Command, Piece};
use crate::response::{self, Code, Condition, Data, Response, State};
use crate::{Error, reader};

/// The largest literal sent before the server is ready for it, in bytes: what one that offers
/// LITERAL- takes. One that offers LITERAL+ would read a larger one to its end only to refuse it, or
/// close the connection instead of saying why (RFC 7888 §4).
const UNASKED: usize = 4096;

/// A conversation with a server over `S`.
pub struct Client<S: Read + Write> {
    connection: BufReader<S>,
    /// The last command's tag number.
    tag: u32,
    /// What the server offers, as it last said: none when it may have changed since.
    capabilities: Vec<String>,
}

/// What a command was answered, when it was done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Answer {
    /// The untagged data that came while it ran, in order.
    pub data: Vec<Data>,
    /// Its outcome, OK, and the code the server gave it.
    pub done: State,
}

impl Answer {
    /// The codes the server gave, those that came on the way first.
    pub(crate) fn codes(&self) -> impl Iterator<Item = &Code> {
        let on_the_way = self.data.iter().filter_map(|item| match item {
            Data::State(state) => state.code.as_ref(),
            _ => None,
        });
        on_the_way.chain(self.done.code.as_ref())
    }

    /// What the server said no to on the way, giving `code` for it, though the command was done.
    pub(crate) fn warned(&self, code: &Code) -> Option<&State> {
        self.data.iter().find_map(|item| match item {
            Data::State(state) if state.condition == Condition::No && state.code.as_ref() == Some(code) => Some(state),
            _ => None,
        })
    }
}

/// A command sent, whose outcome hasn't come.
pub(crate) struct Underway {
    tag: String,
    /// The untagged data that came so far, in order.
    data: Vec<Data>,
}

/// How far sending a command went.
pub(crate) enum Sent {
    /// All of it went: its outcome is to come.
    Whole(Underway),
    /// The server had its outcome before it was ready for the rest.
    Answered(Answer),
}

/// Where a command's wait ended.
enum Waited {
    /// The server is ready for the rest of the command.
    GoAhead,
    /// The server gave the command's outcome.
    Done(State),
}

impl<S: Read + Write> Client<S> {
    /// Reads the server's greeting off `connection`. A server that turns Ore away greets it with
    /// BYE; one that greets it signed in already (PREAUTH) isn't taken, since Ore signs in itself
    /// and such a greeting is how a connection's privacy is stripped.
    pub fn greet(connection: S) -> Result<Self, Error> {
        let mut client = Self::over(connection);
        match client.read()? {
            Response::Untagged(Data::State(state)) => match state.condition {
                Condition::Ok => {
                    client.learn_code(state.code.as_ref());
                    Ok(client)
                }
                Condition::Bye => Err(Error::LetGo(state)),
                Condition::Preauth => Err(Error::Unsupported(
                    "The server greeted Ore as signed in already, which it doesn’t trust.".to_owned(),
                )),
                Condition::No | Condition::Bad => Err(Error::Garbled(format!("The greeting was “{}”.", state.text))),
            },
            _ => Err(Error::Garbled("The server didn’t greet Ore first.".to_owned())),
        }
    }

    /// The client for `connection` once [`start_tls`](Self::start_tls) made it private: no
    /// greeting comes again, and what the server offers is asked anew.
    pub fn after_start_tls(connection: S) -> Self {
        Self::over(connection)
    }

    fn over(connection: S) -> Self {
        Self { connection: BufReader::new(connection), tag: 0, capabilities: Vec::new() }
    }

    /// The connection, to set how long it waits.
    pub fn connection(&self) -> &S {
        self.connection.get_ref()
    }

    /// Whether the server offers `capability` (`MOVE`, `AUTH=PLAIN`), as it said last: ask with
    /// [`capabilities`](Self::capabilities) first.
    pub fn offers(&self, capability: &str) -> bool {
        self.capabilities.iter().any(|offered| offered.eq_ignore_ascii_case(capability))
    }

    /// What the server offers, asked when it hasn't said since it could last have changed.
    pub fn capabilities(&mut self) -> Result<&[String], Error> {
        if self.capabilities.is_empty() {
            self.run(&Command::new("CAPABILITY"))?;
        }
        Ok(&self.capabilities)
    }

    /// Tells a server that takes it which program this is (ID, RFC 2971): `name`, in `version`. What
    /// it answers changes nothing, a no included.
    pub fn identify(&mut self, name: &str, version: &str) -> Result<(), Error> {
        if !self.offers("ID") {
            return Ok(());
        }
        let fields = format!("(\"name\" \"{name}\" \"version\" \"{version}\" \"vendor\" \"{name}\")");
        match self.run(&Command::new("ID").arg(&fields)) {
            Ok(_) | Err(Error::Refused(_) | Error::Rejected(_)) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Asks the server to make the connection private, and gives the connection back to be made
    /// so ([`Plain::secure`](ore_net::stream::Plain::secure)), and carried on with
    /// [`after_start_tls`](Self::after_start_tls).
    pub fn start_tls(mut self) -> Result<S, Error> {
        self.capabilities()?;
        if !self.offers("STARTTLS") {
            return Err(Error::Unsupported("The server doesn’t offer to make the connection private.".to_owned()));
        }
        self.run(&Command::new("STARTTLS"))?;
        // Anything already read came before privacy, and may be a stranger's.
        if !self.connection.buffer().is_empty() {
            return Err(Error::Garbled("The server said more than it should before going private.".to_owned()));
        }
        Ok(self.connection.into_inner())
    }

    /// Ends the conversation, politely: the server's answer, or its silence, changes nothing.
    pub fn log_out(mut self) {
        self.run(&Command::new("LOGOUT")).ok();
    }

    /// Asks the server what's new, which it says as untagged data: and whether it's still there.
    pub fn noop(&mut self) -> Result<Vec<Data>, Error> {
        self.run(&Command::new("NOOP")).map(|answer| answer.data)
    }

    /// Sends `command` and reads until its outcome: the data that came with it, when it was done.
    pub(crate) fn run(&mut self, command: &Command<'_>) -> Result<Answer, Error> {
        match self.send(command)? {
            Sent::Whole(underway) => self.outcome(underway),
            Sent::Answered(answer) => Ok(answer),
        }
    }

    /// Runs `extended`, which asks more than `plain` does by an extension the server offers, or `plain`
    /// where there is none, or where the server doesn't understand what it offers: no mailbox could be read
    /// otherwise.
    pub(crate) fn run_extended(&mut self, extended: Option<Command<'_>>, plain: &Command<'_>) -> Result<Answer, Error> {
        match extended.map(|extended| self.run(&extended)) {
            None | Some(Err(Error::Rejected(_))) => self.run(plain),
            Some(answer) => answer,
        }
    }

    /// Sends `command`, each part of it once the server is ready for it.
    pub(crate) fn send(&mut self, command: &Command<'_>) -> Result<Sent, Error> {
        let mut underway = Underway { tag: self.next_tag(), data: Vec::new() };
        let mut line = format!("{} ", underway.tag).into_bytes();
        for piece in command.pieces() {
            let (bytes, unasked) = match piece {
                Piece::Text(text) => {
                    line.extend_from_slice(text);
                    continue;
                }
                Piece::Literal(bytes) => {
                    let unasked = self.takes_unasked(bytes.len());
                    let plus = if unasked { "+" } else { "" };
                    line.extend_from_slice(format!("{{{}{plus}}}", bytes.len()).as_bytes());
                    (bytes.as_ref(), unasked)
                }
                Piece::Continuation(reply) => (reply.as_slice(), false),
            };
            line.extend_from_slice(b"\r\n");
            self.write(&line)?;
            line.clear();
            if !unasked && let Waited::Done(done) = self.wait(&underway.tag, &mut underway.data)? {
                return self.finish(done, underway.data).map(Sent::Answered);
            }
            self.write(bytes)?;
        }
        line.extend_from_slice(b"\r\n");
        self.write(&line)?;
        Ok(Sent::Whole(underway))
    }

    /// Reads until the outcome of the command under way, sent whole.
    pub(crate) fn outcome(&mut self, mut underway: Underway) -> Result<Answer, Error> {
        match self.wait(&underway.tag, &mut underway.data)? {
            Waited::Done(done) => self.finish(done, underway.data),
            Waited::GoAhead => Err(Error::Garbled("The server asked for more than the command held.".to_owned())),
        }
    }

    /// The tag of the command about to be sent.
    fn next_tag(&mut self) -> String {
        self.tag = self.tag.wrapping_add(1);
        format!("a{}", self.tag)
    }

    /// Whether a literal of `size` bytes goes without waiting for the server to be ready.
    fn takes_unasked(&self, size: usize) -> bool {
        size <= UNASKED && (self.offers("LITERAL+") || self.offers("LITERAL-"))
    }

    /// Reads until the server is ready for more of the command under `tag` or gives its outcome,
    /// gathering untagged data into `data`.
    fn wait(&mut self, tag: &str, data: &mut Vec<Data>) -> Result<Waited, Error> {
        loop {
            let response = match self.read() {
                Ok(response) => response,
                Err(Error::Closed(why)) => return Err(said_bye(data).map_or(Error::Closed(why), Error::LetGo)),
                Err(error) => return Err(error),
            };
            match response {
                Response::Untagged(item) => {
                    self.learn(&item);
                    data.push(item);
                }
                Response::Continue(_) => return Ok(Waited::GoAhead),
                Response::Tagged { tag: answered, state } if answered == tag => return Ok(Waited::Done(state)),
                Response::Tagged { tag: answered, .. } => {
                    return Err(Error::Garbled(format!("The server answered “{answered}”, which Ore never sent.")));
                }
            }
        }
    }

    /// What a command came to whose outcome is `done`, after `data`. A server that said goodbye on
    /// the way refused the command because it lets the connection go, unless it says that it turned
    /// down who signs in.
    fn finish(&mut self, done: State, data: Vec<Data>) -> Result<Answer, Error> {
        self.learn_code(done.code.as_ref());
        match done.condition {
            Condition::Ok => Ok(Answer { data, done }),
            Condition::No | Condition::Bad
                if done.code != Some(Code::SignInRefused)
                    && let Some(bye) = said_bye(&data) =>
            {
                Err(Error::LetGo(bye))
            }
            Condition::No => Err(Error::Refused(done)),
            Condition::Bad => Err(Error::Rejected(done)),
            Condition::Bye | Condition::Preauth => {
                Err(Error::Garbled(format!("A command’s outcome was “{}”.", done.text)))
            }
        }
    }

    /// Keeps what the server says it offers.
    fn learn(&mut self, data: &Data) {
        match data {
            Data::Capability(capabilities) => self.capabilities.clone_from(capabilities),
            Data::State(state) => self.learn_code(state.code.as_ref()),
            _ => {}
        }
    }

    fn learn_code(&mut self, code: Option<&Code>) {
        if let Some(Code::Capability(capabilities)) = code {
            self.capabilities.clone_from(capabilities);
        }
    }

    fn read(&mut self) -> Result<Response, Error> {
        response::parse(reader::read_response(&mut self.connection)?)
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let connection = self.connection.get_mut();
        connection.write_all(bytes).and_then(|()| connection.flush()).map_err(reader::broken)
    }
}

impl<S: Private> Client<S> {
    /// Signs in as `username` with `password`: AUTHENTICATE PLAIN where the server offers it,
    /// LOGIN otherwise. What the server offers is asked again afterwards, whatever it said of it
    /// as it let Ore in: that may be what it offers anyone.
    pub fn sign_in(&mut self, username: &str, password: &str) -> Result<(), Error> {
        self.capabilities()?;
        let command = if self.offers("AUTH=PLAIN") {
            let token = BASE64.encode(format!("\0{username}\0{password}"));
            if self.offers("SASL-IR") {
                Command::new("AUTHENTICATE PLAIN").arg(&token)
            } else {
                Command::new("AUTHENTICATE PLAIN").continuation(token.as_bytes())
            }
        } else if self.offers("LOGINDISABLED") {
            return Err(Error::Unsupported("The server doesn’t take a password to sign in with.".to_owned()));
        } else {
            Command::new("LOGIN").string(username.as_bytes()).string(password.as_bytes())
        };
        self.run(&command)?;
        self.capabilities.clear();
        Ok(())
    }
}

/// The goodbye among `data`, if the server said one.
fn said_bye(data: &[Data]) -> Option<State> {
    data.iter().find_map(|item| match item {
        Data::State(state) if state.condition == Condition::Bye => Some(state.clone()),
        _ => None,
    })
}

#[cfg(test)]
mod tests;
