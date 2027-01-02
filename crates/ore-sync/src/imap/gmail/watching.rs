//! Hearing that a Gmail account changed, over IMAP. The watch waits in All Mail (IDLE), which holds
//! what arrives and what is sent, so that is told of as it happens. Of the rest Gmail says nothing
//! there: what comes to Trash or Spam, and at times a flag or a label changed elsewhere. So the
//! watch asks as well, on the same connection, at the pace it is given: how each folder mail is read
//! from stands. All its news is of the whole account, the one scope the session reads.
//!
//! What Gmail told of itself moves All Mail's numbers too, and is told of again when the watch next
//! asks. That second reading takes in what Gmail counted before it showed it, which would otherwise
//! wait for the next full pass.

use std::sync::Arc;

use ore_core::{RemoteMailboxId, ServerError, SyncScope};
use ore_imap::{Client, Error, Private, Selected, Status, Wait};
use ore_net::stream::Hang;

use super::super::failure::failure;
use super::super::link::Dial;
use super::super::watch::{STRETCH, is_news, watch_on};
use super::places::{Folder, Places};
use crate::{Timer, Unwatched, Watch, WatchHandle};

/// A watch of a Gmail account on Gmail's IMAP server, reached through `D`.
pub struct GmailImapWatch<D: Dial> {
    dial: D,
    timer: Arc<dyn Timer>,
}

impl<D: Dial> GmailImapWatch<D> {
    /// A watch that connects once it starts, and knows by `timer` how long ago it asked.
    pub fn new(dial: D, timer: Arc<dyn Timer>) -> Self {
        Self { dial, timer }
    }
}

impl<D: Dial> Watch for GmailImapWatch<D>
where
    D::Connection: Wait + Hang,
{
    fn watch(&mut self, handle: &WatchHandle, news: &mut dyn FnMut(SyncScope)) -> Unwatched {
        watch_on(&mut self.dial, handle, |client| {
            if !client.offers("IDLE") {
                return Ok(Unwatched::Unsupported);
            }
            let places = Places::of(client.list().map_err(failure)?)?;
            follow(client, &places.folders(), handle, &*self.timer, &mut || news(SyncScope::Account))?;
            Ok(Unwatched::Stopped)
        })
    }
}

/// Tells `news` each time any of `folders` changes, its start first, until `handle` stops the watch.
fn follow<S: Private + Wait>(
    client: &mut Client<S>,
    folders: &[(Folder, RemoteMailboxId)],
    handle: &WatchHandle,
    timer: &dyn Timer,
    news: &mut dyn FnMut(),
) -> Result<(), ServerError> {
    let mut stood = standings(client, folders)?;
    let mut asked_at = timer.elapsed();
    let left = |asked_at| handle.left(timer.elapsed().saturating_sub(asked_at));
    news();
    while !handle.is_stopped() {
        let said = client.idle_while(|| left(asked_at).map(|left| left.min(STRETCH)));
        let mut changed = said.map_err(failure)?.iter().any(is_news);
        if left(asked_at).is_none() && handle.ask() {
            let stand = standings(client, folders)?;
            changed |= stand != stood;
            stood = stand;
            asked_at = timer.elapsed();
        }
        if changed {
            news();
        }
    }
    Ok(())
}

/// How each of `folders` stands: none for Trash or Spam while Gmail won't say. All Mail, which IMAP
/// has no server say it of while it is the one waited in, is chosen again instead: last, so that
/// whatever changes there from then on is told of in the wait that follows.
fn standings<S: Private>(
    client: &mut Client<S>,
    folders: &[(Folder, RemoteMailboxId)],
) -> Result<Vec<Option<Status>>, ServerError> {
    let stands = |(folder, mailbox): &(Folder, RemoteMailboxId)| {
        let name = mailbox.as_str().as_bytes();
        match folder {
            Folder::All => client.examine(name).map(|chosen| Some(as_chosen(name, &chosen))).map_err(failure),
            Folder::Trash | Folder::Spam => client.status(name).map_or_else(unsaid, |status| Ok(Some(status))),
        }
    };
    folders.iter().rev().map(stands).collect()
}

/// How the folder called `name` stood as it was `chosen`, as Gmail says it of one that isn't.
fn as_chosen(name: &[u8], chosen: &Selected) -> Status {
    Status {
        name: name.to_vec(),
        messages: Some(chosen.exists),
        unseen: None,
        uid_next: chosen.uid_next,
        uid_validity: Some(chosen.uid_validity),
        highest_modseq: chosen.highest_modseq,
        append_limit: None,
    }
}

/// What a folder Gmail wouldn't say how it stands comes to, turned down with `error`: nothing known
/// of it, while Gmail talks to Ore still.
fn unsaid(error: Error) -> Result<Option<Status>, ServerError> {
    let turned_down = matches!(error, Error::Refused(_) | Error::Rejected(_));
    match failure(error) {
        ServerError::Refused(_) | ServerError::Unavailable(_) if turned_down => Ok(None),
        error => Err(error),
    }
}

#[cfg(test)]
mod tests;
