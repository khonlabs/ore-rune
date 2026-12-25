//! Handing an account's mail to its SMTP server (message submission, RFC 6409). Each message has a
//! connection of its own, made private from the first byte or with STARTTLS before anything else
//! is said, signed in with the account's password, and closed once the server has answered: Ore
//! sends seldom, and a connection kept between messages would only meet a server that dropped it.
//! The password is read before the server is reached, so an account that has none kept reaches no
//! one.
//! What the server answers is put in the outbox's terms ([`SendError`]).

use std::io::{Read, Write};

use ore_core::{Secret, Security, Server, ServerError, TurnedDown};
use ore_mime::builder::Built;
use ore_net::stream::{self, Secure};
use ore_smtp::{Client, Error, Kind, Private, RefusedRecipient, Wait};

use crate::{Credentials, SendError, unreachable};

/// How a transport reaches its SMTP server: what makes a connection, private, greeted and signed
/// in.
pub trait Submission: Send {
    type Connection: Read + Write + Wait + Send;

    /// A connection to the server, private, greeted and signed in.
    fn dial(&mut self) -> Result<Client<Self::Connection>, ServerError>;
}

/// An account's SMTP server, signed in to with the password its credentials keep.
pub struct SmtpServer {
    server: Server,
    credentials: Credentials,
}

impl SmtpServer {
    pub fn new(server: Server, credentials: Credentials) -> Self {
        Self { server, credentials }
    }
}

impl Submission for SmtpServer {
    type Connection = Secure;

    fn dial(&mut self) -> Result<Client<Secure>, ServerError> {
        let Server { host, port, security, username } = &self.server;
        let password = self.credentials.password()?;
        let client = match security {
            Security::Tls => {
                Client::greet(stream::connect_secure(host, *port).map_err(unreachable)?).map_err(unserved)?
            }
            Security::StartTls => {
                let plain = Client::greet(stream::connect(host, *port).map_err(unreachable)?).map_err(unserved)?;
                let plain = plain.start_tls().map_err(unserved)?;
                Client::after_start_tls(plain.secure().map_err(unreachable)?).map_err(unserved)?
            }
        };
        sign_in(client, username, &password)
    }
}

/// `client`, signed in as `username` with `password`.
pub(crate) fn sign_in<S: Private + Wait>(
    mut client: Client<S>,
    username: &str,
    password: &Secret,
) -> Result<Client<S>, ServerError> {
    match client.sign_in(username, password.expose()) {
        Ok(()) => Ok(client),
        // Whatever it calls that: codes of its own are many.
        Err(Error::Refused(reply)) if reply.kind() == Kind::Never => {
            Err(ServerError::SignInRefused(Error::Refused(reply).to_string()))
        }
        Err(error) => Err(unserved(error)),
    }
}

/// Hands `message` to the server `submission` reaches, on a connection of its own, for it to
/// deliver to the message's envelope: in 7-bit text where the server takes no more than that.
pub(crate) fn submit<S: Submission>(submission: &mut S, message: &Built) -> Result<(), SendError> {
    let client = submission.dial().map_err(SendError::TurnedBack)?;
    let envelope = &message.envelope;
    let bytes = if message.is_eight_bit() && !client.takes_eight_bit() {
        message.in_seven_bits().bytes()
    } else {
        message.bytes()
    };
    client.send(&envelope.from, &envelope.recipients, &bytes).map_err(failure)
}

/// What a server that didn't let Ore in comes to, before a message was spoken of: whatever it said,
/// it said nothing of the message, which waits until the server can be asked again.
pub(crate) fn unserved(error: Error) -> ServerError {
    ServerError::Unavailable(error.to_string())
}

/// What the failure to send a message comes to in the outbox's terms. A server that may do better
/// later stops everything until it does, or, where it is a recipient it put off, that message alone;
/// one that turns the account's credentials down wants the person to sign in again; any other no is
/// for good. What broke off, or made no sense, before the message ended says nothing of it.
fn failure(error: Error) -> SendError {
    let said = error.to_string();
    SendError::TurnedBack(match error {
        Error::Uncertain(_) => return SendError::Uncertain(said),
        Error::Closed(_) | Error::Garbled(_) | Error::Unsupported(_) => ServerError::Unavailable(said),
        Error::Refused(reply) if reply.refuses_sign_in() => ServerError::SignInRefused(said),
        Error::Refused(reply) if reply.kind() == Kind::NotNow => ServerError::Unavailable(said),
        Error::RecipientsRefused(refused) => recipients_refused(refused),
        Error::Refused(_) | Error::TooManyRecipients { .. } | Error::Unsendable(_) | Error::TooLarge { .. } => {
            ServerError::Refused(said)
        }
    })
}

/// What a message comes to that the server won't take for `refused` of its recipients: put off when it is
/// for each of them, and otherwise never to go as it is, for those it never goes to.
fn recipients_refused(refused: Vec<RefusedRecipient>) -> ServerError {
    let down = |RefusedRecipient { address, reply }| TurnedDown { address, said: reply.to_string() };
    let (put_off, never): (Vec<_>, Vec<_>) = refused.into_iter().partition(|one| one.reply.kind() == Kind::NotNow);
    if never.is_empty() {
        ServerError::RecipientsPutOff(put_off.into_iter().map(down).collect())
    } else {
        ServerError::RecipientsRefused(never.into_iter().map(down).collect())
    }
}

#[cfg(test)]
mod real;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
