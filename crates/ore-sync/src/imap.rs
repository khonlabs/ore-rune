//! The session of an account that keeps its mail on IMAP (RFC 3501), with what a server offers
//! beyond it used where it does: CONDSTORE for the flags changed since a pass, UIDPLUS for the
//! names a move or an upload gives, MOVE to move in one step, SPECIAL-USE for what each mailbox is
//! for. The server is read a mailbox at a time, each one by the UIDs its messages have there.
//!
//! A message's name holds its mailbox, so a move renames it: the new name comes back with the
//! call where the server says it, and otherwise the next syncs see it leave one mailbox and arrive
//! in the other. The session holds one connection, made when first needed, signed in by its
//! [`Dial`], and made again once when the server dropped the one it kept. A search reads a
//! mailbox at a time too, and lists only the hits Ore lacks; so does a search for the rest of a
//! conversation, by the Message-IDs it names.
//!
//! An IMAP account sends through its SMTP server ([`ImapTransport`]), which keeps no copy of what
//! it sends: the transport files each copy in Sent over a connection of its own. The server says
//! what changes in the Inbox over another ([`ImapWatch`]).
//!
//! Gmail's IMAP server shows labels as folders, the same message in each: a Gmail account signed
//! in to with an app password has a session of its own, which reads it whole by Gmail's extension
//! to IMAP ([`GmailImapSession`]).

mod changing;
mod dial;
mod failure;
mod folders;
mod gmail;
mod link;
mod names;
mod outline;
mod pass;
mod reading;
#[cfg(test)]
mod real;
mod searching;
mod surveying;
#[cfg(test)]
pub(crate) mod testing;
mod threads;
mod watch;

use ore_core::{
    Call, ChangeSet, DraftSave, Receipt, RemoteMailbox, RemoteMailboxId, RemoteRef, SavedCopy, SearchHits, SearchPage,
    ServerError, ServerSearch, Survey, SyncScope, SyncState, ThreadSearch,
};
use ore_mime::builder::Built;

pub use dial::ImapServer;
#[cfg(test)]
pub(crate) use dial::sign_in;
pub use gmail::{GmailImapSession, GmailImapTransport, GmailImapWatch};
use link::Link;
pub use link::{Dial, Way};
use pass::Settled;
pub use watch::ImapWatch;

use crate::session::mailbox_scopes;
use crate::smtp::{self, Submission};
use crate::{Answered, SendError, Session, Sought, Transport};

/// A session with an IMAP server, reached through `D`.
pub struct ImapSession<D: Dial> {
    link: Link<D>,
    settled: Settled,
}

impl<D: Dial> ImapSession<D> {
    /// A session that connects with its first call.
    pub fn new(dial: D) -> Self {
        Self { link: Link::new(dial), settled: Settled::default() }
    }
}

impl<D: Dial> Session for ImapSession<D> {
    fn mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, ServerError> {
        self.link.call(|link, _| {
            let mut mailboxes = link.mailboxes()?;
            mailboxes.extend(link.missing(&mailboxes)?);
            Ok(mailboxes)
        })
    }

    fn scopes(&self, mailboxes: &[RemoteMailbox]) -> Vec<SyncScope> {
        mailbox_scopes(mailboxes)
    }

    fn sync(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        let SyncScope::Mailbox(mailbox) = scope else {
            return Err(ServerError::Refused("An IMAP server is read a mailbox at a time.".to_owned()));
        };
        self.link.call(|link, _| reading::sync(link, &mut self.settled, mailbox, state))
    }

    fn older(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        let SyncScope::Mailbox(mailbox) = scope else {
            return Err(ServerError::Refused("An IMAP server is read a mailbox at a time.".to_owned()));
        };
        self.link.call(|link, _| reading::older(link, mailbox, state))
    }

    fn perform(&mut self, call: &Call) -> Answered {
        match self.link.call(|link, again| changing::perform(link, call, again || call.tries > 1)) {
            Ok(each) => Answered { each, rest: None },
            Err(why) => Answered { each: Vec::new(), rest: Some(why) },
        }
    }

    fn save_draft(&mut self, save: &DraftSave, message: &Built) -> Result<SavedCopy, ServerError> {
        self.link.call(|link, again| changing::save_draft(link, save, message, again)).map(SavedCopy::from)
    }

    fn refetch(&mut self, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
        self.link.call(|link, _| reading::refetch(link, references))
    }

    fn survey(&mut self, state: &SyncState) -> Result<Option<Survey>, ServerError> {
        self.link.call(|link, _| surveying::survey(link, state).map(Some))
    }

    fn source(&mut self, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
        self.link.call(|link, _| reading::source(link, reference))
    }

    fn search(&mut self, search: &ServerSearch, found: &mut dyn FnMut(SearchHits)) -> Result<SearchPage, ServerError> {
        self.link.call(|link, _| searching::search(link, search, found))
    }

    fn search_thread(&mut self, thread: &ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
        self.link.call(|link, _| threads::search_thread(link, thread))
    }
}

/// What sends an IMAP account's mail: its SMTP server, reached through `S`, delivers each message,
/// and the copy its sender keeps is filed in Sent on its IMAP server, reached through `D`. The
/// IMAP connection is made when a copy is first filed, and kept for the next.
pub struct ImapTransport<S: Submission, D: Dial> {
    submission: S,
    link: Link<D>,
}

impl<S: Submission, D: Dial> ImapTransport<S, D> {
    /// A transport that connects with its first message.
    pub fn new(submission: S, dial: D) -> Self {
        Self { submission, link: Link::new(dial) }
    }
}

impl<S: Submission, D: Dial> Transport for ImapTransport<S, D> {
    fn find_sent(&mut self, sought: &Sought) -> Result<Option<Receipt>, ServerError> {
        // Only a server that files what it sends after all, or a copy Ore filed, is there to find.
        let unlisted = || ServerError::Refused("The server lists no Sent mailbox.".to_owned());
        let sent = sought.sent.as_ref().ok_or_else(unlisted)?;
        let filed = self.link.call(|link, _| changing::filed(link, sent, &sought.message_id))?;
        let message_id = sought.message_id.clone();
        Ok(filed.map(|filed| Receipt { message_id, kept_as: Some(filed.reference()) }))
    }

    fn send(&mut self, message: &Built) -> Result<Option<RemoteRef>, SendError> {
        smtp::submit(&mut self.submission, message).map(|()| None)
    }

    fn file_sent(&mut self, message: &Built, sent: &RemoteMailboxId) -> Result<(), ServerError> {
        self.link.call(|link, _| changing::file_sent(link, sent, &message.senders_copy()))
    }
}

#[cfg(test)]
mod tests;
