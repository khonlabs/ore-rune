//! Where the browser comes back to Ore once the person has signed in (RFC 8252 §7.3): an address on
//! this computer alone, at a port the system picks, listened on only while a sign-in waits.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::{Authorization, SignInError, form};

/// The longest a connection is given to say what it asks. A browser opens some ahead of time and
/// asks nothing on them, while what it asks on one comes at once; one closed unasked is opened
/// again by the browser when it has something to ask.
const READ_TIMEOUT: Duration = Duration::from_secs(1);

/// The most bytes of a request's head read: a browser's, with every cookie it keeps for this
/// computer's address (other apps' among them), is far less.
const MAX_REQUEST: usize = 256 * 1024;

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

    /// Waits for the browser to come back with the service's answer to `authorization`, and gives
    /// the code in it, or why there is none. The browser is shown a page that sends the person back
    /// to Ore. Any program on this computer, and any page open in the browser, can ask here too:
    /// what answers another sign-in, or none, is told so and ends nothing, and anything else asked
    /// (an icon) isn't there.
    pub fn wait(self, authorization: &Authorization) -> Result<String, SignInError> {
        loop {
            let mut stream = match self.listener.accept() {
                Ok((stream, _)) => stream,
                // Whoever connected has gone already.
                Err(err) if matches!(err.kind(), ErrorKind::ConnectionAborted | ErrorKind::ConnectionReset) => continue,
                Err(err) => return Err(SignInError::NoLoopback(err.to_string())),
            };
            if self.stopped.load(Ordering::SeqCst) {
                return Err(SignInError::Stopped);
            }
            let Some(target) = request_line(&mut stream).and_then(|line| target(&line)) else { continue };
            let Some(("/", query)) = target.split_once('?') else {
                respond(&mut stream, "404 Not Found", "");
                continue;
            };
            let answer = authorization.answer(&form::decode(query));
            match &answer {
                Some(Ok(_)) => respond(&mut stream, "200 OK", LET_IN_PAGE),
                Some(Err(_)) => respond(&mut stream, "200 OK", TURNED_DOWN_PAGE),
                None => respond(&mut stream, "400 Bad Request", ANOTHER_PAGE),
            }
            if let Some(answer) = answer {
                return answer;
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

/// The first line of the request on `stream`, once its whole head is read; none when it says nothing
/// in time, or more than [`MAX_REQUEST`]. Whatever the browser sent and Ore left unread when it
/// closes the connection resets it, and the browser loses the page.
fn request_line(stream: &mut TcpStream) -> Option<String> {
    stream.set_read_timeout(Some(READ_TIMEOUT)).ok()?;
    let mut head = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        let read = match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(read) => read,
        };
        // The blank line ending the head may straddle what came before.
        let from = head.len().saturating_sub(3);
        head.extend_from_slice(&chunk[..read]);
        if head[from..].windows(4).any(|four| four == b"\r\n\r\n") {
            break;
        }
        if head.len() > MAX_REQUEST {
            return None;
        }
    }
    let line = head.split(|&byte| byte == b'\r').next()?;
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
    // A browser that has gone loses only the page: the answer is read already. Done writing, Ore
    // says so, and the browser reads the page to its end.
    stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(page.as_bytes()))
        .and_then(|()| stream.shutdown(Shutdown::Write))
        .ok();
}

/// A page of Ore's own, under `$title`, saying `$text`.
macro_rules! page {
    ($title:literal, $text:literal) => {
        concat!(
            "<!doctype html><meta charset=utf-8><title>Ore</title>",
            "<body style=\"font:16px system-ui;margin:4em auto;max-width:28em\">",
            "<h1 style=\"font-size:20px\">",
            $title,
            "</h1><p>",
            $text,
            "</p>"
        )
    };
}

/// The service let Ore in. Ore has yet to trade the code for the account's tokens, so the page
/// doesn't say that they are signed in: Ore does.
const LET_IN_PAGE: &str = page!("Go back to Ore", "Ore is finishing signing you in. You can close this tab.");

const TURNED_DOWN_PAGE: &str = page!("Ore wasn’t signed in", "You can close this tab and go back to Ore.");

const ANOTHER_PAGE: &str = page!(
    "This isn’t the sign-in Ore is waiting for",
    "It may be an earlier one. Sign in on the page Ore opened last, or start again in Ore."
);

#[cfg(test)]
mod tests;
