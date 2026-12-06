//! Where the browser comes back to Ore once the person has signed in (RFC 8252 §7.3): an address on
//! this computer alone, at a port the system picks, listened on only while a sign-in waits.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::{SignInError, form};

/// The longest a connection is given to say what it asks. A browser opens some ahead of time and
/// asks nothing on them, while what it asks on one comes at once; one closed unasked is opened
/// again by the browser when it has something to ask.
const READ_TIMEOUT: Duration = Duration::from_secs(1);

/// The most bytes of a request read: its first line is all Ore reads, and holds the answer.
const MAX_REQUEST: usize = 16 * 1024;

/// A port on this computer waiting for the browser to come back.
pub struct Loopback {
    listener: TcpListener,
    stopped: Arc<AtomicBool>,
}

/// Stops a [`Loopback`] waiting, from another thread.
#[derive(Clone, Debug)]
pub struct Stopper {
    address: SocketAddr,
    stopped: Arc<AtomicBool>,
}

impl Loopback {
    /// Listens on a port the system picks, on this computer's own address.
    pub fn open() -> Result<Self, SignInError> {
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|err| SignInError::NoLoopback(err.to_string()))?;
        Ok(Self { listener, stopped: Arc::default() })
    }

    /// The address the sign-in page sends the browser back to.
    pub fn redirect(&self) -> String {
        let port = self.listener.local_addr().map_or(0, |address| address.port());
        format!("http://{}:{port}", Ipv4Addr::LOCALHOST)
    }

    pub fn stopper(&self) -> Stopper {
        let address = self.listener.local_addr().unwrap_or_else(|_| (Ipv4Addr::LOCALHOST, 0).into());
        Stopper { address, stopped: self.stopped.clone() }
    }

    /// Waits for the browser to come back, and gives the query it comes back with: the service's
    /// answer. The browser is shown a page saying it can be closed. Anything else asked (an icon)
    /// is answered that there is nothing there.
    pub fn wait(self) -> Result<Vec<(String, String)>, SignInError> {
        loop {
            let (mut stream, _) = self.listener.accept().map_err(|err| SignInError::NoLoopback(err.to_string()))?;
            if self.stopped.load(Ordering::SeqCst) {
                return Err(SignInError::Stopped);
            }
            let Some(target) = first_line(&mut stream).and_then(|line| target(&line)) else { continue };
            match target.split_once('?') {
                Some(("/", query)) => {
                    let answer = form::decode(query);
                    let declined = answer.iter().any(|(name, _)| name == "error");
                    respond(&mut stream, "200 OK", if declined { DECLINED_PAGE } else { SIGNED_IN_PAGE });
                    return Ok(answer);
                }
                _ => respond(&mut stream, "404 Not Found", ""),
            }
        }
    }
}

impl Stopper {
    /// Stops the wait: the loopback answers nothing more.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        // Wakes the wait, which checks why it woke before reading anything. One that can't connect
        // finds the loopback gone already.
        TcpStream::connect_timeout(&self.address, READ_TIMEOUT).ok();
    }
}

/// The first line of the request on `stream`, unless it says nothing in time.
fn first_line(stream: &mut TcpStream) -> Option<String> {
    stream.set_read_timeout(Some(READ_TIMEOUT)).ok()?;
    let mut request = Vec::new();
    let mut chunk = [0; 1024];
    while !request.windows(2).any(|pair| pair == b"\r\n") && request.len() < MAX_REQUEST {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(read) => request.extend_from_slice(&chunk[..read]),
        }
    }
    let line = request.split(|&byte| byte == b'\r').next()?;
    String::from_utf8(line.to_vec()).ok()
}

/// What a request line asks for: `GET /?code=… HTTP/1.1` → `/?code=…`.
fn target(line: &str) -> Option<String> {
    let mut words = line.split(' ');
    let (method, target) = (words.next()?, words.next()?);
    (method == "GET").then(|| target.to_owned())
}

fn respond(stream: &mut TcpStream, status: &str, page: &str) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        page.len()
    );
    // A browser that has gone loses only the page: the answer is read already.
    stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(page.as_bytes())).ok();
}

const SIGNED_IN_PAGE: &str = "<!doctype html><meta charset=utf-8><title>Ore</title>\
    <body style=\"font:16px system-ui;margin:4em auto;max-width:28em\">\
    <h1 style=\"font-size:20px\">You’re signed in</h1><p>You can close this tab and go back to Ore.</p>";

const DECLINED_PAGE: &str = "<!doctype html><meta charset=utf-8><title>Ore</title>\
    <body style=\"font:16px system-ui;margin:4em auto;max-width:28em\">\
    <h1 style=\"font-size:20px\">Ore wasn’t signed in</h1><p>You can close this tab and go back to Ore.</p>";

#[cfg(test)]
mod tests;
