//! IMAP for Ore: a client that speaks IMAP4rev1 (RFC 3501) with the extensions Ore reads mail
//! by (CONDSTORE, ENABLE, UIDPLUS, MOVE, LITERAL+, SASL-IR, SPECIAL-USE, LIST-STATUS, NAMESPACE,
//! IDLE, APPENDLIMIT, and Gmail's labels and conversations, X-GM-EXT-1) over any connection that
//! reads and writes bytes. It knows nothing of Ore's mail: it says what the server said, and the
//! IMAP session in `ore-sync` makes Ore's sense of it.
//!
//! A [`Client`] sends one command at a time and reads until the command's outcome, gathering the
//! untagged data that came on the way. Signing in asks for a [`Private`] connection, so a password
//! never crosses one in the clear.

#![forbid(unsafe_code)]

mod append;
mod client;
mod command;
mod mailbox;
mod message;
mod parse;
mod reader;
mod response;
mod search;
mod structure;
#[cfg(test)]
mod testing;
mod uids;
mod utf7;

use std::fmt;

use ore_net::stream;

pub use append::Appended;
pub use client::Client;
pub use mailbox::{Selected, Statuses};
pub use message::{Moved, Searched, Store};
pub use ore_net::stream::{Private, Wait};
pub use response::{Code, Condition, Data, Fetch, FetchItem, ListItem, State, Status};
pub use search::SearchKey;
pub use structure::{Disposition, Parameters, Single, Structure};
pub use uids::{UidRange, UidSet};
pub use utf7::decode as decode_name;

/// Why a command failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The connection closed or broke, or the server kept silent too long: why, in a sentence.
    Closed(String),
    /// The server let the connection go, saying so first (`BYE`).
    LetGo(State),
    /// The server wouldn't do what was asked (`NO`).
    Refused(State),
    /// The server didn't take what was asked as IMAP it does now (`BAD`).
    Rejected(State),
    /// The server lacks what Ore needs of it: what, in a sentence.
    Unsupported(String),
    /// The server said what Ore can't read: where, in a sentence.
    Garbled(String),
    /// The server's answer is bigger than Ore reads.
    TooLarge,
    /// The message to file is `size` bytes, more than the `limit` the server takes: none of it went.
    MessageTooLarge { size: u64, limit: u64 },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed(why) | Self::Unsupported(why) => f.write_str(why),
            Self::LetGo(state) if state.text.is_empty() => f.write_str("The server closed the connection."),
            Self::LetGo(state) => write!(f, "The server closed the connection: {}", state.text),
            Self::Refused(state) | Self::Rejected(state) if state.text.is_empty() => {
                f.write_str("The server refused without saying why.")
            }
            Self::Refused(state) | Self::Rejected(state) => write!(f, "The server said: {}", state.text),
            Self::Garbled(at) => write!(f, "The server’s answer didn’t make sense. {at}"),
            Self::TooLarge => f.write_str("The server’s answer was too large to read."),
            // As a server that takes none says it (RFC 7889 §2).
            Self::MessageTooLarge { limit: 0, .. } => f.write_str("The server keeps no messages it is handed."),
            Self::MessageTooLarge { size, limit } => f.write_str(&stream::too_large(*size, *limit)),
        }
    }
}

impl std::error::Error for Error {}
