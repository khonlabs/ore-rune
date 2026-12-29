//! Gmail, through Google's API: the session, transport and watch of an account kept there, which
//! people sign in to with the client Ore is at Google ([`crate::google::client`]).
//!
//! The account is read whole, as one scope: Gmail numbers every change it keeps a history of, and
//! the cursor holds how far Ore has read it ([`reading`], [`history`], [`cursor`]). Each label is a mailbox, and a message
//! is in each it carries ([`labels`]), and under the Inbox's tab Gmail has it under
//! ([`categories`]); a change puts labels on and takes them off ([`changing`]). Which messages
//! carry each label says how the whole account stands ([`surveying`]). Gmail keeps drafts and sends
//! mail itself, filing what it sends in Sent, from the addresses it lets the account send as
//! ([`senders`]). A search is Gmail's own ([`searching`]), and so is the conversation a message is
//! in, which Gmail gives whole ([`threads`]). Every request carries the account's access token
//! ([`api`]), and those for many messages go in batches ([`batch`]). Gmail says what changes only
//! through Google's messaging service, which a desktop app has no way to hear: the account's watch
//! asks Gmail how far its history has come instead, every so often ([`watching`]).

mod api;
mod batch;
mod categories;
mod changing;
mod cursor;
mod history;
mod labels;
mod messages;
pub(crate) mod query;
mod reading;
mod searching;
mod senders;
mod sending;
mod surveying;
#[cfg(test)]
pub(crate) mod testing;
mod threads;
mod uploading;
mod watching;

use std::sync::Arc;

use ore_core::{
    Call, ChangeSet, DraftSave, Left, Receipt, RemoteMailbox, RemoteRef, SavedCopy, SearchHits, SearchPage,
    SenderAlias, ServerError, ServerSearch, Survey, SyncScope, SyncState, ThreadSearch,
};
use ore_mime::builder::Built;
use ore_net::Http;
use ore_oauth::AccessTokens;

use crate::{Answered, Prepared, ReadyMessage, Session, Settled, Sought, Timer, Transport, Unfinished};
use api::Api;
use cursor::Cursor;
use labels::Labels;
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
        GmailSession { api: self.api.clone(), heard: self.heard.clone(), labels: Labels::new(self.api.clone()) }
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
    /// The account's labels: which of a message's file it, and every one a message moved is taken
    /// out of.
    labels: Labels,
}

/// Refuses a scope other than the whole account, the one a Gmail session reads on by.
fn whole(scope: &SyncScope) -> Result<(), ServerError> {
    match scope {
        SyncScope::Account => Ok(()),
        SyncScope::Mailbox(_) => Err(ServerError::Refused("Gmail is read as a whole account.".to_owned())),
    }
}

impl Session for GmailSession {
    fn mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, ServerError> {
        labels::mailboxes(self.labels.list()?)
    }

    fn scopes(&self, _: &[RemoteMailbox]) -> Vec<SyncScope> {
        vec![SyncScope::Account]
    }

    fn senders(&mut self) -> Result<Option<Vec<SenderAlias>>, ServerError> {
        senders::listed(&self.api).map(Some)
    }

    fn sync(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        whole(scope)?;
        let changes = reading::sync(&self.api, &mut self.labels, state).inspect_err(|_| self.heard.read_failed())?;
        if let Some(cursor) = changes.cursor.as_ref().and_then(Cursor::of) {
            self.heard.read_to(cursor.history);
        }
        Ok(changes)
    }

    fn older(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        match scope {
            SyncScope::Account => reading::older(&self.api, &mut self.labels, state),
            SyncScope::Mailbox(label) => reading::older_under(&self.api, &mut self.labels, label, state),
        }
    }

    fn perform(&mut self, call: &Call) -> Answered {
        changing::perform(&self.api, &mut self.labels, call)
    }

    fn save_draft(&mut self, _: &DraftSave, message: &Built) -> Result<SavedCopy, ServerError> {
        changing::save_draft(&self.api, message).map(SavedCopy::from)
    }

    fn refetch(&mut self, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
        Ok(vec![reading::refetch(&self.api, &mut self.labels, references)?])
    }

    fn survey(&mut self, state: &SyncState) -> Result<Option<Survey>, ServerError> {
        surveying::survey(&self.api, &mut self.labels, state).map(Some)
    }

    fn source(&mut self, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
        reading::source(&self.api, reference)
    }

    fn search(&mut self, search: &ServerSearch, found: &mut dyn FnMut(SearchHits)) -> Result<SearchPage, ServerError> {
        searching::search(&self.api, &mut self.labels, search, found)
    }

    fn search_thread(&mut self, thread: &ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
        threads::search_thread(&self.api, &mut self.labels, thread)
    }
}

/// What sends a Gmail account's mail: Gmail itself, which keeps what it sends in Sent.
pub struct GmailTransport {
    api: Api,
    /// The account's own address, which Gmail always sends from.
    address: String,
}

impl Transport for GmailTransport {
    fn find_sent(&mut self, sought: &Sought) -> Result<Option<Receipt>, ServerError> {
        sending::find_sent(&self.api, sought)
    }

    fn prepare(&mut self, message: &Built, left: &Left, sought: &Sought) -> Result<Prepared, Unfinished> {
        sending::prepare(&self.api, &self.address, message, left, sought)
    }

    fn send_ready(&mut self, message: &ReadyMessage<'_>) -> Result<Receipt, Unfinished> {
        sending::send(&self.api, message)
    }

    fn settle(&mut self, name: &RemoteRef, sought: &Sought) -> Result<Settled, ServerError> {
        sending::settle(&self.api, name, sought)
    }
}

#[cfg(test)]
mod tests;
