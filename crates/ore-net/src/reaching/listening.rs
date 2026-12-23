//! A connection that hears a server turn a request down while the request still goes, as RFC 9112
//! §9.5 asks: a file of megabytes the server won't take is not sent to its end first.

use ureq::unversioned::transport::{Buffers, NextTimeout, Transport, time};
use ureq::{Error, Timeout};

use super::lasting::Going;

/// How much of a request goes before its server is first listened to; then as much again as went
/// before, each time. Most requests are done by then, and one of any size is held up only a few
/// times.
const LISTEN_AFTER: usize = 1024 * 1024;

/// How long a server is listened to with nothing to hear. A system may make more of it: Windows
/// waits half a second.
const GLANCE: time::Duration = time::Duration::from_millis(1);

/// A connection to a server, listened to while a request goes.
#[derive(Debug)]
pub(super) struct Listening<T> {
    way: T,
    exchange: Exchange,
    /// Told whether the request goes, for the connection under `way` to know.
    request: Going,
}

/// How far the exchange of a request and its answer has come.
#[derive(Debug)]
enum Exchange {
    /// The request goes: `sent` bytes so far, its server listened to once `listen_at` have.
    Asking { sent: usize, listen_at: usize },
    /// The server turned it down before it had it whole. What is left of it is let fall.
    TurnedDown,
    /// The answer comes. The connection takes another request after it only when this one went
    /// `whole`: the server would read the next as the rest of it.
    Answering { whole: bool },
}

/// A request none of which went yet.
const ASKING: Exchange = Exchange::Asking { sent: 0, listen_at: LISTEN_AFTER };

impl<T: Transport> Listening<T> {
    pub(super) fn new(way: T, request: Going) -> Self {
        Self { way, exchange: ASKING, request }
    }

    /// Whether the server has turned down the request that goes, by what it has said so far.
    fn is_turned_down(&mut self) -> bool {
        let glance = NextTimeout { after: GLANCE, reason: Timeout::RecvResponse, ..NextTimeout::default() };
        // Nothing to hear, mostly. A connection that broke shows as the request goes on.
        self.way.await_input(glance).is_ok_and(|came| came) && turns_down(self.way.buffers().input())
    }
}

impl<T: Transport> Transport for Listening<T> {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.way.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
        let (sent, listen_at) = match self.exchange {
            Exchange::Asking { sent, listen_at } if sent < listen_at => (sent, listen_at),
            Exchange::Asking { sent, .. } => {
                if self.is_turned_down() {
                    self.exchange = Exchange::TurnedDown;
                    return Ok(());
                }
                (sent, 2 * sent)
            }
            Exchange::TurnedDown => return Ok(()),
            // The next request, on a connection kept.
            Exchange::Answering { .. } => (0, LISTEN_AFTER),
        };
        self.exchange = Exchange::Asking { sent: sent + amount, listen_at };
        self.request.set(true);
        self.way.transmit_output(amount, timeout)
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
        let whole = match self.exchange {
            Exchange::Answering { .. } => return self.way.await_input(timeout),
            Exchange::Asking { .. } => true,
            Exchange::TurnedDown => false,
        };
        self.exchange = Exchange::Answering { whole };
        self.request.set(false);
        // What was heard while the request went is here, unread, and may be all that comes.
        if self.way.buffers().input().is_empty() { self.way.await_input(timeout) } else { Ok(true) }
    }

    fn is_open(&mut self) -> bool {
        !matches!(self.exchange, Exchange::TurnedDown | Exchange::Answering { whole: false }) && self.way.is_open()
    }

    fn is_tls(&self) -> bool {
        self.way.is_tls()
    }
}

/// Whether `said`, the start of an answer, turns its request down: its status (4xx or 5xx) and all
/// its fields are here. One that takes it, or goes elsewhere, may still want the rest of it.
fn turns_down(said: &[u8]) -> bool {
    let is_refusal = said.starts_with(b"HTTP/1.") && matches!(said.get(8..10), Some(b" 4" | b" 5"));
    is_refusal && said.windows(4).any(|end| end == b"\r\n\r\n")
}
