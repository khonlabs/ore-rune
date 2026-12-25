//! A connection for tests: what the server says is scripted, and what the client sends is kept.

use std::io::{self, Read, Write};
use std::iter;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ore_net::stream::{Private, Wait};

use crate::Client;

/// A connection whose server says `script`, and keeps what the client sends and how long it waits.
pub(crate) struct Wire {
    script: io::Cursor<Vec<u8>>,
    /// What the client sent, to look at once the connection is gone too.
    pub(crate) sent: Arc<Mutex<Vec<u8>>>,
    /// How many times the client had its say, and went on to wait for the server's.
    pub(crate) turns: Arc<AtomicUsize>,
    /// How long each wait asked for was to be, in turn.
    pub(crate) waits: Arc<Mutex<Vec<Option<Duration>>>>,
    /// Whether it refuses to wait any longer than it does.
    pub(crate) impatient: bool,
    /// Where it stops taking what is sent, if it does.
    pub(crate) stall: Option<Stall>,
    /// How the line starts that comes with all the server says after it, at once: each comes on its
    /// own otherwise.
    pub(crate) at_once: Option<&'static [u8]>,
}

/// Where a connection stops taking what is sent: once it took everything up to `at`, and for
/// `writes` writes.
#[derive(Clone, Copy)]
pub(crate) struct Stall {
    pub at: &'static [u8],
    pub writes: usize,
}

impl Wire {
    pub(crate) fn new(script: &str) -> Self {
        Self {
            script: io::Cursor::new(script.as_bytes().to_vec()),
            sent: Arc::default(),
            turns: Arc::default(),
            waits: Arc::default(),
            impatient: false,
            stall: None,
            at_once: None,
        }
    }

    /// What the client sent, as text.
    pub(crate) fn sent(&self) -> String {
        String::from_utf8_lossy(&self.sent.lock().unwrap()).into_owned()
    }
}

impl Read for Wire {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let rest = &self.script.get_ref()[self.script.position() as usize..];
        let line = rest.iter().position(|&byte| byte == b'\n').map_or(rest.len(), |end| end + 1);
        let at_once = self.at_once.is_some_and(|start| rest.starts_with(start));
        let most = if at_once { buf.len() } else { line.min(buf.len()) };
        self.script.read(&mut buf[..most])
    }
}

impl Write for Wire {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut sent = self.sent.lock().unwrap();
        if let Some(Stall { at, writes: writes @ 1.. }) = &mut self.stall
            && sent.ends_with(at)
        {
            *writes -= 1;
            return Err(io::ErrorKind::WouldBlock.into());
        }
        sent.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.turns.fetch_add(1, Ordering::Relaxed);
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
    after_hello(&client.connection().sent())
}

/// `sent`, all a client sent, after its EHLO.
pub(crate) fn after_hello(sent: &str) -> String {
    sent.strip_prefix("EHLO [127.0.0.1]\r\n").unwrap_or(sent).to_owned()
}
