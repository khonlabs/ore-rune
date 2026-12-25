//! Connections to mail servers (IMAP, SMTP): a TCP connection, made private with TLS before
//! anything that matters is said. A [`Plain`] connection is what a server greets on before it is
//! asked to start TLS (STARTTLS); a [`Secure`] one is private, its server's certificate checked
//! the way the system checks a browser's. Only a [`Secure`] connection is [`Private`], and only a
//! private connection is handed a password: the protocols ask for one by that trait.
//!
//! Each read gives up after [`TIMEOUT`] of silence, unless the protocol waits longer on purpose
//! ([`Wait`]), and each write after [`SEND_TIMEOUT`]; connecting gives up after [`CONNECT_TIMEOUT`]
//! on each of the server's addresses, and doesn't wait that long to try the next ([`HEAD_START`]). A
//! connection that waits long can be hung up from another thread ([`Hang`]), which ends the wait at
//! once. While one is quiet the system asks now and then whether its server is still there
//! ([`KEEPALIVE`]): a router along the way may forget a quiet connection, and neither side is told.

use std::fmt;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, OnceLock, mpsc};
use std::thread;
use std::time::Duration;

use rustls::crypto::{self, CryptoProvider};
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, StreamOwned};
use rustls_platform_verifier::BuilderVerifierExt;
use socket2::{SockRef, TcpKeepalive};

/// The longest a connection waits for its server to answer.
pub const TIMEOUT: Duration = Duration::from_secs(60);

/// The longest a server goes without taking any of what is sent: a large message over a slow line
/// stands still for a minute and more while the system sends on what it already holds of it, and
/// RFC 5321 §4.5.3.2.5 has a mail server given three.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(180);

/// The longest a server handed a message whole takes to answer: it may check it for spam and viruses
/// first (RFC 5321 §4.5.3.2.6), or write tens of megabytes to disk.
pub const MESSAGE_TIMEOUT: Duration = Duration::from_secs(600);

/// The longest connecting to one of a server's addresses takes.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// How long one of a server's addresses is given to answer before the next is tried beside it (the
/// Connection Attempt Delay of RFC 8305 §5).
const HEAD_START: Duration = Duration::from_millis(250);

/// How the system keeps a quiet connection: it asks the server for a sign of life after a minute
/// without a word, and every ten seconds from then on; four times unanswered, the connection is
/// broken, and what waits on it or uses it next finds out at once. A minute is well inside the time
/// routers remember a quiet connection for, so asking keeps it open too.
const KEEPALIVE: TcpKeepalive =
    TcpKeepalive::new().with_time(Duration::from_secs(60)).with_interval(Duration::from_secs(10)).with_retries(4);

/// A connection that keeps what is said on it between Ore and its server: what may carry a
/// password, or mail. [`Secure`] is one; tests stand in their own.
pub trait Private: Read + Write {}

/// A connection that can be told to wait longer for its server to answer.
pub trait Wait {
    /// Waits up to `limit` for each read from now on, as a server told to say when mail comes
    /// (IMAP IDLE) stays quiet for long, or one handed a whole message is let think about it
    /// ([`MESSAGE_TIMEOUT`]); [`TIMEOUT`] again with `None`.
    fn wait_up_to(&self, limit: Option<Duration>) -> io::Result<()>;
}

/// A connection another thread can end at once: one held open for the server to say when mail
/// comes (IMAP IDLE) is let go without waiting for the server to speak.
pub trait Hang {
    /// What hangs this connection up from another thread.
    fn hang_up_handle(&self) -> io::Result<HangUp>;
}

/// What ends a connection from another thread: a read or write waiting on it fails at once, and
/// any after it.
pub struct HangUp(Box<dyn Fn() + Send + Sync>);

impl HangUp {
    /// What does `hang_up` to end a connection: for a connection that isn't TCP, as tests have.
    pub fn new(hang_up: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Box::new(hang_up))
    }

    /// The handle that shuts `tcp` down, both ways.
    fn of(tcp: &TcpStream) -> io::Result<Self> {
        let tcp = tcp.try_clone()?;
        // Shutting down a connection already shut, or broken, changes nothing.
        Ok(Self::new(move || tcp.shutdown(Shutdown::Both).unwrap_or_default()))
    }

    /// Ends the connection. Ending one that has ended changes nothing.
    pub fn hang_up(&self) {
        (self.0)();
    }
}

impl fmt::Debug for HangUp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HangUp")
    }
}

/// A TCP connection to a server, before TLS: what it greets on and offers STARTTLS on.
#[derive(Debug)]
pub struct Plain {
    tcp: TcpStream,
    host: String,
}

/// A connection made private with TLS, its server's certificate checked for its name.
pub struct Secure {
    tls: StreamOwned<ClientConnection, TcpStream>,
}

/// Why a connection couldn't be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectError {
    /// No such server, or none answered: the name didn't resolve, the connection was refused or
    /// timed out, or it broke. Says why.
    Unreachable(String),
    /// The server's certificate isn't one the system trusts for its name, or it couldn't agree on
    /// a private connection: anyone along the way might be listening. Says why.
    Untrusted(String),
}

/// Connects to `host` on `port`, at the first of its addresses that answers.
pub fn connect(host: &str, port: u16) -> Result<Plain, ConnectError> {
    let unreachable = |error: io::Error| ConnectError::Unreachable(error.to_string());
    let addresses: Vec<SocketAddr> = (host, port).to_socket_addrs().map_err(unreachable)?.collect();
    let tcp = match first_to_answer(addresses) {
        Some(answered) => answered.map_err(unreachable)?,
        None => return Err(ConnectError::Unreachable(format!("{host} has no address"))),
    };
    tcp.set_read_timeout(Some(TIMEOUT)).map_err(unreachable)?;
    tcp.set_write_timeout(Some(SEND_TIMEOUT)).map_err(unreachable)?;
    tcp.set_nodelay(true).map_err(unreachable)?;
    // A system that won't ask leaves the connection as good as it was.
    SockRef::from(&tcp).set_tcp_keepalive(&KEEPALIVE).unwrap_or(());
    Ok(Plain { tcp, host: host.to_owned() })
}

/// A connection to the first of `addresses` to take one, or why the last to fail didn't; none when
/// there are none. They are tried in the order the system prefers them, each once the one before
/// has failed or had its [`HEAD_START`]: one that nothing answers at (a server's IPv6 address, on a
/// network that only seems to have IPv6) holds up the rest no longer.
fn first_to_answer(addresses: Vec<SocketAddr>) -> Option<io::Result<TcpStream>> {
    let (tell, heard) = mpsc::channel();
    let mut untried = addresses.into_iter();
    let mut trying = 0;
    let mut failed = None;
    loop {
        if let Some(address) = untried.next() {
            let tell = tell.clone();
            // Nobody hears one that answers after another did, and its connection is dropped.
            thread::spawn(move || tell.send(TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)).ok());
            trying += 1;
        } else if trying == 0 {
            return failed.map(Err);
        }
        let said = if untried.len() > 0 { heard.recv_timeout(HEAD_START).ok() } else { heard.recv().ok() };
        match said {
            Some(Ok(tcp)) => return Some(Ok(tcp)),
            Some(Err(error)) => {
                failed = Some(error);
                trying -= 1;
            }
            None => {}
        }
    }
}

/// Connects to `host` on `port` and makes the connection private at once (implicit TLS, as IMAP
/// on 993 and SMTP on 465).
pub fn connect_secure(host: &str, port: u16) -> Result<Secure, ConnectError> {
    connect(host, port)?.secure()
}

impl Plain {
    /// Makes this connection private: the TLS handshake happens now, so a certificate the system
    /// doesn't trust is turned away here, before a word more is said. Each step of it waits as
    /// long as a read does: a server that stops partway is let go then, unreachable.
    pub fn secure(self) -> Result<Secure, ConnectError> {
        let name = ServerName::try_from(self.host.clone())
            .map_err(|_| ConnectError::Untrusted(format!("“{}” isn’t a server’s name.", self.host)))?;
        let config = config().map_err(|error| ConnectError::Untrusted(error.to_string()))?;
        let connection =
            ClientConnection::new(config, name).map_err(|error| ConnectError::Untrusted(error.to_string()))?;
        let mut tls = StreamOwned::new(connection, self.tcp);
        while tls.conn.is_handshaking() {
            tls.conn.complete_io(&mut tls.sock).map_err(handshake)?;
        }
        Ok(Secure { tls })
    }
}

impl Private for Secure {}

impl Wait for Plain {
    fn wait_up_to(&self, limit: Option<Duration>) -> io::Result<()> {
        self.tcp.set_read_timeout(Some(limit.unwrap_or(TIMEOUT)))
    }
}

impl Wait for Secure {
    fn wait_up_to(&self, limit: Option<Duration>) -> io::Result<()> {
        self.tls.sock.set_read_timeout(Some(limit.unwrap_or(TIMEOUT)))
    }
}

impl Hang for Plain {
    fn hang_up_handle(&self) -> io::Result<HangUp> {
        HangUp::of(&self.tcp)
    }
}

impl Hang for Secure {
    fn hang_up_handle(&self) -> io::Result<HangUp> {
        HangUp::of(&self.tls.sock)
    }
}

/// Why a connection that was made broke, or went quiet, in a sentence.
pub fn broke(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => "The server took too long to answer.".to_owned(),
        io::ErrorKind::UnexpectedEof => "The server closed the connection mid-answer.".to_owned(),
        _ => format!("The connection to the server broke: {error}"),
    }
}

/// Why a message of `size` bytes never went to a server that takes at most `limit`, in a sentence.
pub fn too_large(size: u64, limit: u64) -> String {
    let (size, limit) = (megabytes(size), megabytes(limit));
    if size == limit {
        return format!("The message is a little larger than the {limit} the server takes.");
    }
    format!("The message is {size}, more than the {limit} the server takes.")
}

/// `bytes` in megabytes, one decimal under ten: `2.5 MB`, `25 MB`.
fn megabytes(bytes: u64) -> String {
    let tenths = (bytes + 50_000) / 100_000;
    if tenths < 100 { format!("{}.{} MB", tenths / 10, tenths % 10) } else { format!("{} MB", (tenths + 5) / 10) }
}

impl Read for Plain {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.tcp.read(buf)
    }
}

impl Write for Plain {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.tcp.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

impl Read for Secure {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.tls.read(buf) {
            // Nothing is read there while what was sent is held up, and once the server has hung up
            // it is for good: what it said first, such as why, is read past that.
            Err(error) if self.tls.conn.wants_write() => self.read_alone(buf).map_err(|_| error),
            read => read,
        }
    }
}

impl Secure {
    /// Reads what the server says without sending what waits to be sent.
    fn read_alone(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let StreamOwned { conn, sock } = &mut self.tls;
        loop {
            match conn.reader().read(buf) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                read => return read,
            }
            conn.read_tls(sock)?;
            conn.process_new_packets().map_err(io::Error::other)?;
        }
    }
}

impl Write for Secure {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.tls.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tls.flush()
    }
}

impl fmt::Debug for Secure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Secure").field("peer", &self.tls.sock.peer_addr().ok()).finish_non_exhaustive()
    }
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(why) => write!(f, "The server couldn’t be reached: {why}"),
            Self::Untrusted(why) => write!(f, "The connection to the server couldn’t be made private: {why}"),
        }
    }
}

impl std::error::Error for ConnectError {}

/// Why a TLS handshake failed: a certificate or protocol the system won't trust, or the
/// connection breaking under it, or going quiet partway, as a server that never finishes it does.
fn handshake(error: io::Error) -> ConnectError {
    let tls = error.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>()).is_some();
    if tls { ConnectError::Untrusted(error.to_string()) } else { ConnectError::Unreachable(broke(&error)) }
}

/// The cryptography of every TLS connection Ore makes, to the web as to a mail server.
pub(crate) fn cryptography() -> Arc<CryptoProvider> {
    Arc::new(crypto::aws_lc_rs::default_provider())
}

/// The one TLS configuration every connection shares: the system's certificate checks, made the
/// first time a connection needs them.
fn config() -> Result<Arc<ClientConfig>, rustls::Error> {
    static CONFIG: OnceLock<Result<Arc<ClientConfig>, rustls::Error>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let config = ClientConfig::builder_with_provider(cryptography())
                .with_safe_default_protocol_versions()?
                .with_platform_verifier()?
                .with_no_client_auth();
            Ok(Arc::new(config))
        })
        .clone()
}

#[cfg(test)]
mod tests;
