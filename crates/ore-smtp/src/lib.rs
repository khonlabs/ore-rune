//! SMTP for Ore: handing mail to an account's server to deliver (message submission, RFC 6409),
//! over any connection that reads and writes bytes. It knows nothing of Ore's mail: it sends the
//! bytes it is given to the envelope it is given, and the SMTP transport in `ore-sync` makes Ore's
//! sense of what the server answered.
//!
//! A [`Client`] greets the server, makes the connection private (STARTTLS) where it isn't yet,
//! signs in, and sends one message after another. Signing in asks for a [`Private`] connection,
//! so a password never crosses one in the clear.

#![forbid(unsafe_code)]

mod client;
mod reply;
mod send;
#[cfg(test)]
mod testing;

use std::fmt;

pub use client::Client;
pub use ore_net::stream::{Private, Wait};
pub use reply::Reply;

/// Why talking to the server failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The connection closed or broke, or the server kept silent too long: why, in a sentence.
    Closed(String),
    /// The server answered other than Ore hoped: its reply, whose code says whether it may do
    /// better later ([`Reply::is_transient`]).
    Refused(Reply),
    /// The server won't take mail for `recipient` (RCPT): its reply. The message didn't go to
    /// anyone.
    RecipientRefused { recipient: String, reply: Reply },
    /// The server takes a message for `most` recipients, and this one has more. It didn't go to
    /// anyone, and never will as it is, whatever the server's code says of later.
    TooManyRecipients { most: usize },
    /// The server lacks what Ore needs of it: what, in a sentence.
    Unsupported(String),
    /// The message can't go as it is, to anyone: why, in a sentence.
    Unsendable(String),
    /// The message is `size` bytes, more than the `limit` the server takes.
    TooLarge { size: u64, limit: u64 },
    /// The server said what Ore can't read: where, in a sentence.
    Garbled(String),
    /// The whole message went, and the server's answer never came, or made no sense: it may have
    /// taken the message. Why, in a sentence.
    Uncertain(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed(why) | Self::Unsupported(why) | Self::Unsendable(why) => f.write_str(why),
            Self::Refused(reply) => write!(f, "The server said: {reply}"),
            Self::RecipientRefused { recipient, reply } => {
                write!(f, "The server won’t take mail for {recipient}: {reply}")
            }
            Self::TooManyRecipients { most } => {
                write!(f, "The server takes a message for {most} recipients at most. Send it to fewer at a time.")
            }
            Self::TooLarge { size, limit } => {
                write!(f, "The message is {}, more than the {} the server takes.", megabytes(*size), megabytes(*limit))
            }
            Self::Garbled(at) => write!(f, "The server’s answer didn’t make sense. {at}"),
            Self::Uncertain(why) => {
                write!(f, "The message reached the server, but its answer never came, so it may have gone. {why}")
            }
        }
    }
}

impl std::error::Error for Error {}

/// `bytes` in megabytes, one decimal under ten: `2.5 MB`, `25 MB`.
fn megabytes(bytes: u64) -> String {
    let tenths = (bytes + 50_000) / 100_000;
    if tenths < 100 { format!("{}.{} MB", tenths / 10, tenths % 10) } else { format!("{} MB", (tenths + 5) / 10) }
}

#[cfg(test)]
mod tests;
