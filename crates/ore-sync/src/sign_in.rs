//! Signing in to an account's servers before it is added, or with a new password before it is
//! kept ([`sign_in`]): IMAP first, then SMTP, each as every username the trial names, in turn. The
//! first username a server takes is the one the account keeps. A server that turns one down is
//! tried as the next; anything else (the server out of reach, an answer that makes no sense) ends
//! the trial, as no other username would change it. Each connection is closed politely once it
//! has signed in: the account's own worker makes its own.

use ore_core::adding::{NotSignedIn, Trial, Tries};
use ore_core::{Protocol, Server, ServerError, Servers};

use crate::Credentials;
use crate::imap::{Dial, ImapServer};
use crate::smtp::{SmtpServer, Submission};

/// Signs in to `trial`'s servers with the password `credentials` give: the servers as they took
/// it, or which of them didn't, and why.
pub fn sign_in(trial: &Trial, credentials: &Credentials) -> Result<Servers, NotSignedIn> {
    check(
        trial,
        |server| ImapServer::new(server, credentials.clone()),
        |server| SmtpServer::new(server, credentials.clone()),
    )
}

/// [`sign_in`], each server reached through what `imap` and `smtp` make of it.
pub(crate) fn check<D: Dial, S: Submission>(
    trial: &Trial,
    mut imap: impl FnMut(Server) -> D,
    mut smtp: impl FnMut(Server) -> S,
) -> Result<Servers, NotSignedIn> {
    let imap = first_taken(&trial.imap, Protocol::Imap, |server| imap(server).dial().map(ore_imap::Client::log_out))?;
    let smtp = first_taken(&trial.smtp, Protocol::Smtp, |server| smtp(server).dial().map(ore_smtp::Client::quit))?;
    Ok(Servers { imap, smtp })
}

/// The first of `tries` that `sign_in` signs in to, or why none did.
fn first_taken(
    tries: &Tries,
    protocol: Protocol,
    mut sign_in: impl FnMut(Server) -> Result<(), ServerError>,
) -> Result<Server, NotSignedIn> {
    let mut refused = None;
    for server in tries.each() {
        match sign_in(server.clone()) {
            Ok(()) => return Ok(server),
            Err(error @ ServerError::SignInRefused(_)) => refused = Some(error),
            Err(error) => return Err(NotSignedIn { protocol, error }),
        }
    }
    let error = refused.unwrap_or_else(|| ServerError::SignInRefused("No username was tried.".to_owned()));
    Err(NotSignedIn { protocol, error })
}

#[cfg(test)]
mod tests;
