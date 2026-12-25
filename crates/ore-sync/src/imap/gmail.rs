//! Gmail over IMAP: the session of a Gmail or Google Workspace account signed in to with an app
//! password, on Gmail's IMAP server and the extension it speaks (X-GM-EXT-1), and what sends its
//! mail through Gmail's SMTP server.
//!
//! Gmail shows each label as a folder, so the same message is in as many folders as it has
//! labels. The session reads it once instead, the account as one scope: from All Mail, or from
//! Trash or Spam, which All Mail leaves out ([`reading`]). Each message is filed in the mailboxes
//! its labels name, as Gmail's API files it, and archiving takes the Inbox's off ([`places`]). A
//! change puts labels on and takes them off, and moves mail into Trash and Spam and out
//! ([`changing`], [`moving`]), and files drafts ([`filing`]). A search is Gmail's own, in its search
//! words, and so is the conversation a message is in ([`searching`]). How far each folder is read is
//! kept in one cursor ([`cursor`]), and now and then all of it is asked for again, for what no pass
//! was told ([`surveying`]).
//!
//! Gmail's SMTP server files what it sends in Sent itself ([`GmailImapTransport`]). The account is
//! watched in All Mail, and asked how its folders stand ([`GmailImapWatch`]).

mod changing;
mod cursor;
mod filing;
mod moving;
mod places;
mod reading;
mod searching;
mod surveying;
mod watching;

use ore_core::{
    Call, ChangeSet, DraftSave, Receipt, RemoteMailbox, RemoteRef, SavedCopy, SearchHits, SearchPage, ServerError,
    ServerSearch, Survey, SyncScope, SyncState, ThreadSearch,
};
use ore_mime::builder::Built;

use super::link::{Dial, Link};
use super::reading::source;
use crate::smtp::{self, Submission};
use crate::{Answered, SendError, Session, Sought, Transport};
use moving::Underway;
use places::Places;
pub use watching::GmailImapWatch;

/// A session with Gmail's IMAP server, reached through `D`.
pub struct GmailImapSession<D: Dial> {
    link: Link<D>,
    /// The folders Gmail listed last, listed when first needed and again with the mailboxes.
    places: Option<Places>,
    /// What calls not done yet were moving and filing.
    underway: Underway,
}

impl<D: Dial> GmailImapSession<D> {
    /// A session that connects with its first call.
    pub fn new(dial: D) -> Self {
        Self { link: Link::new(dial), places: None, underway: Underway::default() }
    }

    /// Does `call` on the connection, as [`Link::call`] does, with the folders Gmail listed: listed
    /// first, when they weren't yet.
    fn call<T>(
        &mut self,
        mut call: impl FnMut(&mut Link<D>, &mut Places, bool) -> Result<T, ServerError>,
    ) -> Result<T, ServerError> {
        self.change(|link, places, _, again| call(link, places, again))
    }

    /// Does `call` as [`call`](Self::call) does, with what calls not done yet were moving and
    /// filing: one that moves or files some.
    fn change<T>(
        &mut self,
        mut call: impl FnMut(&mut Link<D>, &mut Places, &mut Underway, bool) -> Result<T, ServerError>,
    ) -> Result<T, ServerError> {
        let Self { link, places, underway } = self;
        link.call(|link, again| {
            let places = match places {
                Some(places) => places,
                None => places.insert(Places::list(link)?),
            };
            call(link, places, underway, again)
        })
    }
}

/// Refuses a scope other than the whole account, the one the session reads by.
fn whole(scope: &SyncScope) -> Result<(), ServerError> {
    match scope {
        SyncScope::Account => Ok(()),
        SyncScope::Mailbox(_) => Err(ServerError::Refused("Gmail is read as a whole account.".to_owned())),
    }
}

impl<D: Dial> Session for GmailImapSession<D> {
    fn mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, ServerError> {
        let places = self.link.call(|link, _| Places::list(link))?;
        Ok(self.places.insert(places).mailboxes().to_vec())
    }

    fn scopes(&self, _: &[RemoteMailbox]) -> Vec<SyncScope> {
        vec![SyncScope::Account]
    }

    fn sync(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        whole(scope)?;
        self.call(|link, places, _| reading::sync(link, places, state))
    }

    fn older(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        whole(scope)?;
        self.call(|link, places, _| reading::older(link, places, state))
    }

    fn perform(&mut self, call: &Call) -> Answered {
        let renamed = self.change(|link, places, underway, again| {
            changing::perform(link, places, underway, call, again || call.tries > 1)
        });
        Answered::as_one(call, renamed)
    }

    fn save_draft(&mut self, save: &DraftSave, message: &Built) -> Result<SavedCopy, ServerError> {
        let kept = self.change(|link, places, underway, again| {
            changing::save_draft(link, places, underway, save, message, again || save.tries > 1)
        });
        kept.map(SavedCopy::from)
    }

    fn refetch(&mut self, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
        self.call(|link, places, _| Ok(vec![reading::refetch(link, places, references)?]))
    }

    fn survey(&mut self, state: &SyncState) -> Result<Option<Survey>, ServerError> {
        self.call(|link, places, _| surveying::survey(link, places, state)).map(Some)
    }

    fn source(&mut self, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
        self.link.call(|link, _| source(link, reference))
    }

    fn search(&mut self, search: &ServerSearch, found: &mut dyn FnMut(SearchHits)) -> Result<SearchPage, ServerError> {
        self.call(|link, places, _| searching::search(link, places, search, found))
    }

    fn search_thread(&mut self, thread: &ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
        self.call(|link, places, _| searching::search_thread(link, places, thread))
    }
}

/// What sends a Gmail account's mail over SMTP, reached through `S`: Gmail files the copy its
/// sender keeps in Sent as it sends it, where it is looked for on its IMAP server, reached through `D`.
/// The IMAP connection is made when a message is first looked for.
pub struct GmailImapTransport<S: Submission, D: Dial> {
    submission: S,
    session: GmailImapSession<D>,
}

impl<S: Submission, D: Dial> GmailImapTransport<S, D> {
    /// A transport that connects with its first message.
    pub fn new(submission: S, dial: D) -> Self {
        Self { submission, session: GmailImapSession::new(dial) }
    }
}

impl<S: Submission, D: Dial> Transport for GmailImapTransport<S, D> {
    fn find_sent(&mut self, sought: &Sought) -> Result<Option<Receipt>, ServerError> {
        let Some(sent) = &sought.sent else { return Ok(None) };
        let call =
            |link: &mut Link<D>, places: &mut Places, _| searching::find_sent(link, places, sent, &sought.message_id);
        Ok(self.session.call(call)?.map(|copy| sought.receipt(copy)))
    }

    fn send(&mut self, message: &Built) -> Result<Option<RemoteRef>, SendError> {
        // SMTP has no word for what Gmail calls the copy it keeps.
        smtp::submit(&mut self.submission, message).map(|()| None)
    }
}

#[cfg(test)]
mod tests;
