//! A connection in memory to a [`TestServer`](super::TestServer): what the client writes is read
//! as commands once whole, literals and all, and the server's answers wait to be read. While the
//! client waits (IDLE) with nothing to read, a read waits in vain up to its time limit, which passes at once.

use std::cell::Cell;
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ore_imap::Private;
use ore_net::stream::{self, Hang, Wait};

use super::{HangUp, State, TurnDown, commands, manner};
use crate::Timer;
use crate::quota::testing::Stopwatch;

/// The longest line of a command the server reads, its literals aside: what RFC 7162 §4 has every
/// server read, and many read no more than.
const LONGEST_LINE: usize = 8_192;

/// One connection, and the mailbox chosen on it.
pub(crate) struct Connection {
    state: Arc<Mutex<State>>,
    /// What the client sent that isn't a whole command yet.
    sent: Vec<u8>,
    answers: VecDeque<u8>,
    /// The mailbox chosen, with the UIDVALIDITY it was chosen under.
    pub(super) selected: Option<(String, u32)>,
    /// The tag of the IDLE the client waits under, while it does.
    pub(super) idling: Option<String>,
    /// Hung up, by the server or from another thread.
    closed: Arc<AtomicBool>,
    /// How long a read waits, and what it passes that time on.
    limit: Cell<Duration>,
    timer: Arc<Stopwatch>,
}

/// One part of a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Token {
    /// A word, with any `[…]` in it whole: `BODY.PEEK[HEADER.FIELDS (FROM)]<0.10>`.
    Atom(String),
    /// A quoted string or a literal.
    Text(Vec<u8>),
    List(Vec<Token>),
}

impl Token {
    /// The token as text: an atom's word or a string's bytes.
    pub(super) fn text(&self) -> String {
        match self {
            Self::Atom(word) => word.clone(),
            Self::Text(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            Self::List(_) => String::new(),
        }
    }
}

impl Connection {
    pub(super) fn new(state: Arc<Mutex<State>>, timer: Arc<Stopwatch>) -> Self {
        let capabilities = state.lock().unwrap_or_else(PoisonError::into_inner).capabilities.join(" ");
        let greeting = format!("* OK [CAPABILITY {capabilities}] Test server ready\r\n");
        let answers = greeting.into_bytes().into();
        let limit = Cell::new(stream::TIMEOUT);
        Self { state, sent: Vec::new(), answers, selected: None, idling: None, closed: Arc::default(), limit, timer }
    }

    /// Answers each whole command sent so far.
    fn answer(&mut self) {
        while !self.is_closed() {
            if let Some(tag) = &self.idling {
                // While the client waits, all it says is that it's done.
                let Some(done) = self.sent.strip_prefix(b"DONE\r\n") else { return };
                self.sent = done.to_vec();
                self.state.lock().unwrap_or_else(PoisonError::into_inner).commands.push("DONE".to_owned());
                self.answers.extend(format!("{tag} OK IDLE terminated\r\n").into_bytes());
                self.idling = None;
                continue;
            }
            let Some(Sent { tokens, length, longest_line }) = command(&self.sent, &mut self.answers) else { return };
            self.sent.drain(..length);
            let state = self.state.clone();
            let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
            let sent = written(tokens.get(1..).unwrap_or_default());
            state.commands.push(sent.clone());
            let hang_up = state.hang_up.take_if(|hang_up| hang_up.is_on(&sent));
            if hang_up == Some(HangUp::Next) {
                self.close();
                return;
            }
            let tag = || tokens.first().map(Token::text).unwrap_or_default();
            let turned_down = state.turn_down.take_if(|turn_down| sent.starts_with(turn_down.command));
            let answer = if longest_line > LONGEST_LINE {
                format!("{} BAD Command line too long\r\n", tag()).into_bytes()
            } else if let Some(TurnDown { said, .. }) = turned_down {
                self.turn_down(&tag(), said)
            } else {
                let answer = commands::answer(&mut state, self, &tokens);
                if state.speaks_freely && self.idling.is_none() {
                    manner::freely(&answer, &self.news(&state))
                } else {
                    answer
                }
            };
            if hang_up.is_some() {
                self.close();
                return;
            }
            self.answers.extend(answer);
        }
    }

    /// What the server may tell at any time, as after a change made elsewhere: how the first and the
    /// last message of the mailbox chosen are flagged, naming one of them by its number alone.
    fn news(&self, state: &State) -> Vec<String> {
        let chosen = self.selected.as_ref().and_then(|(name, _)| state.mailbox(name));
        let messages = || chosen.into_iter().flat_map(|mailbox| mailbox.shown().iter().enumerate());
        let first = messages()
            .next()
            .map(|(at, (_, message))| format!("* {} FETCH (FLAGS ({}))", at + 1, message.flags.join(" ")));
        let last = messages().last().map(|(at, (uid, message))| {
            format!("* {} FETCH (UID {uid} FLAGS ({}) MODSEQ ({}))", at + 1, message.flags.join(" "), message.modseq)
        });
        first.into_iter().chain(last).collect()
    }

    /// The answer that turns the command under `tag` down saying `said`, its last line the
    /// command's outcome: the connection let go of once it is read, when the server says goodbye.
    fn turn_down(&mut self, tag: &str, said: &[&str]) -> Vec<u8> {
        if said.iter().any(|line| line.starts_with("* BYE")) {
            self.close();
        }
        let (outcome, before) = said.split_last().expect("a command's outcome");
        let before: String = before.iter().map(|line| format!("{line}\r\n")).collect();
        format!("{before}{tag} {outcome}\r\n").into_bytes()
    }

    pub(super) fn close(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }
}

impl Read for Connection {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.answers.is_empty() && self.is_closed() {
            return Ok(0);
        }
        if self.answers.is_empty() && self.idling.is_some() {
            self.timer.wait(self.limit.get());
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.answers.read(buf)
    }
}

impl Write for Connection {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.is_closed() {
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
    fn wait_up_to(&self, limit: Option<Duration>) -> io::Result<()> {
        self.limit.set(limit.unwrap_or(stream::TIMEOUT));
        Ok(())
    }
}

impl Hang for Connection {
    fn hang_up_handle(&self) -> io::Result<stream::HangUp> {
        let closed = self.closed.clone();
        Ok(stream::HangUp::new(move || closed.store(true, Ordering::SeqCst)))
    }
}

/// A whole command the client sent.
struct Sent {
    tokens: Vec<Token>,
    /// How many bytes it took.
    length: usize,
    longest_line: usize,
}

/// The first whole command in `sent`; none while it isn't whole. A literal the client waits to be
/// told to send (`{n}`) is told to go ahead in `answers`.
fn command(sent: &[u8], answers: &mut VecDeque<u8>) -> Option<Sent> {
    let mut at = 0;
    let mut longest_line = 0;
    loop {
        let end = at + sent[at..].windows(2).position(|pair| pair == b"\r\n")?;
        let line = &sent[at..end];
        longest_line = longest_line.max(line.len());
        let Some(open) = line.iter().rposition(|&byte| byte == b'{').filter(|_| line.ends_with(b"}")) else {
            return Some(Sent { tokens: tokens(&sent[..end]), length: end + 2, longest_line });
        };
        let length = String::from_utf8_lossy(&line[open + 1..line.len() - 1]);
        let waits = !length.ends_with('+');
        let length: usize = length.trim_end_matches('+').parse().ok()?;
        if waits && sent.len() == end + 2 {
            answers.extend(b"+ Ready for the literal\r\n");
        }
        at = end + 2 + length;
        if sent.len() < at {
            return None;
        }
    }
}

/// Reads tokens from a whole command.
struct Tokens<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Tokens<'_> {
    fn all(&mut self) -> Vec<Token> {
        let mut tokens = Vec::new();
        while let Some(token) = self.next(false) {
            tokens.push(token);
        }
        tokens
    }

    /// The next token; none at the end, or at the `)` that closes a list when `in_list`.
    fn next(&mut self, in_list: bool) -> Option<Token> {
        while self.bytes.get(self.at) == Some(&b' ') {
            self.at += 1;
        }
        match *self.bytes.get(self.at)? {
            b')' if in_list => {
                self.at += 1;
                None
            }
            b'(' => {
                self.at += 1;
                let mut items = Vec::new();
                while let Some(item) = self.next(true) {
                    items.push(item);
                }
                Some(Token::List(items))
            }
            b'"' => Some(Token::Text(self.quoted())),
            b'{' => Some(Token::Text(self.literal())),
            _ => Some(Token::Atom(self.atom())),
        }
    }

    fn quoted(&mut self) -> Vec<u8> {
        self.at += 1;
        let mut text = Vec::new();
        while let Some(&byte) = self.bytes.get(self.at) {
            self.at += 1;
            match byte {
                b'"' => break,
                b'\\' => {
                    text.extend(self.bytes.get(self.at));
                    self.at += 1;
                }
                byte => text.push(byte),
            }
        }
        text
    }

    fn literal(&mut self) -> Vec<u8> {
        let close = self.at + self.bytes[self.at..].iter().position(|&byte| byte == b'}').unwrap_or(0);
        let length: usize =
            String::from_utf8_lossy(&self.bytes[self.at + 1..close]).trim_end_matches('+').parse().unwrap_or(0);
        let start = close + 3;
        self.at = start + length;
        self.bytes[start..self.at].to_vec()
    }

    fn atom(&mut self) -> String {
        let start = self.at;
        let mut depth = 0;
        while let Some(&byte) = self.bytes.get(self.at) {
            match byte {
                b'[' => depth += 1,
                b']' => depth -= 1,
                b' ' | b'(' | b')' if depth == 0 => break,
                _ => {}
            }
            self.at += 1;
        }
        String::from_utf8_lossy(&self.bytes[start..self.at]).into_owned()
    }
}

/// The tokens of `line`, a command or a response whole without its line end.
pub(super) fn tokens(line: &[u8]) -> Vec<Token> {
    Tokens { bytes: line, at: 0 }.all()
}

/// `tokens` written out again, for a test to read.
pub(super) fn written(tokens: &[Token]) -> String {
    let words: Vec<String> = tokens
        .iter()
        .map(|token| match token {
            Token::Atom(word) => word.clone(),
            Token::Text(bytes) => format!("\"{}\"", String::from_utf8_lossy(bytes)),
            Token::List(items) => format!("({})", written(items)),
        })
        .collect();
    words.join(" ")
}
