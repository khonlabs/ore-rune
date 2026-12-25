//! Outlook.com and Microsoft 365, through Microsoft Graph: the client Ore is at Microsoft, which
//! people sign in to Outlook with, who signed in, and the session, transport and watch of an
//! account kept there.
//!
//! Each folder is a mailbox ([`folders`]), read by itself: a message is in one folder at a time,
//! under an id that outlives its moves. A folder's newest mail is listed first, and what changes in
//! it read in rounds of Graph's delta after ([`reading`]), as far as its cursor says ([`cursor`]).
//! How all the mail stands is listed whole now and then ([`surveying`]). A change sets a message's flags and moves
//! it ([`changing`]). Graph makes drafts from their RFC 5322 source ([`making`]), what a request can't
//! carry with it added one file at a time ([`attaching`]), the large ones in pieces ([`uploading`]).
//! Mail goes as a draft it is asked to send, which it files in Sent ([`sending`]). A search is in KQL
//! ([`searching`]); the rest of a conversation is listed by the id Graph files it under
//! ([`threads`]). Every request carries the account's access token ([`api`]), and those for many
//! messages go in batches ([`batch`]). Graph says what changes only by calling a web address, which
//! a desktop app has none of: the account's watch asks instead, every so often ([`watching`]).

mod api;
mod attaching;
mod batch;
mod changing;
mod cursor;
mod drafts;
mod folders;
mod gate;
mod making;
mod messages;
mod reading;
mod searching;
mod sending;
mod surveying;
#[cfg(test)]
pub(crate) mod testing;
mod threads;
mod uploading;
mod verdict;
mod watching;

use std::sync::Arc;

use ore_core::{
    Call, ChangeSet, DraftSave, Left, Receipt, RemoteMailbox, RemoteMailboxId, RemoteRef, SavedCopy, SearchHits,
    SearchPage, Secret, ServerError, ServerSearch, Survey, SyncScope, SyncState, ThreadSearch,
};
use ore_mime::builder::Built;
use ore_net::Http;
use ore_oauth::{AccessTokens, Client, Identity};

use crate::session::mailbox_scopes;
use crate::{Answered, Prepared, ReadyMessage, Session, Settled, Sought, Timer, Transport, Unfinished};
use api::Api;
use folders::Cabinet;
pub use watching::GraphWatch;

/// Microsoft's page people sign in on, for work, school and personal accounts alike.
const AUTHORIZE: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/authorize";
/// Where Microsoft trades codes and refresh tokens for access tokens.
const TOKEN: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/token";
/// What Ore asks Microsoft to let it do: keep the account signed in, say who signed in, and read,
/// file and send their mail.
const SCOPES: [&str; 5] = ["openid", "offline_access", "User.Read", "Mail.ReadWrite", "Mail.Send"];

/// The client Ore is at Microsoft, registered there as a public client (a desktop app) with `id`.
/// It has no secret, and Microsoft has no way for an app to end its own grant: the person removes
/// Ore from their account's app permissions.
pub fn client(id: String) -> Client {
    Client {
        service: "Microsoft",
        authorize: AUTHORIZE.to_owned(),
        token: TOKEN.to_owned(),
        revoke: None,
        id,
        secret: None,
        scopes: SCOPES.map(str::to_owned).to_vec(),
        mail_scope: None,
    }
}

/// Who the access token `access` lets Ore in as, as Graph says: the account's mail address, or its
/// sign-in name where it has none, and its name. A work account's sign-in name, which its ID token
/// gives, needn't be its mail address.
pub fn who(http: &dyn Http, access: &Secret) -> Result<Identity, ServerError> {
    api::who(http, access)
}

/// An account kept on Outlook: what its sessions, transport and watch ask Graph through, carrying
/// one access token between them and going by one listing of its folders.
#[derive(Clone)]
pub struct GraphAccount {
    api: Api,
    cabinet: Cabinet,
}

impl GraphAccount {
    /// The account whose requests go through `http` with the access tokens `tokens` hands out,
    /// waiting by `timer` where Outlook needs a moment.
    pub fn new(http: Arc<dyn Http>, tokens: Arc<AccessTokens>, timer: Arc<dyn Timer>) -> Self {
        Self { api: Api::new(http, tokens, timer), cabinet: Cabinet::default() }
    }

    /// A session with the account. Making one does no work: it asks Graph with its first call.
    pub fn session(&self) -> GraphSession {
        GraphSession { api: self.api.clone(), cabinet: self.cabinet.clone() }
    }

    /// What sends the account's mail.
    pub fn transport(&self) -> GraphTransport {
        GraphTransport { api: self.api.clone() }
    }

    /// A watch of the account, which tells of each folder whose mail changed while it watched.
    /// Making one does no work: it asks Graph as it starts.
    pub fn watch(&self) -> GraphWatch {
        GraphWatch::new(&self.api, self.cabinet.clone())
    }
}

/// A session with an Outlook account.
pub struct GraphSession {
    api: Api,
    cabinet: Cabinet,
}

/// The folder `scope` is, the scope a Graph session reads by.
fn folder(scope: &SyncScope) -> Result<&RemoteMailboxId, ServerError> {
    match scope {
        SyncScope::Mailbox(folder) => Ok(folder),
        SyncScope::Account => Err(ServerError::Refused("Outlook is read a folder at a time.".to_owned())),
    }
}

impl Session for GraphSession {
    fn mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, ServerError> {
        Ok(self.cabinet.list(&self.api)?.mailboxes.clone())
    }

    fn scopes(&self, mailboxes: &[RemoteMailbox]) -> Vec<SyncScope> {
        mailbox_scopes(mailboxes)
    }

    fn sync(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        reading::sync(&self.api, &self.cabinet, folder(scope)?, state)
    }

    fn older(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        reading::older(&self.api, &self.cabinet, folder(scope)?, state)
    }

    fn perform(&mut self, call: &Call) -> Answered {
        changing::perform(&self.api, call)
    }

    fn save_draft(&mut self, save: &DraftSave, message: &Built) -> Result<SavedCopy, ServerError> {
        changing::save_draft(&self.api, save, message)
    }

    fn refetch(&mut self, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
        reading::refetch(&self.api.in_background(), &self.cabinet, references)
    }

    fn survey(&mut self, state: &SyncState) -> Result<Option<Survey>, ServerError> {
        surveying::survey(&self.api.in_background(), &self.cabinet, state).map(Some)
    }

    fn source(&mut self, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
        reading::source(&self.api, reference)
    }

    fn search(&mut self, search: &ServerSearch, found: &mut dyn FnMut(SearchHits)) -> Result<SearchPage, ServerError> {
        searching::search(&self.api, search, found)
    }

    fn search_thread(&mut self, thread: &ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
        threads::search_thread(&self.api, thread)
    }
}

/// What sends an Outlook account's mail: Outlook itself, which keeps what it sends in Sent.
pub struct GraphTransport {
    api: Api,
}

impl Transport for GraphTransport {
    fn find_sent(&mut self, sought: &Sought) -> Result<Option<Receipt>, ServerError> {
        sending::found_in_sent(&self.api, &sought.message_id)
    }

    fn prepare(&mut self, message: &Built, left: &Left, sought: &Sought) -> Result<Prepared, Unfinished> {
        sending::prepare(&self.api, message, left, sought)
    }

    fn send_ready(&mut self, message: &ReadyMessage<'_>) -> Result<Receipt, Unfinished> {
        sending::send(&self.api, message.name, message.asked_before)?;
        // Its copy in Sent goes on by the draft's name.
        Ok(Receipt { message_id: message.message_id.to_owned(), kept_as: Some(message.name.clone()) })
    }

    fn settle(&mut self, draft: &RemoteRef, sought: &Sought) -> Result<Settled, ServerError> {
        sending::settle(&self.api, draft, &sought.message_id)
    }

    fn clear(&mut self, left: &Left, message_id: &str) -> Result<(), ServerError> {
        sending::clear(&self.api, left, message_id)
    }
}

#[cfg(test)]
mod tests;
