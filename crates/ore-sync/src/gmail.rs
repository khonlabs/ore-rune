//! Gmail, through Google's API: the session, transport and watch of an account kept there, which
//! people sign in to with the client Ore is at Google ([`crate::google::client`]).
//!
//! The account is read whole, as one scope: Gmail numbers every change it keeps a history of, and
//! the cursor holds how far Ore has read it ([`reading`]). Each label is a mailbox, and a message
//! is in each it carries ([`labels`]), and under the Inbox's tab Gmail has it under ([`categories`]); a change puts labels on and takes them off ([`changing`]).
//! Gmail keeps drafts and sends mail itself, filing what it sends in Sent, from the addresses it
//! lets the account send as ([`senders`]). A search is Gmail's own ([`searching`]), and so is the
//! conversation a message is in, which Gmail gives whole ([`threads`]). Every request carries the
//! account's access token ([`api`]), and those for many messages go in batches ([`batch`]). Gmail
//! says what changes only through Google's messaging service, which a desktop app has no way to
//! hear: the account's watch asks Gmail how far its history has come instead, every so often
//! ([`watching`]).

mod api;
mod batch;
mod categories;
mod changing;
mod labels;
mod messages;
pub(crate) mod query;
mod reading;
mod searching;
mod senders;
#[cfg(test)]
pub(crate) mod testing;
mod threads;
mod watching;

use std::sync::Arc;

use ore_core::{
    Call, ChangeSet, DraftSave, RemoteMailbox, RemoteMailboxId, RemoteRef, SearchHits, SearchPage, SenderAlias,
    ServerError, ServerSearch, SyncScope, SyncState, ThreadSearch, same_email,
};
use ore_mime::builder::Built;
use ore_net::Http;
use ore_oauth::AccessTokens;

use crate::{SendError, Session, Timer, Transport};
use api::Api;
use labels::{Label, Places};
use reading::Cursor;
pub use watching::GmailWatch;
use watching::Heard;

/// An account kept on Gmail: what its sessions, transport and watch ask Gmail's API through,
/// carrying one access token and spending from one allowance of the account's quota between them,
/// how far its history has been heard of, and the account's own address.
#[derive(Clone)]
pub struct GmailAccount {
    api: Api,
    heard: Heard,
    address: String,
}

impl GmailAccount {
    /// The account at `address`, whose requests go through `http` with the access tokens
    /// `tokens` hands out, keeping to the account's quota at Gmail by `timer`.
    pub fn new(http: Arc<dyn Http>, tokens: Arc<AccessTokens>, timer: Arc<dyn Timer>, address: String) -> Self {
        Self { api: Api::new(http, tokens, timer), heard: Heard::default(), address }
    }

    /// A session with the account. Making one does no work: it asks Gmail with its first call.
    pub fn session(&self) -> GmailSession {
        GmailSession { api: self.api.clone(), heard: self.heard.clone(), labels: None }
    }

    /// What sends the account's mail.
    pub fn transport(&self) -> GmailTransport {
        GmailTransport { api: self.api.clone(), address: self.address.clone() }
    }

    /// A watch of the account, which tells of what changed since its sessions last read it.
    /// Making one does no work: it asks Gmail a while after it starts.
    pub fn watch(&self) -> GmailWatch {
        GmailWatch::new(self.api.clone(), self.heard.clone())
    }
}

/// A session with a Gmail account.
pub struct GmailSession {
    api: Api,
    /// How far the account's history has been heard of, which each read moves on.
    heard: Heard,
    /// The labels Gmail listed last, read when first needed: which of a message's labels file it,
    /// and every one a message moved is taken out of. Read again with the mailboxes.
    labels: Option<Vec<Label>>,
}

impl GmailSession {
    fn labels(&mut self) -> Result<&[Label], ServerError> {
        let labels = match self.labels.take() {
            Some(labels) => labels,
            None => labels::list(&self.api)?,
        };
        Ok(self.labels.insert(labels))
    }

    fn places(&mut self) -> Result<Places, ServerError> {
        Ok(Places::of(self.labels()?))
    }
}

/// Refuses a scope other than the whole account, the one a Gmail session reads by.
fn whole(scope: &SyncScope) -> Result<(), ServerError> {
    match scope {
        SyncScope::Account => Ok(()),
        SyncScope::Mailbox(_) => Err(ServerError::Refused("Gmail is read as a whole account.".to_owned())),
    }
}

impl Session for GmailSession {
    fn mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, ServerError> {
        let listed = labels::list(&self.api)?;
        let mailboxes = labels::mailboxes(&listed)?;
        self.labels = Some(listed);
        Ok(mailboxes)
    }

    fn scopes(&self, _: &[RemoteMailbox]) -> Vec<SyncScope> {
        vec![SyncScope::Account]
    }

    fn senders(&mut self) -> Result<Option<Vec<SenderAlias>>, ServerError> {
        senders::aliases(&self.api).map(Some)
    }

    fn sync(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        whole(scope)?;
        let places = self.places()?;
        let changes = reading::sync(&self.api, &places, state)?;
        if let Some(cursor) = changes.cursor.as_ref().and_then(Cursor::of) {
            self.heard.read_to(cursor.history);
        }
        Ok(changes)
    }

    fn older(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        whole(scope)?;
        let places = self.places()?;
        reading::older(&self.api, &places, state)
    }

    fn perform(&mut self, call: &Call) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
        let api = self.api.clone();
        changing::perform(&api, self.labels()?, call)?;
        // Gmail never renames a message.
        Ok(Vec::new())
    }

    fn save_draft(&mut self, save: &DraftSave, source: &[u8]) -> Result<RemoteRef, ServerError> {
        changing::save_draft(&self.api, save, source)
    }

    fn refetch(&mut self, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
        let places = self.places()?;
        Ok(vec![reading::refetch(&self.api, &places, references)?])
    }

    fn source(&mut self, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
        reading::source(&self.api, reference)
    }

    fn search(&mut self, search: &ServerSearch, found: &mut dyn FnMut(SearchHits)) -> Result<SearchPage, ServerError> {
        let places = self.places()?;
        searching::search(&self.api, &places, search, found)
    }

    fn search_thread(&mut self, thread: &ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
        let places = self.places()?;
        threads::search_thread(&self.api, &places, thread)
    }
}

/// What sends a Gmail account's mail: Gmail itself, which keeps what it sends in Sent.
pub struct GmailTransport {
    api: Api,
    /// The account's own address, which Gmail always sends from.
    address: String,
}

impl Transport for GmailTransport {
    fn send(&mut self, message: &Built) -> Result<Option<RemoteRef>, SendError> {
        // Asked before anything goes, so that a failure turns the message back whole.
        let from = &message.envelope.from;
        if !same_email(from, &self.address) {
            senders::confirm(&self.api, from).map_err(SendError::TurnedBack)?;
        }
        changing::send(&self.api, message)
    }

    fn file_sent(&mut self, _: &Built, _: &RemoteMailboxId) -> Result<(), ServerError> {
        // Gmail filed the copy in Sent as it sent the message: there is nothing left to file.
        Ok(())
    }
}

#[cfg(test)]
mod tests;
