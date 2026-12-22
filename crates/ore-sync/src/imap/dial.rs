//! Reaching an account's IMAP server over the network: TCP, made private from the first byte or
//! with STARTTLS before anything else is said, then signed in with the account's password. The
//! password is read before the server is reached, so an account that has none kept reaches no one.

use ore_core::{Secret, Security, Server, ServerError};
use ore_imap::{Client, Private};
use ore_net::stream::{self, Secure};

use super::failure::{failure, sign_in_failure};
use super::link::Dial;
use crate::{Credentials, unreachable};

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
        let password = self.credentials.password()?;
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
        sign_in(client, username, &password)
    }
}

/// `client`, signed in as `username` with `password`.
pub(super) fn sign_in<S: Private>(
    mut client: Client<S>,
    username: &str,
    password: &Secret,
) -> Result<Client<S>, ServerError> {
    client.sign_in(username, password.expose()).map_err(sign_in_failure)?;
    Ok(client)
}
