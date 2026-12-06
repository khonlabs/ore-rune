//! The session of an account that keeps its mail on IMAP (RFC 3501), with what a server offers
//! beyond it used where it does: CONDSTORE for the flags changed since a pass, UIDPLUS for the
//! names a move or an upload gives, MOVE to move in one step, SPECIAL-USE for what each mailbox is
//! for. The server is read a mailbox at a time, each one by the UIDs its messages have there.
//!
//! A message's name holds its mailbox, so a move renames it: the new name comes back with the
//! call where the server says it, and otherwise the next syncs see it leave one mailbox and arrive
//! in the other. The session holds one connection, made when first needed, signed in by its
//! [`Dial`], and made again once when the server dropped the one it kept.

mod changing;
mod dial;
mod folders;
mod link;
mod names;
mod outline;
mod reading;
#[cfg(test)]
mod testing;

use ore_core::{Call, ChangeSet, DraftSave, RemoteMailbox, RemoteRef, ServerError, SyncScope, SyncState};

pub use dial::ImapServer;
pub use link::Dial;
use link::Link;

use crate::{Session, Synced};

/// A session with an IMAP server, reached through `D`.
pub struct ImapSession<D: Dial> {
    link: Link<D>,
}

impl<D: Dial> ImapSession<D> {
    /// A session that connects with its first call.
    pub fn new(dial: D) -> Self {
        Self { link: Link::new(dial) }
    }
}

impl<D: Dial> Session for ImapSession<D> {
    fn mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, ServerError> {
        let listed = self.link.call(|link, _| link.run(|client| client.list()))?;
        folders::mailboxes(listed)
    }

    fn scopes(&self, mailboxes: &[RemoteMailbox]) -> Vec<SyncScope> {
        folders::scopes(mailboxes)
    }

    fn sync(&mut self, scope: &SyncScope, state: &SyncState) -> Result<Synced, ServerError> {
        let SyncScope::Mailbox(mailbox) = scope else {
            return Err(ServerError::Refused("An IMAP server is read a mailbox at a time.".to_owned()));
        };
        self.link.call(|link, _| reading::sync(link, mailbox, state))
    }

    fn perform(&mut self, call: &Call) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
        self.link.call(|link, again| changing::perform(link, call, again || call.tries > 1))
    }

    fn save_draft(&mut self, save: &DraftSave, source: &[u8]) -> Result<RemoteRef, ServerError> {
        self.link.call(|link, _| changing::save_draft(link, save, source))
    }

    fn refetch(&mut self, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
        self.link.call(|link, _| reading::refetch(link, references))
    }

    fn source(&mut self, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
        self.link.call(|link, _| reading::source(link, reference))
    }
}

#[cfg(test)]
mod tests;
