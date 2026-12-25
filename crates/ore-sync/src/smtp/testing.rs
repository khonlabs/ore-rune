//! An SMTP server in memory, for the transport's tests: it takes mail as a submission server does,
//! over a connection in memory, from the same client a real server's connection gets. What it
//! took is kept to look at, and a test can have it answer a step otherwise, once.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use ore_core::ServerError;
use ore_smtp::{Client, Private, Wait};

use super::{Submission, sign_in};
use crate::Credentials;
use crate::in_step::{Flaky, Fuse};

pub(crate) const USERNAME: &str = "me@example.com";

/// A server in memory. Each handle is the same server.
#[derive(Clone)]
pub(crate) struct TestSmtp {
    state: Arc<Mutex<State>>,
}

/// A message the server took: its envelope and its bytes, the dots DATA gave them taken off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Taken {
    pub from: String,
    pub recipients: Vec<String>,
    pub message: Vec<u8>,
}

struct State {
    /// Who signs in, and with what.
    username: String,
    password: String,
    /// What a step answers in place of going on, once: by the command (`AUTH`, `MAIL`, `RCPT`,
    /// `DATA`, `.` for the line that ends the message, or nothing for the greeting), its reply line.
    instead: Vec<(&'static str, String)>,
    /// The connection hangs up once it took a whole message, unanswered.
    hang_up_after_message: bool,
    taken: Vec<Taken>,
    /// Every command sent, a line each; the message itself left out.
    commands: Vec<String>,
    connections: usize,
}

impl TestSmtp {
    /// A server that takes mail from [`USERNAME`] signed in with `password`.
    pub(crate) fn new(password: &str) -> Self {
        let state = State {
            username: USERNAME.to_owned(),
            password: password.to_owned(),
            instead: Vec::new(),
            hang_up_after_message: false,
            taken: Vec::new(),
            commands: Vec::new(),
            connections: 0,
        };
        Self { state: Arc::new(Mutex::new(state)) }
    }

    /// What reaches it, signing in with what `credentials` keep.
    pub(crate) fn submission(&self, credentials: Credentials) -> TestSubmission {
        self.submission_as(USERNAME, credentials)
    }

    /// What reaches it, signing in as `username` with what `credentials` keep.
    pub(crate) fn submission_as(&self, username: &str, credentials: Credentials) -> TestSubmission {
        TestSubmission { server: self.clone(), username: username.to_owned(), credentials }
    }

    /// What reaches it over connections that break as `fuse` says.
    pub(crate) fn flaky_submission(&self, credentials: Credentials, fuse: &Fuse) -> FlakySubmission {
        FlakySubmission { reaches: self.submission(credentials), fuse: fuse.clone() }
    }

    /// Signs in no one but `username` from now on.
    pub(crate) fn take_username(&self, username: &str) {
        self.lock().username = username.to_owned();
    }

    /// Has the next `command` answered `reply` (`550 5.1.1 No such user`), once.
    pub(crate) fn answer(&self, command: &'static str, reply: &str) {
        self.lock().instead.push((command, reply.to_owned()));
    }

    /// Has the next connection hang up once it took a whole message, before it answers.
    pub(crate) fn hang_up_after_message(&self) {
        self.lock().hang_up_after_message = true;
    }

    /// What it took, oldest first.
    pub(crate) fn taken(&self) -> Vec<Taken> {
        self.lock().taken.clone()
    }

    pub(crate) fn commands(&self) -> Vec<String> {
        self.lock().commands.clone()
    }

    pub(crate) fn connections(&self) -> usize {
        self.lock().connections
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// How a test transport reaches a [`TestSmtp`]: a connection in memory, signed in as a real one
/// is.
pub(crate) struct TestSubmission {
    server: TestSmtp,
    username: String,
    credentials: Credentials,
}

impl Submission for TestSubmission {
    type Connection = Connection;

    fn dial(&mut self) -> Result<Client<Connection>, ServerError> {
        let password = self.credentials.password()?;
        let connection = Connection::new(self.server.state.clone());
        let client = Client::greet(connection).map_err(super::unserved)?;
        sign_in(client, &self.username, &password)
    }
}

/// How a test transport reaches a [`TestSmtp`] over a connection that may break.
pub(crate) struct FlakySubmission {
    reaches: TestSubmission,
    fuse: Fuse,
}

impl Submission for FlakySubmission {
    type Connection = Flaky<Connection>;

    fn dial(&mut self) -> Result<Client<Self::Connection>, ServerError> {
        let password = self.reaches.credentials.password()?;
        let connection = Flaky::new(Connection::new(self.reaches.server.state.clone()), &self.fuse);
        let client = Client::greet(connection).map_err(super::unserved)?;
        sign_in(client, &self.reaches.username, &password)
    }
}

/// One connection: what the client sent that isn't a whole line yet, the transaction under way,
/// and the answers waiting to be read.
pub(crate) struct Connection {
    state: Arc<Mutex<State>>,
    sent: Vec<u8>,
    answers: VecDeque<u8>,
    from: Option<String>,
    recipients: Vec<String>,
    /// The message being sent, while DATA is under way.
    message: Option<Vec<u8>>,
    closed: bool,
}

impl Connection {
    fn new(state: Arc<Mutex<State>>) -> Self {
        let greeting = {
            let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
            state.connections += 1;
            take_instead(&mut state, "").unwrap_or_else(|| "220 smtp.example.com ESMTP ready\r\n".to_owned())
        };
        Self {
            state,
            sent: Vec::new(),
            answers: greeting.into_bytes().into(),
            from: None,
            recipients: Vec::new(),
            message: None,
            closed: false,
        }
    }

    /// Answers each whole line sent so far.
    fn answer(&mut self) {
        while !self.closed {
            let Some(end) = self.sent.windows(2).position(|pair| pair == b"\r\n") else { return };
            let line: Vec<u8> = self.sent.drain(..end + 2).take(end).collect();
            let answer = if self.message.is_some() {
                self.message_line(&line)
            } else {
                self.command(&String::from_utf8_lossy(&line))
            };
            // It says that it goes, and goes (RFC 5321 §3.8).
            self.closed |= answer.starts_with("421");
            self.answers.extend(answer.into_bytes());
        }
    }

    /// One line of the message: the reply once its `.` line ends it, nothing before.
    fn message_line(&mut self, line: &[u8]) -> String {
        let Some(message) = &mut self.message else { return String::new() };
        if line != b"." {
            message.extend_from_slice(line.strip_prefix(b".").unwrap_or(line));
            message.extend_from_slice(b"\r\n");
            return String::new();
        }
        let message = self.message.take().unwrap_or_default();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(reply) = take_instead(&mut state, ".") {
            return reply;
        }
        let from = self.from.take().unwrap_or_default();
        state.taken.push(Taken { from, recipients: std::mem::take(&mut self.recipients), message });
        if std::mem::take(&mut state.hang_up_after_message) {
            self.closed = true;
            return String::new();
        }
        "250 2.0.0 Queued\r\n".to_owned()
    }

    fn command(&mut self, line: &str) -> String {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.commands.push(line.to_owned());
        let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
        let verb = verb.to_ascii_uppercase();
        if let Some(reply) = take_instead(&mut state, &verb) {
            return reply;
        }
        match verb.as_str() {
            "EHLO" => {
                "250-smtp.example.com\r\n250-PIPELINING\r\n250-AUTH PLAIN LOGIN\r\n250-SIZE 10000000\r\n250 8BITMIME\r\n".to_owned()
            }
            "AUTH" => {
                let expected = BASE64.encode(format!("\0{}\0{}", state.username, state.password));
                if rest.strip_prefix("PLAIN ") == Some(expected.as_str()) {
                    "235 2.7.0 Signed in\r\n".to_owned()
                } else {
                    "535 5.7.8 Wrong username or password\r\n".to_owned()
                }
            }
            "MAIL" => {
                self.from = path(rest, "FROM:");
                "250 2.1.0 OK\r\n".to_owned()
            }
            "RCPT" => {
                self.recipients.extend(path(rest, "TO:"));
                "250 2.1.5 OK\r\n".to_owned()
            }
            "DATA" => {
                self.message = Some(Vec::new());
                "354 Go on\r\n".to_owned()
            }
            "QUIT" => {
                self.closed = true;
                "221 2.0.0 Bye\r\n".to_owned()
            }
            _ => "502 5.5.1 Unknown command\r\n".to_owned(),
        }
    }
}

/// The reply a test set for `command` in place of going on, once.
fn take_instead(state: &mut State, command: &str) -> Option<String> {
    let index = state.instead.iter().position(|(instead, _)| *instead == command)?;
    Some(format!("{}\r\n", state.instead.remove(index).1))
}

/// The path between `<` and `>` after `keyword` (`FROM:<me@example.com> SIZE=12`).
fn path(rest: &str, keyword: &str) -> Option<String> {
    let rest = rest.strip_prefix(keyword)?.strip_prefix('<')?;
    Some(rest[..rest.find('>')?].to_owned())
}

impl Read for Connection {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.answers.read(buf)
    }
}

impl Write for Connection {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.closed {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "the server hung up"));
        }
        self.sent.extend_from_slice(buf);
        self.answer();
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Private for Connection {}

impl Wait for Connection {
    fn wait_up_to(&self, _: Option<Duration>) -> io::Result<()> {
        Ok(())
    }
}
