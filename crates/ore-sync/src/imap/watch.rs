//! Watching an IMAP account: a connection of its own, one mailbox chosen to look at alone
//! (EXAMINE), and the server told to say what changes in it (IDLE). Mail arriving or going and
//! flags changed elsewhere are news of the mailbox's scope. The wait is renewed well before the
//! server or a router along the way lets go of a connection that has kept quiet. The watch's start
//! is news too: what came since the mailbox was last read is there already, and no wait tells of it.
//!
//! An IMAP connection waits on one mailbox. A server of folders is watched in its Inbox, where
//! mail arrives, and the rest are looked at now and then ([`Others`]): what leaves the Inbox on
//! another device goes somewhere, and until that is read again it shows nowhere. A server that
//! says how all of them stand in one command (LIST-STATUS) is asked between waits, any other once
//! something left the Inbox. One that has no IDLE is asked how its mailboxes stand alone. Gmail's
//! is watched in a way of its own ([`GmailImapWatch`](super::GmailImapWatch)).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ore_core::{MailboxRole, RemoteMailboxId, ServerError, SyncScope};
use ore_imap::{Client, Data, Private, Status, Statuses, Wait};
use ore_net::stream::{self, Hang};

use super::failure::failure;
use super::folders::{self, Naming};
use super::link::Dial;
use crate::session::mailbox_scopes;
use crate::{Pace, Timer, Unwatched, Watch, WatchHandle};

/// How long a quiet wait lasts before it is renewed: well inside the 30 minutes a server waits on
/// a client that says nothing, and short enough for the routers that forget a quiet connection.
const RENEW: Duration = Duration::from_secs(9 * 60);
/// How long a watch that asks as well as waits lets pass before it looks at whether it is wanted
/// sooner than it was, which nothing can tell it while it listens to its server: a person coming back
/// to Ore is told of what changed meanwhile as soon as one who never left.
pub(super) const STRETCH: Duration = Pace::CLOSE.wait();
/// How many times as long as another watch waits between questions one of folders does: what comes to
/// the Inbox it is told of.
const TURNS: u32 = 2;

/// A watch of an IMAP account's folders, reached through `D`.
pub struct ImapWatch<D: Dial> {
    dial: D,
    timer: Arc<dyn Timer>,
}

impl<D: Dial> ImapWatch<D> {
    /// A watch that connects once it starts, and knows by `timer` how long ago it asked.
    pub fn new(dial: D, timer: Arc<dyn Timer>) -> Self {
        Self { dial, timer }
    }
}

impl<D: Dial> Watch for ImapWatch<D>
where
    D::Connection: Wait + Hang,
{
    fn watch(&mut self, handle: &WatchHandle, news: &mut dyn FnMut(SyncScope)) -> Unwatched {
        watch_on(&mut self.dial, handle, |client| {
            if client.offers("IDLE") {
                follow(client, handle, &*self.timer, news)?
            } else {
                ask(client, handle, news)?
            }
            Ok(Unwatched::Stopped)
        })
    }
}

/// Watches as `follow` does, on a connection of the watch's own made with `dial`, which `handle`
/// hangs up once it stops the watch: why it ended.
pub(super) fn watch_on<D: Dial>(
    dial: &mut D,
    handle: &WatchHandle,
    follow: impl FnOnce(&mut Client<D::Connection>) -> Result<Unwatched, ServerError>,
) -> Unwatched
where
    D::Connection: Wait + Hang,
{
    if handle.is_stopped() {
        return Unwatched::Stopped;
    }
    let ended = dial.dial().and_then(|mut client| {
        let hang_up = client.connection().hang_up_handle();
        handle.hang_up_with(hang_up.map_err(|error| ServerError::Unavailable(stream::broke(&error)))?);
        client.capabilities().map_err(failure)?;
        follow(&mut client)
    });
    // A watch hung up on fails at what it waited on: it was stopped all the same.
    if handle.is_stopped() { Unwatched::Stopped } else { ended.unwrap_or_else(Unwatched::Failed) }
}

/// Tells `news` of each change in the Inbox, its start first, and of what a look at the others now
/// and then finds changed, until `handle` stops the watch.
fn follow<S: Private + Wait>(
    client: &mut Client<S>,
    handle: &WatchHandle,
    timer: &dyn Timer,
    news: &mut dyn FnMut(SyncScope),
) -> Result<(), ServerError> {
    let (inbox, mut others) = folders(client)?;
    others.look(client)?;
    client.examine(inbox.as_str().as_bytes()).map_err(failure)?;
    let scope = SyncScope::Mailbox(inbox);
    news(scope.clone());
    // When the others were last looked at: an Inbox that keeps having news doesn't put the next look off.
    let mut looked_at = timer.elapsed();
    let left = |looked_at: Duration| {
        let waited = timer.elapsed().saturating_sub(looked_at);
        handle.left(waited / TURNS).map(|left| left.saturating_mul(TURNS))
    };
    while !handle.is_stopped() {
        let heard = if others.at_once {
            client.idle_while(|| left(looked_at).map(|left| left.min(STRETCH)))
        } else {
            client.idle(RENEW)
        };
        let heard = heard.map_err(failure)?;
        if heard.iter().any(is_news) {
            news(scope.clone());
        }
        let went = heard.iter().any(|data| matches!(data, Data::Expunge(_) | Data::Vanished(_)));
        let is_due = others.at_once && left(looked_at).is_none();
        if (went || is_due) && handle.ask() {
            looked_at = timer.elapsed();
            let looked = others.look(client)?;
            looked.changed.into_iter().for_each(&mut *news);
            if looked.meanwhile.iter().any(is_news) {
                news(scope.clone());
            }
        }
    }
    Ok(())
}

/// Watches the folders of a server that doesn't say when anything changes by asking how they
/// stand, at the pace `handle` sets, until it is stopped or fails: one that can't say of all of
/// them at once, of its Inbox alone.
fn ask<S: Private>(
    client: &mut Client<S>,
    handle: &WatchHandle,
    news: &mut dyn FnMut(SyncScope),
) -> Result<(), ServerError> {
    let (inbox, mut asked) = folders(client)?;
    if !asked.at_once {
        asked.stood.clear();
    }
    asked.stood.push((inbox.clone(), None));
    asked.look(client)?;
    news(SyncScope::Mailbox(inbox));
    while handle.wait() {
        asked.look(client)?.changed.into_iter().for_each(&mut *news);
    }
    Ok(())
}

/// Mailboxes a watch doesn't wait on.
struct Others {
    /// Each with how it stood when last looked at: none until it is.
    stood: Vec<(RemoteMailboxId, Option<Status>)>,
    /// Whether how all of them stand is one question to their server.
    at_once: bool,
}

/// What a look at them found.
#[derive(Default)]
struct Looked {
    /// The scopes of those that changed since the last look: none at the first.
    changed: Vec<SyncScope>,
    /// What the server said meanwhile of the mailbox chosen.
    meanwhile: Vec<Data>,
}

impl Others {
    /// Looks at how they stand now.
    fn look<S: Private>(&mut self, client: &mut Client<S>) -> Result<Looked, ServerError> {
        if self.stood.is_empty() {
            return Ok(Looked::default());
        }
        let names: Vec<&[u8]> = self.stood.iter().map(|(mailbox, _)| mailbox.as_str().as_bytes()).collect();
        let Statuses { of, meanwhile } = client.statuses(&names).map_err(failure)?;
        let mut stand: HashMap<Vec<u8>, Status> = of.into_iter().map(|status| (status.name.clone(), status)).collect();
        let mut changed = Vec::new();
        for (mailbox, stood) in &mut self.stood {
            // One the server won't say of for now is held against how it stood before.
            let Some(stands) = stand.remove(mailbox.as_str().as_bytes()) else { continue };
            if stood.as_ref().is_some_and(|stood| *stood != stands) {
                changed.push(SyncScope::Mailbox(mailbox.clone()));
            }
            *stood = Some(stands);
        }
        Ok(Looked { changed, meanwhile })
    }
}

/// The Inbox, as the server spells it, and the other mailboxes sync reads: of a server that has to
/// be asked of each in turn, only those every account has, where most of what leaves the Inbox
/// goes.
fn folders<S: Private>(client: &mut Client<S>) -> Result<(RemoteMailboxId, Others), ServerError> {
    let naming = Naming::of(client);
    let mut listed = folders::mailboxes(client.list().map_err(failure)?, naming)?;
    let inbox = listed.iter().position(|mailbox| mailbox.role == MailboxRole::Inbox);
    let no_inbox = || ServerError::Garbled("The server listed no Inbox.".to_owned());
    let inbox = listed.remove(inbox.ok_or_else(no_inbox)?).id;
    let at_once = client.offers("LIST-STATUS");
    listed.retain(|mailbox| at_once || mailbox.role != MailboxRole::Custom);
    let others = mailbox_scopes(&listed).into_iter().filter_map(|scope| match scope {
        SyncScope::Mailbox(mailbox) => Some((mailbox, None)),
        SyncScope::Account => None,
    });
    Ok((inbox, Others { stood: others.collect(), at_once }))
}

/// Whether the server said that something changed in the mailbox chosen: mail came or went, or flags
/// changed.
pub(super) fn is_news(data: &Data) -> bool {
    matches!(data, Data::Exists(_) | Data::Expunge(_) | Data::Vanished(_) | Data::Fetch(_))
}

#[cfg(test)]
mod tests;
