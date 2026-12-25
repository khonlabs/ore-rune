//! Handing an account's mail to its SMTP server (message submission, RFC 6409). Each message has a
//! connection of its own, made private from the first byte or with STARTTLS before anything else
//! is said, signed in with the account's password, and closed once the server has answered: Ore
//! sends seldom, and a connection kept between messages would only meet a server that dropped it.
//! The password is read before the server is reached, so an account that has none kept reaches no
//! one.
//! What the server answers is put in the outbox's terms ([`SendError`]).

use std::io::{Read, Write};

use ore_core::{Secret, Security, Server, ServerError};
use ore_mime::builder::Built;
use ore_net::stream::{self, Secure};
use ore_smtp::{Client, Error, Private, Wait};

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
                Client::greet(stream::connect_secure(host, *port).map_err(unreachable)?).map_err(failure)?
            }
            Security::StartTls => {
                let plain = Client::greet(stream::connect(host, *port).map_err(unreachable)?).map_err(failure)?;
                let plain = plain.start_tls().map_err(failure)?;
                Client::after_start_tls(plain.secure().map_err(unreachable)?).map_err(failure)?
            }
        };
        sign_in(client, username, &password)
    }
}

/// `client`, signed in as `username` with `password`.
pub(crate) fn sign_in<S: Read + Write + Private>(
    mut client: Client<S>,
    username: &str,
    password: &Secret,
) -> Result<Client<S>, ServerError> {
    client.sign_in(username, password.expose()).map_err(failure)?;
    Ok(client)
}

/// Hands `message` to the server `submission` reaches, on a connection of its own, for it to
/// deliver to the message's envelope: in 7-bit text where the server takes no more than that.
pub(crate) fn submit<S: Submission>(submission: &mut S, message: &Built) -> Result<(), SendError> {
    let mut client = submission.dial().map_err(SendError::TurnedBack)?;
    let envelope = &message.envelope;
    let bytes = if message.is_eight_bit() && !client.takes_eight_bit() {
        message.in_seven_bits().bytes()
    } else {
        message.bytes()
    };
    match client.send(&envelope.from, &envelope.recipients, &bytes) {
        Ok(()) => {
            client.quit();
            Ok(())
        }
        // The connection is still in step after the server said no, or before a word was said;
        // after anything else it is let go.
        Err(
            error @ (Error::Refused(_)
            | Error::RecipientRefused { .. }
            | Error::TooManyRecipients { .. }
            | Error::Unsendable(_)
            | Error::TooLarge { .. }),
        ) => {
            client.quit();
            Err(SendError::TurnedBack(failure(error)))
        }
        Err(Error::Uncertain(why)) => Err(SendError::Uncertain(Error::Uncertain(why).to_string())),
        Err(error) => Err(SendError::TurnedBack(failure(error))),
    }
}

/// What an SMTP failure, before the whole message went, comes to in the store's terms. A server
/// that may do better later (4xx) stops everything until it does; one that turns the account's
/// credentials down wants the person to sign in again; any other no is for good.
fn failure(error: Error) -> ServerError {
    let said = error.to_string();
    match error {
        Error::Closed(_) => ServerError::Unavailable(said),
        Error::Refused(reply) if reply.refuses_sign_in() => ServerError::SignInRefused(said),
        Error::Refused(reply) | Error::RecipientRefused { reply, .. } if reply.is_transient() => {
            ServerError::Unavailable(said)
        }
        Error::Refused(_)
        | Error::RecipientRefused { .. }
        | Error::TooManyRecipients { .. }
        | Error::Unsupported(_)
        | Error::Unsendable(_)
        | Error::TooLarge { .. } => ServerError::Refused(said),
        Error::Garbled(_) | Error::Uncertain(_) => ServerError::Garbled(said),
    }
}

#[cfg(test)]
mod real;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
