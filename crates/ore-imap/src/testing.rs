//! A connection for tests: what the server says is scripted, and what the client sends is kept.

use std::io::{self, Read, Write};

use ore_net::stream::Private;

use crate::Client;

/// A connection whose server says `script`, and keeps what the client sends.
pub(crate) struct Wire {
    script: io::Cursor<Vec<u8>>,
    sent: Vec<u8>,
}

impl Wire {
    pub(crate) fn new(script: &str) -> Self {
        Self::of_bytes(script.as_bytes())
    }

    pub(crate) fn of_bytes(script: &[u8]) -> Self {
        Self { script: io::Cursor::new(script.to_vec()), sent: Vec::new() }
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
        Ok(())
    }
}

impl Private for Wire {}

/// A client greeted by a server that then says `script`, and offers `capabilities`.
pub(crate) fn client(capabilities: &str, script: &str) -> Client<Wire> {
    let wire = Wire::new(&format!("* OK [CAPABILITY IMAP4rev1 {capabilities}] ready\r\n{script}"));
    match Client::greet(wire) {
        Ok(client) => client,
        Err(error) => panic!("the greeting is read: {error}"),
    }
}

/// What `client` sent.
pub(crate) fn sent(client: &Client<Wire>) -> String {
    client.connection().sent()
}
