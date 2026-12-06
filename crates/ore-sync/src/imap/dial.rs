//! Reaching an account's IMAP server over the network: TCP, made private from the first byte or
//! with STARTTLS before anything else is said, then signed in with the account's password.

use ore_core::{Security, Server, ServerError};
use ore_imap::{Client, Code, Error, Private};
use ore_net::stream::{self, ConnectError, Secure};

use super::link::{Dial, failure};
use crate::Credentials;

/// An account's IMAP server, signed in to with the password its credentials keep.
pub struct ImapServer {
    server: Server,
    credentials: Credentials,
}

impl ImapServer {
    pub fn new(server: Server, credentials: Credentials) -> Self {
        Self { server, credentials }
    }
}

impl Dial for ImapServer {
    type Connection = Secure;

    fn dial(&mut self) -> Result<Client<Secure>, ServerError> {
        let Server { host, port, security, username } = &self.server;
        let client = match security {
            Security::Tls => {
                Client::greet(stream::connect_secure(host, *port).map_err(unreachable)?).map_err(failure)?
            }
            Security::StartTls => {
                let plain = Client::greet(stream::connect(host, *port).map_err(unreachable)?).map_err(failure)?;
                let plain = plain.start_tls().map_err(failure)?;
                Client::after_start_tls(plain.secure().map_err(unreachable)?)
            }
        };
        sign_in(client, username, &self.credentials)
    }
}

/// `client`, signed in as `username` with the password `credentials` keep. A server that says no
/// turned the credentials down, unless it says it can't sign anyone in for now.
pub(super) fn sign_in<S: Private>(
    mut client: Client<S>,
    username: &str,
    credentials: &Credentials,
) -> Result<Client<S>, ServerError> {
    let password = credentials.password()?;
    match client.sign_in(username, password.expose()) {
        Ok(()) => Ok(client),
        Err(Error::Refused(state)) if state.code != Some(Code::Unavailable) => {
            Err(ServerError::SignInRefused(Error::Refused(state).to_string()))
        }
        Err(error) => Err(failure(error)),
    }
}

/// A server that couldn't be reached, or not privately, stops everything until it can.
fn unreachable(error: ConnectError) -> ServerError {
    ServerError::Unavailable(error.to_string())
}
