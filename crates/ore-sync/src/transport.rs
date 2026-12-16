//! Sending mail through an account's server. Each provider gives a [`Transport`] beside its
//! [`Session`](crate::Session): SMTP beside an IMAP account's ([`ImapTransport`](crate::imap::ImapTransport)),
//! the provider's own API for Gmail and Microsoft, the [`demo`](crate::demo) server's own. What a
//! try comes to says what the outbox does next ([`SendError::failure`]). An SMTP server keeps no
//! copy of what it sends: the transport files the copy in the account's Sent itself
//! ([`Transport::file_sent`]), once the message has gone.

use ore_core::outbox::Failure;
use ore_core::{RemoteMailboxId, RemoteRef, ServerError};
use ore_mime::builder::Built;

/// What hands an account's mail to its server, for the server to deliver. Making one does no work:
/// it connects with its first message. Each call blocks until the server answers or gives up, so a
/// transport is used only on the worker sending mail, one message at a time.
pub trait Transport: Send {
    /// Hands `message`, built to be sent, to the server to deliver to its envelope's recipients.
    /// A server that keeps a copy of what it sends ([`Provider::keeps_sent`](ore_core::Provider::keeps_sent))
    /// has it in the account's Sent once it has taken it, Bcc included, for the next sync to find.
    /// Gives the name the server keeps that copy under, where it says: the one sure way to know the
    /// copy when it comes, as a server may send the message under a Message-ID of its own.
    fn send(&mut self, message: &Built) -> Result<Option<RemoteRef>, SendError>;

    /// Files the copy of `message`, which went, in `sent`, the account's Sent on its server: read,
    /// naming its Bcc recipients, for the next sync to find. Unless a message with its Message-ID
    /// is there already, which a try before this one, or a server that keeps what it sends after
    /// all, filed: it is filed once however often it is asked.
    fn file_sent(&mut self, message: &Built, sent: &RemoteMailboxId) -> Result<(), ServerError>;
}

/// Why a message didn't go, or may not have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendError {
    /// It didn't go: the server turned it back, or couldn't be asked, for this reason.
    TurnedBack(ServerError),
    /// It may have gone: the server took it in, and its answer never came.
    Uncertain(String),
}

impl SendError {
    /// What the try comes to in the outbox: tried again later when what stopped it passes, not
    /// tried again on its own when the server won't take it or may have taken it already.
    pub fn failure(self) -> Failure {
        match self {
            Self::TurnedBack(error) if error.stops_all() => Failure::Later(error.to_string()),
            Self::TurnedBack(error) => Failure::Refused(error.to_string()),
            Self::Uncertain(why) => Failure::Uncertain(why),
        }
    }

    /// Whether the server didn't let Ore in: the account's credentials were turned down, or there
    /// are none.
    pub fn wants_sign_in(&self) -> bool {
        matches!(self, Self::TurnedBack(error) if error.wants_sign_in())
    }
}

#[cfg(test)]
mod tests;
