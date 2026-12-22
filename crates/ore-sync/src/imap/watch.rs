//! Watching an IMAP account: a connection of its own, one mailbox chosen to look at alone
//! (EXAMINE), and the server told to say what changes in it (IDLE). Mail arriving or going and
//! flags changed elsewhere are news of the mailbox's scope. The wait is renewed well before the
//! server or a router along the way lets go of a connection that has kept quiet. The watch's start
//! is news too: what came since the mailbox was last read is there already, and no wait tells of it.
//!
//! An IMAP connection waits on one mailbox. A server of folders is watched in its Inbox, where
//! mail arrives: what changes in the others waits for the next full pass. Gmail's is watched in
//! All Mail, which holds what arrives and what is sent, and is news of the whole account.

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

/// A watch of an IMAP account, reached through `D`.
pub struct ImapWatch<D: Dial> {
    dial: D,
    watched: Watched,
}

/// The mailbox a watch waits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Watched {
    /// The Inbox, news of its own scope.
    Inbox,
    /// All Mail, news of the whole account (Gmail's).
    AllMail,
}

impl<D: Dial> ImapWatch<D> {
    /// A watch of the Inbox, that connects once it starts.
    pub fn new(dial: D) -> Self {
        Self { dial, watched: Watched::Inbox }
    }

    /// A watch of All Mail, Gmail's, that connects once it starts.
    pub fn all_mail(dial: D) -> Self {
        Self { dial, watched: Watched::AllMail }
    }
}

impl<D: Dial> Watch for ImapWatch<D>
where
    D::Connection: Wait + Hang,
{
    fn watch(&mut self, handle: &WatchHandle, news: &mut dyn FnMut(SyncScope)) -> Unwatched {
        if handle.is_stopped() {
            return Unwatched::Stopped;
        }
        let ended = match self.dial.dial() {
            Ok(client) => watch_on(client, self.watched, handle, news),
            Err(error) => Unwatched::Failed(error),
        };
        // A watch hung up on fails at what it waited on: it was stopped all the same.
        if handle.is_stopped() { Unwatched::Stopped } else { ended }
    }
}

/// Watches `watched` on `client`'s connection until `stop` hangs it up, or it fails.
fn watch_on<S: Private + Wait + Hang>(
    mut client: Client<S>,
    watched: Watched,
    handle: &WatchHandle,
    news: &mut dyn FnMut(SyncScope),
) -> Unwatched {
    match client.connection().hang_up_handle() {
        Ok(hang_up) => handle.hang_up_with(hang_up),
        Err(error) => return Unwatched::Failed(ServerError::Unavailable(stream::broke(&error))),
    }
    let failed = |error: Error| Unwatched::Failed(failure(error));
    if let Err(error) = client.capabilities() {
        return failed(error);
    }
    if !client.offers("IDLE") {
        return Unwatched::Unsupported;
    }
    let found = match watched {
        Watched::Inbox => inbox(&mut client).map(|inbox| (inbox.clone(), SyncScope::Mailbox(inbox))),
        Watched::AllMail => all_mail(&mut client).map(|all_mail| (all_mail, SyncScope::Account)),
    };
    let (mailbox, scope) = match found {
        Ok(found) => found,
        Err(error) => return failed(error),
    };
    if let Err(error) = client.examine(mailbox.as_str().as_bytes()) {
        return failed(error);
    }
    news(scope.clone());
    while !handle.is_stopped() {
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

/// All Mail, as the server spells it in its list: the mailbox it marks for it (`\All`).
fn all_mail<S: Private>(client: &mut Client<S>) -> Result<RemoteMailboxId, Error> {
    let listed = client.list()?;
    listed
        .into_iter()
        .filter(|item| item.attributes.iter().any(|attribute| attribute.eq_ignore_ascii_case("\\All")))
        .find_map(|item| String::from_utf8(item.name).ok())
        .map(RemoteMailboxId::new)
        .ok_or_else(|| Error::Garbled("The server listed no All Mail.".to_owned()))
}

/// Whether the server said that something changed in the mailbox: mail came or went, or flags
/// changed.
fn is_news(data: &Data) -> bool {
    matches!(data, Data::Exists(_) | Data::Expunge(_) | Data::Fetch(_))
}

#[cfg(test)]
mod tests;
