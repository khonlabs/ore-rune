//! Reaching an account's IMAP server over the network: TCP, made private from the first byte or
//! with STARTTLS before anything else is said, then signed in with the account's password. The
//! password is read before the server is reached, so an account that has none kept reaches no one.

use ore_core::{Secret, Security, Server, ServerError};
use ore_imap::{Client, Private};
use ore_net::stream::{self, Secure};

use super::failure::{failure, sign_in_failure};
use super::link::{Dial, Way};
use crate::{Credentials, unreachable};

/// An account's IMAP server, signed in to with the password its credentials keep.
pub struct ImapServer {
    server: Server,
    credentials: Credentials,
    way: Way,
}

impl ImapServer {
    pub fn new(server: Server, credentials: Credentials) -> Self {
        Self { server, credentials, way: Way::default() }
    }

    /// The same server, reached over `way`.
    pub fn over(self, way: &Way) -> Self {
        Self { way: way.clone(), ..self }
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

    fn way(&self) -> &Way {
        &self.way
    }
}

/// `client`, signed in as `username` with `password`, told what the server offers them, and having
/// told it which program it is: some won't open a mailbox before (NetEase's 163.com and 126.com).
pub(crate) fn sign_in<S: Private>(
    mut client: Client<S>,
    username: &str,
    password: &Secret,
) -> Result<Client<S>, ServerError> {
    client.sign_in(username, password.expose()).map_err(sign_in_failure)?;
    // Asked before any other command: iCloud's front misreads the literals that come before it.
    client.capabilities().map_err(failure)?;
    client.identify("Ore", env!("CARGO_PKG_VERSION")).map_err(failure)?;
    Ok(client)
}

#[cfg(test)]
mod tests;
