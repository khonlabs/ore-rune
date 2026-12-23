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
//! is watched in All Mail, which holds what arrives and what is sent, and is news of the whole
//! account.

use std::collections::HashMap;
use std::time::Duration;

use ore_core::{MailboxRole, RemoteMailboxId, ServerError, SyncScope};
use ore_imap::{Client, Data, Private, Status, Statuses, Wait};
use ore_net::stream::{self, Hang};

use super::folders::{self, Naming};
use super::link::{Dial, failure};
use crate::session::mailbox_scopes;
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
    /// A watch of an account's folders, that connects once it starts.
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
        let watched = self.watched;
        let ended = self.dial.dial().and_then(|client| watch_on(client, watched, handle, news));
        // A watch hung up on fails at what it waited on: it was stopped all the same.
        if handle.is_stopped() { Unwatched::Stopped } else { ended.unwrap_or_else(Unwatched::Failed) }
    }
}

/// Watches `watched` on `client`'s connection until `handle` stops it, or it fails.
fn watch_on<S: Private + Wait + Hang>(
    mut client: Client<S>,
    watched: Watched,
    handle: &WatchHandle,
    news: &mut dyn FnMut(SyncScope),
) -> Result<Unwatched, ServerError> {
    client.capabilities().map_err(failure)?;
    if !client.offers("IDLE") {
        return match watched {
            Watched::Inbox => ask(client, handle, news),
            Watched::AllMail => Ok(Unwatched::Unsupported),
        };
    }
    let hang_up = client.connection().hang_up_handle();
    handle.hang_up_with(hang_up.map_err(|error| ServerError::Unavailable(stream::broke(&error)))?);
    let (mailbox, scope, mut others) = match watched {
        Watched::Inbox => {
            let (inbox, others) = folders(&mut client)?;
            (inbox.clone(), SyncScope::Mailbox(inbox), others)
        }
        Watched::AllMail => (all_mail(&mut client)?, SyncScope::Account, Others::none()),
    };
    others.look(&mut client)?;
    client.examine(mailbox.as_str().as_bytes()).map_err(failure)?;
    news(scope.clone());
    while !handle.is_stopped() {
        let wait = if others.at_once { handle.pace().wait() * 2 } else { RENEW };
        let heard = client.idle(wait).map_err(failure)?;
        if heard.iter().any(is_news) {
            news(scope.clone());
        }
        let left = heard.iter().any(|data| matches!(data, Data::Expunge(_)));
        if left || (others.at_once && heard.is_empty()) {
            let looked = others.look(&mut client)?;
            looked.changed.into_iter().for_each(&mut *news);
            if looked.meanwhile.iter().any(is_news) {
                news(scope.clone());
            }
        }
    }
    Ok(Unwatched::Stopped)
}

/// Watches the folders of a server that doesn't say when anything changes by asking how they
/// stand, at the pace `handle` sets, until it is stopped or fails: one that can't say of all of
/// them at once, of its Inbox alone.
fn ask<S: Private>(
    mut client: Client<S>,
    handle: &WatchHandle,
    news: &mut dyn FnMut(SyncScope),
) -> Result<Unwatched, ServerError> {
    let (inbox, mut asked) = folders(&mut client)?;
    if !asked.at_once {
        asked.stood.clear();
    }
    asked.stood.push((inbox.clone(), None));
    asked.look(&mut client)?;
    news(SyncScope::Mailbox(inbox));
    while handle.wait() {
        asked.look(&mut client)?.changed.into_iter().for_each(&mut *news);
    }
    Ok(Unwatched::Stopped)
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
    fn none() -> Self {
        Self { stood: Vec::new(), at_once: false }
    }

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
    let inbox = listed.remove(inbox.ok_or_else(|| unlisted("Inbox"))?).id;
    let at_once = client.offers("LIST-STATUS");
    listed.retain(|mailbox| at_once || mailbox.role != MailboxRole::Custom);
    let others = mailbox_scopes(&listed).into_iter().filter_map(|scope| match scope {
        SyncScope::Mailbox(mailbox) => Some((mailbox, None)),
        SyncScope::Account => None,
    });
    Ok((inbox, Others { stood: others.collect(), at_once }))
}

/// All Mail, as the server spells it in its list: the mailbox it marks for it (`\All`).
fn all_mail<S: Private>(client: &mut Client<S>) -> Result<RemoteMailboxId, ServerError> {
    let listed = client.list().map_err(failure)?;
    listed
        .into_iter()
        .filter(|item| item.attributes.iter().any(|attribute| attribute.eq_ignore_ascii_case("\\All")))
        .find_map(|item| String::from_utf8(item.name).ok())
        .map(RemoteMailboxId::new)
        .ok_or_else(|| unlisted("All Mail"))
}

fn unlisted(mailbox: &str) -> ServerError {
    ServerError::Garbled(format!("The server listed no {mailbox}."))
}

/// Whether the server said that something changed in the mailbox: mail came or went, or flags
/// changed.
fn is_news(data: &Data) -> bool {
    matches!(data, Data::Exists(_) | Data::Expunge(_) | Data::Fetch(_))
}

#[cfg(test)]
mod tests;
