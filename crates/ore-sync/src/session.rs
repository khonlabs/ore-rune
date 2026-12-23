//! What Ore asks of an account's server, whatever kind of server it is. Each provider (IMAP, Gmail,
//! Graph, the demo server) gives a [`Session`] that speaks its own protocol and answers in the
//! store's terms: the server's names for its mailboxes and messages, and change sets.

use ore_core::{
    Call, ChangeSet, DraftSave, MailboxRole, RemoteMailbox, RemoteRef, SearchHits, SearchPage, SenderAlias,
    ServerError, ServerSearch, Survey, SyncScope, SyncState, ThreadSearch,
};
use ore_mime::builder::Built;
use ore_net::Request;

/// The longest source of a message Ore reads from any server ([`Session::source`]): of the 150 MB
/// Outlook lets a message carry, base64 makes 205 MB. No other server takes as much, and
/// `ore_imap` reads as much of one.
pub(crate) const LONGEST_SOURCE: u64 = 256 << 20;

/// The order a server's mailboxes are read in, where each is read by itself: what the person looks
/// at first, first.
const READ_ORDER: [MailboxRole; 7] = [
    MailboxRole::Inbox,
    MailboxRole::Sent,
    MailboxRole::Drafts,
    MailboxRole::Archive,
    MailboxRole::Custom,
    MailboxRole::Junk,
    MailboxRole::Trash,
];

/// Why the answer `service` gave `request` wasn't read: it is longer than the request takes, which
/// is as long as a message gets only where it asks for one whole.
pub(crate) fn too_long(service: &str, request: &Request) -> ServerError {
    ServerError::Refused(if request.takes >= LONGEST_SOURCE {
        "It’s larger than Ore reads.".to_owned()
    } else {
        format!("{service}’s answer is larger than Ore reads.")
    })
}

/// A connection to one account's server, which the account's worker holds. Each call blocks until
/// the server answers or gives up, so a session is only ever used on its worker, one call at a
/// time. A failure says what it stops ([`ServerError::stops_all`]): a session that loses its
/// connection connects again on its next call.
pub trait Session: Send {
    /// The account's mailboxes, as the server lists them now. The list holds the Inbox and names
    /// each mailbox once, or the store won't take it.
    fn mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, ServerError>;

    /// The scopes the server is read by, given its `mailboxes`, the one most wanted first: the
    /// whole account at once, or each mailbox apart, the Inbox first.
    fn scopes(&self, mailboxes: &[RemoteMailbox]) -> Vec<SyncScope>;

    /// The addresses besides its own the server lets the account send from, as it lists them now
    /// ([`Provider::lists_senders`](ore_core::Provider::lists_senders)). None from a server that
    /// doesn't say: the person writes them.
    fn senders(&mut self) -> Result<Option<Vec<SenderAlias>>, ServerError> {
        Ok(None)
    }

    /// What changed in `scope` since `state` says Ore read it, as one change set the store applies
    /// whole: its cursor goes past what it holds and no further, and it says whether the server has
    /// `more` to say since. A scope read for the first time starts from its newest mail. What
    /// `state` knows of that the server no longer has goes in `vanished`. A cursor the server no
    /// longer honours is answered by a change set that resets the scope and starts it again.
    fn sync(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError>;

    /// The newest batch of the mail in `scope` older than the oldest `state` says Ore read it back
    /// to, as a change set that reads back ([`ChangeSet::older`]): its cursor goes back
    /// past what it holds and no further, and it says when that found the scope's oldest message
    /// (`reached_end`). Read under a cursor the server no longer honours, it changes nothing: the
    /// next sync resets the scope.
    fn older(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError>;

    /// Does what `call` asks, of each message it names, giving each one it renamed doing so: the
    /// name the call gave with the new one, as an IMAP move gives a message a new UID. A message
    /// the server no longer has is passed over: the next sync says it vanished. A call past its
    /// first try may have been done already: where doing it twice isn't the same as once, the
    /// session checks first.
    fn perform(&mut self, call: &Call) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError>;

    /// Keeps `message`, the draft `save` uploads, in the server's Drafts (`save.mailbox`), flagged
    /// `save.flags` as far as the server takes flags with one
    /// ([`Provider::flags_kept`](ore_core::Provider::flags_kept)): the name it keeps it under. A save
    /// past its first try may have left a copy already: sync finds it by the draft's id.
    fn save_draft(&mut self, save: &DraftSave, message: &Built) -> Result<RemoteRef, ServerError>;

    /// The messages the server calls by `references`, read again whatever Ore holds of them: a
    /// change set with each one the server has as an upsert, and each one it hasn't as vanished.
    /// Refused when the server won't say: only one it says is gone is vanished. Their scopes'
    /// cursors stay where they are.
    fn refetch(&mut self, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError>;

    /// How every message the account holds stands on the server now, asked for whole, and which of
    /// them Ore, which holds the account as `state` says, lacks: what syncs say changed is only what
    /// their server says of it, so one that says how all of it stands is asked now and then, and the
    /// messages that differ here are read again
    /// ([`MailStore::doubt_unlike`](ore_core::MailStore::doubt_unlike)). None from a server that
    /// doesn't say.
    fn survey(&mut self, _state: &SyncState) -> Result<Option<Survey>, ServerError> {
        Ok(None)
    }

    /// The whole of the message the server calls `reference`, as its RFC 5322 source: what it
    /// says, and the files it came with. A message the server no longer has is refused: the next
    /// sync says it vanished. So is one longer than Ore reads ([`LONGEST_SOURCE`]).
    fn source(&mut self, reference: &RemoteRef) -> Result<Vec<u8>, ServerError>;

    /// One page of what the server finds for `search`, newest first, changing nothing there. Each
    /// part of the account the server searches apart goes to `found` as soon as it is read, with
    /// the headers of the hits Ore lacked ([`ServerSearch::known`]) up to the page's limit. New
    /// mail sync has yet to read is left to it, by a server whose syncs don't say what came
    /// ([`ChangeSet::came`]). A query the server can't search for is refused.
    fn search(&mut self, search: &ServerSearch, found: &mut dyn FnMut(SearchHits)) -> Result<SearchPage, ServerError>;

    /// What the server has of the conversation `thread` describes that Ore lacks, as change sets
    /// with no cursor: they move no scope on, and none of the mail they bring arrived. It looks in
    /// every mailbox but Trash and Junk, by the server's own id for the conversation where it has
    /// one, else by the Message-IDs it names. New mail is left to sync as [`Self::search`] leaves it.
    fn search_thread(&mut self, thread: &ThreadSearch) -> Result<Vec<ChangeSet>, ServerError>;
}

/// The scopes of a server whose `mailboxes` are each read by itself, in [`READ_ORDER`]: one each,
/// but for those whose contents follow from the rest (All Mail, Flagged), which hold copies of what
/// the others hold.
pub(crate) fn mailbox_scopes(mailboxes: &[RemoteMailbox]) -> Vec<SyncScope> {
    READ_ORDER
        .iter()
        .flat_map(|&role| mailboxes.iter().filter(move |mailbox| mailbox.role == role))
        .map(|mailbox| SyncScope::Mailbox(mailbox.id.clone()))
        .collect()
}

#[cfg(test)]
mod tests;
