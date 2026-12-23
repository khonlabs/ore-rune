//! Sending mail through an account's server. Each provider gives a [`Transport`] beside its
//! [`Session`](crate::Session): SMTP beside an IMAP account's ([`ImapTransport`](crate::imap::ImapTransport)),
//! the provider's own API for Gmail and Microsoft, the [`demo`](crate::demo) server's own. What a
//! try comes to says what the outbox does next ([`SendError::failure`]). An SMTP server keeps no
//! copy of what it sends: the transport files the copy in the account's Sent itself
//! ([`Transport::file_sent`]), once the message has gone.
//!
//! Most servers are handed a message whole ([`Transport::send`]), and no one can ask them after what
//! became of one whose answer never came. A server that sends the drafts it keeps
//! ([`Provider::sends_drafts`](ore_core::Provider::sends_drafts)) can be asked: there a message goes
//! in steps, put together first ([`Transport::prepare`]), then sent by the name it has there
//! ([`Transport::send_draft`]), and looked for by that name when no answer came
//! ([`Transport::settle`]). What a message no longer to be sent left there is taken away
//! ([`Transport::clear`]).

use ore_core::outbox::{Failed, Failure};
use ore_core::{Left, Receipt, RemoteMailboxId, RemoteRef, ServerError};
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

    /// Puts `message`, built to be sent, together on the server as a draft, once what an earlier try
    /// left of it there, `left`, is taken away. It sends nothing: failed, or never answered, it hasn't
    /// gone.
    fn prepare(&mut self, _message: &Built, _left: &Left) -> Result<Prepared, Unfinished> {
        Err(SendError::TurnedBack(handed_whole()).into())
    }

    /// Has the server send `draft`, which it has ready, to its recipients. Its copy in Sent keeps the
    /// draft's name.
    fn send_draft(&mut self, _draft: &RemoteRef) -> Result<(), Unfinished> {
        Err(SendError::TurnedBack(handed_whole()).into())
    }

    /// Asks the server what became of `draft`, the message with Message-ID `message_id`, which it was
    /// asked to send without its answer coming.
    fn settle(&mut self, _draft: &RemoteRef, _message_id: &str) -> Result<Settled, ServerError> {
        Err(handed_whole())
    }

    /// Takes away what `left` says there may be on the server of the message with Message-ID
    /// `message_id`, which isn't to be sent any more: only while it is a draft.
    fn clear(&mut self, _left: &Left, _message_id: &str) -> Result<(), ServerError> {
        Err(handed_whole())
    }
}

/// Why a server that is handed mail whole does nothing by a draft's name.
fn handed_whole() -> ServerError {
    ServerError::Refused("This account’s server doesn’t send the drafts it keeps.".to_owned())
}

/// What putting a message together on its server came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prepared {
    /// It is there whole, as the draft by this name.
    Draft(RemoteRef),
    /// It has gone already, in an earlier try: there is nothing to send.
    Went(Receipt),
}

/// What a server says became of a message it was asked to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settled {
    Went(Receipt),
    /// It is a draft yet, which nothing is sending.
    Draft,
    /// The server is sending it.
    Going,
    /// The server has nothing by its name or its Message-ID: it may show what it sent only later.
    Nothing,
}

/// A try to send a message by its draft that failed, on its way there or being sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unfinished {
    pub why: SendError,
    /// What there may be of the message on the server now, where the try changed that.
    pub left: Option<Left>,
}

impl From<SendError> for Unfinished {
    fn from(why: SendError) -> Self {
        Self { why, left: None }
    }
}

impl From<Unfinished> for Failed {
    fn from(unfinished: Unfinished) -> Self {
        Self { why: unfinished.why.failure(), left: unfinished.left }
    }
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
