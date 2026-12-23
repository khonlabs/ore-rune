//! Outlook.com and Microsoft 365, through Microsoft Graph: the client Ore is at Microsoft, which
//! people sign in to Outlook with, who signed in, and the session, transport and watch of an
//! account kept there.
//!
//! Each folder is a mailbox ([`folders`]), read by itself: a message is in one folder at a time,
//! under an id that outlives its moves. A folder's newest mail is listed first, and what changes in
//! it read in rounds of Graph's delta after ([`reading`]). A change sets a message's flags and moves
//! it ([`changing`]). Graph makes drafts from their RFC 5322 source ([`making`]), what a request can't
//! carry with it added one file at a time ([`attaching`]), the large ones in pieces ([`uploading`]).
//! Mail goes as a draft it is asked to send, which it files in Sent ([`sending`]). A search is in KQL
//! ([`searching`]); the rest of a conversation is listed by the id Graph files it under
//! ([`threads`]). Every request carries the account's access token ([`api`]), and those for many
//! messages go in batches ([`batch`]). Graph says what changes only by calling a web address, which
//! a desktop app has none of: the account's watch asks how many messages each folder holds instead,
//! every so often ([`watching`]).

mod api;
mod attaching;
mod batch;
mod changing;
mod folders;
mod gate;
mod making;
mod messages;
mod reading;
mod searching;
mod sending;
#[cfg(test)]
pub(crate) mod testing;
mod threads;
mod uploading;
mod verdict;
mod watching;

use std::sync::Arc;

use ore_core::{
    Call, ChangeSet, DraftSave, Left, RemoteMailbox, RemoteMailboxId, RemoteRef, SearchHits, SearchPage, Secret,
    ServerError, ServerSearch, SyncScope, SyncState, ThreadSearch,
};
use ore_mime::builder::Built;
use ore_net::Http;
use ore_oauth::{AccessTokens, Client, Identity};

use crate::session::mailbox_scopes;
use crate::{Prepared, SendError, Session, Settled, Timer, Transport, Unfinished};
use api::Api;
use folders::Folders;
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
    }
}

/// Who the access token `access` lets Ore in as, as Graph says: the account's mail address, or its
/// sign-in name where it has none, and its name. A work account's sign-in name, which its ID token
/// gives, needn't be its mail address.
pub fn who(http: &dyn Http, access: &Secret) -> Result<Identity, ServerError> {
    api::who(http, access)
}

/// An account kept on Outlook: what its sessions, transport and watch ask Graph through, carrying
/// one access token between them.
#[derive(Clone)]
pub struct GraphAccount {
    api: Api,
}

impl GraphAccount {
    /// The account whose requests go through `http` with the access tokens `tokens` hands out,
    /// waiting by `timer` where Outlook needs a moment.
    pub fn new(http: Arc<dyn Http>, tokens: Arc<AccessTokens>, timer: Arc<dyn Timer>) -> Self {
        Self { api: Api::new(http, tokens, timer) }
    }

    /// A session with the account. Making one does no work: it asks Graph with its first call.
    pub fn session(&self) -> GraphSession {
        GraphSession { api: self.api.clone(), folders: None }
    }

    /// What sends the account's mail.
    pub fn transport(&self) -> GraphTransport {
        GraphTransport { api: self.api.clone() }
    }

    /// A watch of the account, which tells of each folder whose mail changed while it watched.
    /// Making one does no work: it asks Graph as it starts.
    pub fn watch(&self) -> GraphWatch {
        GraphWatch::new(self.api.clone())
    }
}

/// A session with an Outlook account.
pub struct GraphSession {
    api: Api,
    /// The folders Graph listed last, read when first needed: mail filed in one it didn't list is
    /// none Ore shows. Read again with the mailboxes.
    folders: Option<Folders>,
}

impl GraphSession {
    fn folders(&mut self) -> Result<&Folders, ServerError> {
        let folders = match self.folders.take() {
            Some(folders) => folders,
            None => folders::list(&self.api)?,
        };
        Ok(self.folders.insert(folders))
    }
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
        let folders = folders::list(&self.api)?;
        let mailboxes = folders.mailboxes.clone();
        self.folders = Some(folders);
        Ok(mailboxes)
    }

    fn scopes(&self, mailboxes: &[RemoteMailbox]) -> Vec<SyncScope> {
        mailbox_scopes(mailboxes)
    }

    fn sync(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        let api = self.api.clone();
        reading::sync(&api, self.folders()?, folder(scope)?, state)
    }

    fn older(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        let api = self.api.clone();
        reading::older(&api, self.folders()?, folder(scope)?, state)
    }

    fn perform(&mut self, call: &Call) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
        changing::perform(&self.api, call)
    }

    fn save_draft(&mut self, save: &DraftSave, message: &Built) -> Result<RemoteRef, ServerError> {
        changing::save_draft(&self.api, save, message)
    }

    fn refetch(&mut self, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
        let api = self.api.clone();
        Ok(vec![reading::refetch(&api, self.folders()?, references)?])
    }

    fn source(&mut self, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
        reading::source(&self.api, reference)
    }

    fn search(&mut self, search: &ServerSearch, found: &mut dyn FnMut(SearchHits)) -> Result<SearchPage, ServerError> {
        let api = self.api.clone();
        searching::search(&api, self.folders()?, search, found)
    }

    fn search_thread(&mut self, thread: &ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
        let api = self.api.clone();
        threads::search_thread(&api, self.folders()?, thread)
    }
}

/// What sends an Outlook account's mail: Outlook itself, which keeps what it sends in Sent.
pub struct GraphTransport {
    api: Api,
}

impl Transport for GraphTransport {
    fn send(&mut self, message: &Built) -> Result<Option<RemoteRef>, SendError> {
        let prepared = self.prepare(message, &Left::Unnamed).map_err(|unfinished| unfinished.why)?;
        match prepared {
            Prepared::Draft(draft) => {
                self.send_draft(&draft).map_err(|unfinished| unfinished.why)?;
                Ok(Some(draft))
            }
            Prepared::Went(receipt) => Ok(receipt.kept_as),
        }
    }

    fn file_sent(&mut self, _: &Built, _: &RemoteMailboxId) -> Result<(), ServerError> {
        // Outlook filed the copy in Sent as it sent the message: there is nothing left to file.
        Ok(())
    }

    fn prepare(&mut self, message: &Built, left: &Left) -> Result<Prepared, Unfinished> {
        sending::prepare(&self.api, message, left)
    }

    fn send_draft(&mut self, draft: &RemoteRef) -> Result<(), Unfinished> {
        sending::send(&self.api, draft)
    }

    fn settle(&mut self, draft: &RemoteRef, message_id: &str) -> Result<Settled, ServerError> {
        sending::settle(&self.api, draft, message_id)
    }

    fn clear(&mut self, left: &Left, message_id: &str) -> Result<(), ServerError> {
        sending::clear(&self.api, left, message_id).map(drop)
    }
}

#[cfg(test)]
mod tests;
