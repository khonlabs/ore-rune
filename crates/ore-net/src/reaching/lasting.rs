//! A connection that outlasts its way out breaking.
//!
//! A server that turns a request down before it has it all answers, and hangs up on what still
//! comes: sending more of the request then fails, with the answer already here. Giving up at once
//! would lose it, and under TLS even reading would, which sends before it reads. So once sending
//! fails, what is still sent is let fall and what the server said is read; where it said nothing,
//! the request was cut off before it went whole ([`NotAsked`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ureq::unversioned::transport::{Buffers, NextTimeout, Transport, time};
use ureq::{Error, Timeout};

use super::NotAsked;

/// The longest what a server said before its connection broke takes to be read: it came before the
/// break did, so it is here already.
const LAST_WORDS: time::Duration = time::Duration::from_secs(1);

/// Whether a request goes over a connection now, as what sends it, over TLS, tells what carries it.
/// TLS sends on its own account too, while the answer is read: what fails then says nothing of the
/// request, which went whole.
#[derive(Clone, Debug, Default)]
pub(super) struct Going(Arc<AtomicBool>);

impl Going {
    pub(super) fn set(&self, going: bool) {
        self.0.store(going, Ordering::Relaxed);
    }

    fn is_going(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// A connection to a server, whose way in is read after its way out broke under a request.
#[derive(Debug)]
pub(super) struct Lasting<T> {
    way: T,
    out: Out,
    request: Going,
}

/// The way out of a connection, to its server.
#[derive(Debug)]
enum Out {
    Open,
    /// It broke under a request, for this reason: some of it never left this computer.
    Broken(String),
}

impl<T: Transport> Lasting<T> {
    pub(super) fn new(way: T, request: Going) -> Self {
        Self { way, out: Out::Open, request }
    }
}

impl<T: Transport> Transport for Lasting<T> {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.way.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
        let Out::Open = self.out else { return Ok(()) };
        match self.way.transmit_output(amount, timeout) {
            Err(error) if self.request.is_going() => {
                self.out = Out::Broken(error.to_string());
                Ok(())
            }
            sent => sent,
        }
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
        let Out::Broken(why) = &self.out else { return self.way.await_input(timeout) };
        let last = NextTimeout { after: LAST_WORDS, reason: Timeout::RecvResponse, ..NextTimeout::default() };
        match self.way.await_input(last) {
            Ok(true) => Ok(true),
            Ok(false) | Err(_) => Err(NotAsked::because(why.clone())),
        }
    }

    fn is_open(&mut self) -> bool {
        matches!(self.out, Out::Open) && self.way.is_open()
    }

    fn is_tls(&self) -> bool {
        self.way.is_tls()
    }
}

#[cfg(test)]
mod tests;
