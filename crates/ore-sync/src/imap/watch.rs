//! Watching an IMAP account: a connection of its own, one mailbox chosen to look at alone
//! (EXAMINE), and the server told to say what changes in it (IDLE). Mail arriving or going and
//! flags changed elsewhere are news of the mailbox's scope. The wait is renewed well before the
//! server or a router along the way lets go of a connection that has kept quiet. The watch's start
//! is news too: what came since the mailbox was last read is there already, and no wait tells of it.
//!
//! An IMAP connection waits on one mailbox. A server of folders is watched in its Inbox, where
//! mail arrives: what changes in the others waits for the next full pass. Gmail's is watched in a
//! way of its own ([`GmailImapWatch`](super::GmailImapWatch)).

use std::time::Duration;

use ore_core::{RemoteMailboxId, ServerError, SyncScope};
use ore_imap::{Client, Data, Error, Private, Wait};
use ore_net::stream::{self, Hang};

use super::failure::failure;
use super::link::Dial;
use crate::{Unwatched, Watch, WatchHandle};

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
    fn watch(&mut self, handle: &WatchHandle, news: &mut dyn FnMut(SyncScope)) -> Unwatched {
        watch_on(&mut self.dial, handle, |client| follow_inbox(client, handle, news).map_err(failure))
    }
}

/// Watches as `follow` does, on a connection of the watch's own made with `dial`, which `handle`
/// hangs up once it stops the watch: why it ended. A server that doesn't say what changes isn't
/// watched.
pub(super) fn watch_on<D: Dial>(
    dial: &mut D,
    handle: &WatchHandle,
    follow: impl FnOnce(&mut Client<D::Connection>) -> Result<(), ServerError>,
) -> Unwatched
where
    D::Connection: Wait + Hang,
{
    if handle.is_stopped() {
        return Unwatched::Stopped;
    }
    let watched = dial.dial().and_then(|mut client| {
        let hang_up = client.connection().hang_up_handle();
        handle.hang_up_with(hang_up.map_err(|error| ServerError::Unavailable(stream::broke(&error)))?);
        client.capabilities().map_err(failure)?;
        if !client.offers("IDLE") {
            return Ok(Unwatched::Unsupported);
        }
        follow(&mut client).map(|()| Unwatched::Stopped)
    });
    // A watch hung up on fails at what it waited on: it was stopped all the same.
    if handle.is_stopped() { Unwatched::Stopped } else { watched.unwrap_or_else(Unwatched::Failed) }
}

/// Tells `news` of each change in the Inbox, its start first, until `handle` stops the watch.
fn follow_inbox<S: Private + Wait>(
    client: &mut Client<S>,
    handle: &WatchHandle,
    news: &mut dyn FnMut(SyncScope),
) -> Result<(), Error> {
    let inbox = inbox(client)?;
    client.examine(inbox.as_str().as_bytes())?;
    let scope = SyncScope::Mailbox(inbox);
    news(scope.clone());
    while !handle.is_stopped() {
        if client.idle(RENEW)?.iter().any(is_news) {
            news(scope.clone());
        }
    }
    Ok(())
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

/// Whether the server said that something changed in the mailbox chosen: mail came or went, or flags
/// changed.
pub(super) fn is_news(data: &Data) -> bool {
    matches!(data, Data::Exists(_) | Data::Expunge(_) | Data::Fetch(_))
}

#[cfg(test)]
mod tests;
