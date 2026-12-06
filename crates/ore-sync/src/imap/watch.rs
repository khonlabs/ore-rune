//! Watching an IMAP account's Inbox: a connection of its own, the Inbox chosen to look at alone
//! (EXAMINE), and the server told to say what changes in it (IDLE). Mail arriving or going and
//! flags changed elsewhere are news of the Inbox's scope. The wait is renewed well before the
//! server or a router along the way lets go of a connection that has kept quiet.
//!
//! Only the Inbox is watched: an IMAP connection waits on one mailbox, and mail arrives there.
//! What changes in the others waits for the next full pass.

use std::time::Duration;

use ore_core::{RemoteMailboxId, ServerError, SyncScope};
use ore_imap::{Client, Data, Error, Private, Wait};
use ore_net::stream::{self, Hang};

use super::link::{Dial, failure};
use crate::{Stop, Unwatched, Watch};

/// How long a quiet wait lasts before it is renewed: well inside the 30 minutes a server waits on
/// a client that says nothing, and short enough for the routers that forget a quiet connection.
const RENEW: Duration = Duration::from_secs(9 * 60);

/// A watch of an IMAP account's Inbox, reached through `D`.
pub struct ImapWatch<D: Dial> {
    dial: D,
}

impl<D: Dial> ImapWatch<D> {
    /// A watch that connects once it starts.
    pub fn new(dial: D) -> Self {
        Self { dial }
    }
}

impl<D: Dial> Watch for ImapWatch<D>
where
    D::Connection: Wait + Hang,
{
    fn watch(&mut self, stop: &Stop, news: &mut dyn FnMut(SyncScope)) -> Unwatched {
        if stop.is_stopped() {
            return Unwatched::Stopped;
        }
        let ended = match self.dial.dial() {
            Ok(client) => watch_inbox(client, stop, news),
            Err(error) => Unwatched::Failed(error),
        };
        // A watch hung up on fails at what it waited on: it was stopped all the same.
        if stop.is_stopped() { Unwatched::Stopped } else { ended }
    }
}

/// Watches the Inbox on `client`'s connection until `stop` hangs it up, or it fails.
fn watch_inbox<S: Private + Wait + Hang>(
    mut client: Client<S>,
    stop: &Stop,
    news: &mut dyn FnMut(SyncScope),
) -> Unwatched {
    match client.connection().hang_up_handle() {
        Ok(hang_up) => stop.hang_up_with(hang_up),
        Err(error) => return Unwatched::Failed(ServerError::Unavailable(stream::broke(&error))),
    }
    let failed = |error: Error| Unwatched::Failed(failure(error));
    if let Err(error) = client.capabilities() {
        return failed(error);
    }
    if !client.offers("IDLE") {
        return Unwatched::Unsupported;
    }
    let inbox = match inbox(&mut client) {
        Ok(inbox) => inbox,
        Err(error) => return failed(error),
    };
    if let Err(error) = client.examine(inbox.as_str().as_bytes()) {
        return failed(error);
    }
    let scope = SyncScope::Mailbox(inbox);
    while !stop.is_stopped() {
        match client.idle(RENEW) {
            Ok(heard) if heard.iter().any(is_news) => news(scope.clone()),
            Ok(_) => {}
            Err(error) => return failed(error),
        }
    }
    Unwatched::Stopped
}

/// The Inbox, as the server spells it in its list: as the session's listing names it.
fn inbox<S: Private>(client: &mut Client<S>) -> Result<RemoteMailboxId, Error> {
    let listed = client.list_matching(b"INBOX")?;
    listed
        .into_iter()
        .filter_map(|item| String::from_utf8(item.name).ok())
        .find(|name| name.eq_ignore_ascii_case("INBOX"))
        .map(RemoteMailboxId::new)
        .ok_or_else(|| Error::Garbled("The server listed no Inbox.".to_owned()))
}

/// Whether the server said that something changed in the mailbox: mail came or went, or flags
/// changed.
fn is_news(data: &Data) -> bool {
    matches!(data, Data::Exists(_) | Data::Expunge(_) | Data::Fetch(_))
}

#[cfg(test)]
mod tests;
