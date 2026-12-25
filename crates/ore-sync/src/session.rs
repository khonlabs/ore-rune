//! What Ore asks of an account's server, whatever kind of server it is. Each provider (IMAP, Gmail,
//! Graph, the demo server) gives a [`Session`] that speaks its own protocol and answers in the
//! store's terms: the server's names for its mailboxes and messages, and change sets.

use std::collections::HashMap;

use ore_core::{
    Call, ChangeSet, DraftSave, MailboxRole, RemoteMailbox, RemoteRef, SavedCopy, SearchHits, SearchPage, SenderAlias,
    ServerError, ServerSearch, Survey, SyncScope, SyncState, ThreadSearch,
};
use ore_mime::builder::Built;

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

    /// The addresses the server lets the account send from, as it lists them now, the one new mail
    /// goes from first and its own among them ([`Provider::lists_senders`](ore_core::Provider::lists_senders)).
    /// None from a server that doesn't say: the person writes them.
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

    /// Does what `call` asks, of each message it names, and says what became of each, as far as it
    /// came. A call past its first try may have been done already: where doing it twice isn't the
    /// same as once, the session checks first.
    fn perform(&mut self, call: &Call) -> Answered;

    /// Keeps `message`, the draft `save` uploads, in the server's Drafts (`save.mailbox`), flagged
    /// `save.flags` as far as the server takes flags with one
    /// ([`Provider::flags_kept`](ore_core::Provider::flags_kept)): the copy it keeps. A save past its
    /// first try may have left a copy already: sync finds it by the draft's id.
    fn save_draft(&mut self, save: &DraftSave, message: &Built) -> Result<SavedCopy, ServerError>;

    /// The messages the server calls by `references`, read again whatever Ore holds of them: a
    /// change set with each one the server has as an upsert, each one it hasn't as vanished, and each
    /// one it won't say of now left out. Refused when the server won't say of any: only one it says is
    /// gone is vanished. Their scopes' cursors stay where they are, but where a name of one went stale:
    /// the scope is reset then, to be read anew.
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

/// How a server answered a call: message by message where it does so, or for all of them as one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answered {
    /// What became of each message it answered for.
    pub each: Vec<(RemoteRef, Fate)>,
    /// Why it didn't answer for the rest of them, when there is a rest. When that stops everything
    /// ([`ServerError::stops_all`]), they wait for a later try, whatever became of them. Otherwise
    /// it is what the server said of the rest as one: which of them it is about, only asking apart
    /// tells.
    pub rest: Option<ServerError>,
}

/// What became of one message of a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fate {
    /// What was asked was done of it, or was so already. It has the name `renamed` from now on, when
    /// that gave it a new one, as an IMAP move gives a message a new UID.
    Done { renamed: Option<RemoteRef> },
    /// The server has it no more. One that can't tell says it is done: the next sync says it vanished.
    Gone,
    /// It was changed elsewhere since Ore last heard of it, so nothing more was done: one to be filed is
    /// in another mailbox than Ore had it ([`Call::from`]), the copy of a draft to be let go of was sent
    /// or written on ([`Work::LetGo`](ore_core::Work::LetGo)), and one in an IMAP mailbox numbered anew
    /// has another name. What it is now is to be heard first.
    Elsewhere,
    /// The server won't do it of this one, or didn't answer for it so that Ore could read it. Part of
    /// what was asked may be done.
    Refused(ServerError),
}

impl Fate {
    /// Done, its name as it was.
    pub(crate) const DONE: Self = Self::Done { renamed: None };
}

impl Answered {
    /// How a server that answers for a call as one answered `call`: done of all its messages, those of
    /// `renamed` having new names doing so, or of none it can name.
    pub(crate) fn as_one(call: &Call, renamed: Result<Vec<(RemoteRef, RemoteRef)>, ServerError>) -> Self {
        let mut renamed: HashMap<RemoteRef, RemoteRef> = match renamed {
            Ok(renamed) => renamed.into_iter().collect(),
            Err(why) => return Self { each: Vec::new(), rest: Some(why) },
        };
        let done = |reference: &RemoteRef| (reference.clone(), Fate::Done { renamed: renamed.remove(reference) });
        Self { each: call.references.iter().map(done).collect(), rest: None }
    }

    /// The new names given, once it was done of every message; else why it wasn't.
    #[cfg(test)]
    pub(crate) fn renamed(self) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
        let mut names = Vec::new();
        for (reference, fate) in self.each {
            match fate {
                Fate::Done { renamed } => names.extend(renamed.map(|new| (reference, new))),
                Fate::Gone | Fate::Elsewhere => {}
                Fate::Refused(why) => return Err(why),
            }
        }
        self.rest.map_or(Ok(names), Err)
    }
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

/// What a store tells a session it knows, holding the messages of these names: which message of its own
/// each is means nothing to a session.
#[cfg(test)]
pub(crate) fn known(named: impl IntoIterator<Item = RemoteRef>) -> ore_core::Known {
    let mut known = ore_core::Known::default();
    learn(&mut known, named);
    known
}

/// Has `known` hold the messages of these names too.
#[cfg(test)]
pub(crate) fn learn(known: &mut ore_core::Known, named: impl IntoIterator<Item = RemoteRef>) {
    named.into_iter().for_each(|reference| known.insert(reference, ore_core::MessageId(0)));
}

#[cfg(test)]
mod tests;
