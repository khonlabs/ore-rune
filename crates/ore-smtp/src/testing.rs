//! A connection for tests: what the server says is scripted, and what the client sends is kept.

use std::io::{self, Read, Write};
use std::iter;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ore_net::stream::{Private, Wait};

use crate::Client;

/// A connection whose server says `script`, and keeps what the client sends and how long it waits.
pub(crate) struct Wire {
    script: io::Cursor<Vec<u8>>,
    sent: Vec<u8>,
    /// How many times the client had its say, and went on to wait for the server's.
    turns: usize,
    /// How long each wait asked for was to be, in turn.
    pub(crate) waits: Arc<Mutex<Vec<Option<Duration>>>>,
    /// Whether it refuses to wait any longer than it does.
    pub(crate) impatient: bool,
}

impl Wire {
    pub(crate) fn new(script: &str) -> Self {
        Self {
            script: io::Cursor::new(script.as_bytes().to_vec()),
            sent: Vec::new(),
            turns: 0,
            waits: Arc::default(),
            impatient: false,
        }
    }

    /// How many times the client had its say, and went on to wait for the server's.
    pub(crate) fn turns(&self) -> usize {
        self.turns
    }

    /// What the client sent, as text.
    pub(crate) fn sent(&self) -> String {
        String::from_utf8_lossy(&self.sent).into_owned()
    }
}

impl Read for Wire {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.script.read(buf)
    }
}

impl Write for Wire {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.sent.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.turns += 1;
        Ok(())
    }
}

impl Private for Wire {}

impl Wait for Wire {
    fn wait_up_to(&self, limit: Option<Duration>) -> io::Result<()> {
        if self.impatient {
            return Err(io::Error::other("no longer"));
        }
        self.waits.lock().unwrap().push(limit);
        Ok(())
    }
}

/// A client greeted by a server that offers `extensions` (a line each) and then says `script`.
pub(crate) fn client(extensions: &[&str], script: &str) -> Client<Wire> {
    let lines: Vec<&str> =
        iter::once("smtp.example.com greets [127.0.0.1]").chain(extensions.iter().copied()).collect();
    let mut wire = String::from("220 smtp.example.com ESMTP ready\r\n");
    for (index, line) in lines.iter().enumerate() {
        let more = if index + 1 < lines.len() { '-' } else { ' ' };
        wire.push_str(&format!("250{more}{line}\r\n"));
    }
    wire.push_str(script);
    match Client::greet(Wire::new(&wire)) {
        Ok(client) => client,
        Err(error) => panic!("the greeting is read: {error}"),
    }
}

/// What `client` sent after its EHLO.
pub(crate) fn sent(client: &Client<Wire>) -> String {
    let sent = client.connection().sent();
    sent.strip_prefix("EHLO [127.0.0.1]\r\n").map(str::to_owned).unwrap_or(sent)
}
