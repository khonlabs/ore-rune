//! Reaching an account's IMAP server over the network: TCP, made private from the first byte or
//! with STARTTLS before anything else is said, then signed in with the account's password. The
//! password is read before the server is reached, so an account that has none kept reaches no one.

use ore_core::{Secret, Security, Server, ServerError};
use ore_imap::{Client, Code, Error, Private, State};
use ore_net::stream::{self, Secure};

use super::link::{Dial, Way, failure};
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

/// `client`, signed in as `username` with `password`, and told what the server offers them. A
/// server that says no turned the credentials down, unless it says it can't sign anyone in for now
/// ([`is_passing`]).
pub(super) fn sign_in<S: Private>(
    mut client: Client<S>,
    username: &str,
    password: &Secret,
) -> Result<Client<S>, ServerError> {
    match client.sign_in(username, password.expose()) {
        Ok(()) => {}
        Err(Error::Refused(state)) if is_passing(&state) => return Err(passing(Error::Refused(state))),
        Err(Error::Refused(state)) => {
            return Err(ServerError::SignInRefused(Error::Refused(state).to_string()));
        }
        Err(error) => return Err(failure(error)),
    }
    // Asked before any other command: iCloud's front misreads the literals that come before it.
    client.capabilities().map_err(failure)?;
    Ok(client)
}

/// Whether `state`, a server's no to signing in, says that it can't sign the account in for now:
/// by its code, or in the words servers without one have for it. Taken for a turned-down password,
/// it would stop the account until the person signed in anew, for nothing.
fn is_passing(state: &State) -> bool {
    match &state.code {
        Some(Code::Unavailable | Code::Limit) => true,
        Some(Code::SignInRefused) => false,
        _ => {
            let said = state.text.to_ascii_lowercase();
            PASSING.iter().any(|words| said.contains(words))
        }
    }
}

/// What servers say of a no that passes, in lower case.
const PASSING: [&str; 6] = ["too many", "simultaneous", "temporar", "try again later", "unavailable", "server busy"];

/// A no to signing in that passes, as what it comes to.
fn passing(error: Error) -> ServerError {
    match failure(error) {
        ServerError::Refused(why) => ServerError::Unavailable(why),
        error => error,
    }
}

#[cfg(test)]
mod tests;
