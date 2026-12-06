//! Sending mail through an account's server. Each provider gives a [`Transport`] beside its
//! [`Session`](crate::Session): SMTP beside an IMAP account's, the provider's own API for Gmail and
//! Microsoft, the [`demo`](crate::demo) server's own. What a try comes to says what the outbox
//! does next ([`SendError::failure`]).

use ore_core::ServerError;
use ore_core::outbox::Failure;
use ore_mime::builder::Built;

/// What hands an account's mail to its server, for the server to deliver. Making one does no work:
/// it connects with its first message. Each call blocks until the server answers or gives up, so a
/// transport is used only on the worker sending mail, one message at a time.
pub trait Transport: Send {
    /// Hands `message`, built to be sent, to the server to deliver to its envelope's recipients.
    /// Once the server has taken it, the account keeps a copy of it in its Sent, Bcc included, for
    /// the next sync to find: one the server keeps itself, as Gmail and Microsoft do, or one the
    /// transport files.
    fn send(&mut self, message: &Built) -> Result<(), SendError>;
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
        matches!(self, Self::TurnedBack(ServerError::SignInRefused(_) | ServerError::NoCredentials))
    }
}

#[cfg(test)]
mod tests;
