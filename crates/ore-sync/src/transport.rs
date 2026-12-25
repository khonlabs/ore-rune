//! Sending mail through an account's server. Each provider gives a [`Transport`] beside its
//! [`Session`](crate::Session): SMTP beside an IMAP account's ([`ImapTransport`](crate::imap::ImapTransport)),
//! the provider's own API for Gmail and Microsoft, the [`demo`](crate::demo) server's own. What a
//! try comes to says what the outbox does next ([`SendError::failure`]).
//!
//! How a server takes mail ([`Delivery`](ore_core::Delivery)) says which of a transport's calls are its. One that names a
//! message before it sends it is asked in steps: to have the message ready ([`Transport::prepare`]), to
//! send it by its name ([`Transport::send_ready`]), what became of it by that name when no answer came
//! ([`Transport::settle`]), and to take away what a message no longer to be sent left there
//! ([`Transport::clear`]). Any other is handed the message whole ([`Transport::send`]); one that keeps no
//! copy of what it sends, as SMTP servers keep none, has the copy filed in the account's Sent once the
//! message has gone ([`Transport::file_sent`]). Any can be asked whether Sent has a message
//! ([`Transport::find_sent`]): one there went, whatever else is known of it.

use ore_core::outbox::{Failed, Failure};
use ore_core::{Header, Left, Receipt, RemoteMailboxId, RemoteRef, ServerError, Timestamp};
use ore_mime::builder::Built;

/// What hands an account's mail to its server, for the server to deliver. Making one does no work:
/// it connects with its first message. Each call blocks until the server answers or gives up, so a
/// transport is used only on the worker sending mail, one message at a time.
pub trait Transport: Send {
    /// What the server's Sent has of the message `sought`, which it may have been handed: none where
    /// nothing there is it. A server that won't have Sent looked in refuses, saying nothing of the message.
    fn find_sent(&mut self, sought: &Sought) -> Result<Option<Receipt>, ServerError>;

    /// Hands `message`, built to be sent, to the server to deliver to its envelope's recipients.
    /// A server that keeps a copy of what it sends ([`Provider::keeps_sent`](ore_core::Provider::keeps_sent))
    /// has it in the account's Sent once it has taken it, Bcc included, for the next sync to find.
    /// Gives the name the server keeps that copy under, where it says: the one sure way to know the
    /// copy when it comes, as a server may send the message under a Message-ID of its own.
    fn send(&mut self, _message: &Built) -> Result<Option<RemoteRef>, SendError> {
        Err(SendError::TurnedBack(not_its_way()))
    }

    /// Files the copy of `message`, which went, in `sent`, the account's Sent on its server: read,
    /// naming its Bcc recipients, for the next sync to find. Unless a message with its Message-ID
    /// is there already, which a try before this one, or a server that keeps what it sends after
    /// all, filed: it is filed once however often it is asked.
    fn file_sent(&mut self, _message: &Built, _sent: &RemoteMailboxId) -> Result<(), ServerError> {
        Err(not_its_way())
    }

    /// Has the server get `message`, built to be sent, ready to go by a name it gives it, once what an
    /// earlier try left of it there, `left`, is dealt with, and looked for as `sought` where that try may
    /// have gone. It sends nothing: failed, or never answered, the message hasn't gone in this one.
    fn prepare(&mut self, _message: &Built, _left: &Left, _sought: &Sought) -> Result<Prepared, Unfinished> {
        Err(SendError::TurnedBack(not_its_way()).into())
    }

    /// Has the server send `message`, which it has ready, to its recipients: what it went as.
    fn send_ready(&mut self, _message: &ReadyMessage<'_>) -> Result<Receipt, Unfinished> {
        Err(SendError::TurnedBack(not_its_way()).into())
    }

    /// Asks the server what became of the message it had ready by `name`, `sought`, which it was asked
    /// to send without its answer coming.
    fn settle(&mut self, _name: &RemoteRef, _sought: &Sought) -> Result<Settled, ServerError> {
        Err(not_its_way())
    }

    /// Takes away what `left` says there may be on the server of the message with Message-ID
    /// `message_id`, which isn't to be sent any more: only while it is a draft.
    fn clear(&mut self, _left: &Left, _message_id: &str) -> Result<(), ServerError> {
        Err(not_its_way())
    }
}

/// Why a server does nothing it isn't one to be asked for.
fn not_its_way() -> ServerError {
    ServerError::Refused("This account’s server doesn’t send mail this way.".to_owned())
}

/// A message its server has ready to be sent.
pub struct ReadyMessage<'a> {
    /// What the server calls it.
    pub name: &'a RemoteRef,
    /// The Message-ID it was made ready with.
    pub message_id: &'a str,
    /// Whether the server may have been asked to send it by that name before: it may have done so then,
    /// whatever it said.
    pub asked_before: bool,
    /// Builds it, for a server that is yet to have its bytes: other than those it was made ready with, where
    /// what its sender is called in Settings has changed since.
    pub build: &'a dyn Fn() -> Built,
}

/// A message to be looked for on the server it may have gone from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sought {
    /// The Message-ID it was handed over with.
    pub message_id: String,
    /// When the person gave it to Ore to send, by this computer's clock as it was then: it went no earlier.
    pub since: Timestamp,
    /// The account's Sent there, where Ore knows of one.
    pub sent: Option<RemoteMailboxId>,
    /// Whether the person had it sent again knowing that it may have gone: it goes though the server can't
    /// say, and stays only where the server says that it went.
    pub goes_in_doubt: bool,
}

impl Sought {
    /// What comes of its server's not saying whether it went, for `why`: none, for it to go, where it goes in
    /// doubt.
    pub(crate) fn untold(&self, why: impl ToString) -> Option<Prepared> {
        (!self.goes_in_doubt).then(|| Prepared::Untold(why.to_string()))
    }

    /// What it went as, where the server lists its `copy` of it.
    pub(crate) fn receipt(&self, copy: Header) -> Receipt {
        let message_id = copy.message_id.unwrap_or_else(|| self.message_id.clone());
        Receipt { message_id, kept_as: Some(copy.reference) }
    }
}

/// What getting a message ready on its server came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prepared {
    /// It is to be sent by this name.
    Ready(RemoteRef),
    /// It has gone already, in an earlier try: there is nothing to send.
    Went(Receipt),
    /// The server was asked whether it went in an earlier try, and can't say, for this reason: it isn't to
    /// go in doubt.
    Untold(String),
}

/// What a server says became of a message it was asked to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settled {
    Went(Receipt),
    /// The server has it, or some of it, and certainly hasn't sent it.
    Unsent,
    /// It is a draft yet, which nothing seems to be sending.
    Draft,
    /// The server is sending it.
    Going,
    /// The server has nothing by its name or its Message-ID: it may show what it sent only later.
    Nothing,
}

/// A try to send a message by its name that failed, as it was made ready or sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unfinished {
    pub why: SendError,
    /// What there may be of the message on the server now, where the try changed that.
    pub left: Option<Left>,
}

impl Unfinished {
    /// It didn't go, for `why`, and what the server has by `name` is no use to send it by any more: it
    /// is made ready anew, soon.
    pub fn spoiled(why: &str, name: RemoteRef) -> Self {
        let why = SendError::TurnedBack(ServerError::Unavailable(why.to_owned()));
        Self { why, left: Some(Left::Spoiled(name)) }
    }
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
    /// What the try comes to in the outbox: tried again later when what stopped it passes, or may, as an
    /// answer that can't be read says nothing of the message; not tried again on its own when the
    /// server won't take it or may have taken it already.
    pub fn failure(self) -> Failure {
        match self {
            Self::TurnedBack(error) if error.wants_sign_in() => Failure::SignIn(error.to_string()),
            Self::TurnedBack(error) if error.may_pass() || matches!(error, ServerError::Garbled(_)) => {
                Failure::Later(error.to_string())
            }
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
pub(crate) mod testing;
#[cfg(test)]
mod tests;
