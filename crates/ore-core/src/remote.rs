//! What Ore knows of each account's server. The server's names for its messages and mailboxes,
//! and the bookmark that says how far Ore has read it, belong to the provider and are opaque here:
//! the store keeps them, compares them and hands them back, and never reads inside. A provider
//! reports what changed on the server as [`ChangeSet`]s, which the store applies one at a time,
//! each one whole with its bookmark ([`MailStore::apply_changes`](crate::MailStore::apply_changes)).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use jiff::Timestamp;

use crate::store::same_message_id;
use crate::{
    AccountId, Address, Attachments, Category, Change, Discarded, DraftId, Flags, MailboxId, MailboxRole, MessageId,
    Placement, ServerError, new_mail,
};

macro_rules! name {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(Arc<str>);

        impl $name {
            pub fn new(name: impl Into<Arc<str>>) -> Self {
                Self(name.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({:?})", stringify!($name), &*self.0)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

name!(
    /// A message's name on its server: an IMAP mailbox, UIDVALIDITY and UID, or a Gmail or Graph
    /// id. One message's alone within its account; a server that renames a message, as an IMAP
    /// move does, lists it under the new name as another, for Ore to know it again.
    RemoteRef
);
name!(
    /// A mailbox's name on its server: an IMAP path, a Gmail label id, a Graph folder id.
    RemoteMailboxId
);
name!(
    /// How far Ore has read a scope, in the provider's own words: handed back with the next
    /// sync, so the server says only what changed since.
    SyncCursor
);
name!(
    /// Where the next page of a search on a server starts, in the provider's own words: handed
    /// back with the ask for that page ([`ServerSearch::after`](crate::ServerSearch::after)).
    SearchToken
);
name!(
    /// Which version of a draft a server that changes drafts in place has
    /// ([`Provider::changes_drafts_in_place`](crate::Provider::changes_drafts_in_place)): the server's
    /// own mark, without a space in it, which is another whenever anything of the draft changes, were it
    /// how it is flagged or something the server did itself; and, where the draft was read whole, what
    /// it says and carries, in the provider's own words ([`saying`](Self::saying)).
    DraftVersion
);

impl DraftVersion {
    /// This version, read whole: it says and carries what `says` stands for, which is the same of two
    /// versions that a person writing on finds the same.
    pub fn saying(&self, says: impl fmt::Display) -> Self {
        Self::new(format!("{} {says}", self.mark()))
    }

    /// Whether this version says and carries what `other` does: none when that can't be told, the server
    /// having marked them apart and one never having been read whole.
    pub fn says_as(&self, other: &Self) -> Option<bool> {
        match (self.says(), other.says()) {
            (Some(one), Some(other)) => Some(one == other),
            _ => self.is_marked_as(other).then_some(true),
        }
    }

    /// Whether nothing at all changed of the draft between this version and `other`.
    pub(crate) fn is_marked_as(&self, other: &Self) -> bool {
        self.mark() == other.mark()
    }

    /// What it says and carries, where it was read whole.
    pub(crate) fn says(&self) -> Option<&str> {
        self.as_str().split_once(' ').map(|(_, says)| says)
    }

    fn mark(&self) -> &str {
        self.as_str().split_once(' ').map_or(self.as_str(), |(mark, _)| mark)
    }
}

/// What one sync reads: the whole account at once (Gmail's history, the demo server), or one of
/// its mailboxes (an IMAP folder).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SyncScope {
    Account,
    Mailbox(RemoteMailboxId),
}

/// How far sync has read each scope of an account that it has read: what a search is asked under.
pub type Cursors = HashMap<SyncScope, SyncCursor>;

/// How far Ore has read one scope.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// The bookmark the last change set left; `None` before the first, when the server is read
    /// from the newest message down.
    pub cursor: Option<SyncCursor>,
    /// Whether reading back in time found the oldest message: there is nothing older to load.
    pub reached_end: bool,
    /// Since when all the scope's mail is here, reading back in time having come that far. None before
    /// a batch says, as under a cursor an Ore that didn't note it left.
    pub read_to: Option<Timestamp>,
    /// Since when what comes to the scope is new to it: when the newest mail others sent it, as Ore
    /// first read it up to the present, was received. What the change sets after bring came since.
    /// None through its first read, which reads what was already there, and again once a reset
    /// forgets how far it was read.
    pub new_since: Option<Timestamp>,
}

/// A scope whose server may keep mail older than Ore has read of it
/// ([`MailStore::older_mail`](crate::MailStore::older_mail)): what is asked for as the person nears
/// where what is here stops being all there is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Behind {
    pub account: AccountId,
    pub scope: SyncScope,
    /// Since when all its mail is here ([`Progress::read_to`]): older mail may lack some.
    pub read_to: Option<Timestamp>,
}

impl Behind {
    /// Whether mail that came at `wanted` or since may be missing yet; for none, any older mail at all.
    pub fn is_short_of(&self, wanted: Option<Timestamp>) -> bool {
        match (self.read_to, wanted) {
            (Some(read_to), Some(wanted)) => read_to > wanted,
            _ => true,
        }
    }
}

impl Progress {
    /// Whether the scope has been read up to the present.
    pub fn has_caught_up(&self) -> bool {
        self.new_since.is_some()
    }

    /// Whether mail Ore lacks that its server received at `received` came since the scope was first
    /// read up to the present, though nothing says it did: there before, it would have been read.
    pub fn is_new(&self, received: Timestamp) -> bool {
        self.new_since.is_some_and(|since| received > since)
    }
}

/// The messages Ore holds of an account, or of one mailbox its server files them in, by their names
/// there. A clone is them as they stand, and costs nothing however many they are: the store hands one to
/// each job that asks the server, and copies the names only where they change while a job has them yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known(Arc<foldhash::HashMap<RemoteRef, MessageId>>);

impl Known {
    pub fn contains(&self, reference: &RemoteRef) -> bool {
        self.0.contains_key(reference)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The names, in no particular order.
    pub fn iter(&self) -> impl Iterator<Item = &RemoteRef> {
        self.0.keys()
    }

    /// The message the server calls `reference`, when it is here.
    pub fn message(&self, reference: &RemoteRef) -> Option<MessageId> {
        self.0.get(reference).copied()
    }

    /// The messages, in no particular order.
    pub fn messages(&self) -> impl Iterator<Item = MessageId> {
        self.0.values().copied()
    }

    pub fn insert(&mut self, reference: RemoteRef, message: MessageId) {
        Arc::make_mut(&mut self.0).insert(reference, message);
    }

    pub fn remove(&mut self, reference: &RemoteRef) {
        Arc::make_mut(&mut self.0).remove(reference);
    }
}

/// What a provider is given to sync a scope with: how far Ore has read it, and the messages it
/// holds from there, by which the provider tells what the server no longer has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncState {
    pub progress: Progress,
    /// The messages the scope holds here: the whole account's, or those the server last said are
    /// filed in the mailbox.
    pub known: Known,
    /// The account's messages deleted for good here that its server may have still, which stay gone
    /// here while they are in its Trash: not to be listed as mail Ore lacks.
    pub let_go: HashSet<RemoteRef>,
    /// Those of `known` Ore filed itself as they were sent, which their server has yet to describe:
    /// it may have sent them otherwise, as Gmail does under a Message-ID of its own.
    pub stand_ins: HashSet<RemoteRef>,
    /// Those of `known` that are drafts, whose words may change where the server changes drafts in
    /// place ([`Provider::changes_drafts_in_place`](crate::Provider::changes_drafts_in_place)).
    pub drafts: HashSet<RemoteRef>,
    /// How many messages are sought in the scope: each is there, or may be, under a name Ore doesn't
    /// know ([`ServerCopy::reference`]). While any is, it is read through, though nothing changed in it
    /// since.
    pub sought: usize,
    /// Of the whole account, on a server read a mailbox at a time: how far each mailbox was read.
    pub mailboxes: HashMap<RemoteMailboxId, Progress>,
}

impl SyncState {
    /// Whether the message the server calls `reference` is one Ore hasn't got: not here, and not
    /// deleted for good here.
    pub fn lacks(&self, reference: &RemoteRef) -> bool {
        !self.known.contains(reference) && !self.let_go.contains(reference)
    }

    /// Whether the message the server calls `reference` is to be listed when it comes up: Ore lacks
    /// it, or has only the one it filed itself as it was sent.
    pub fn wants(&self, reference: &RemoteRef) -> bool {
        self.lacks(reference) || self.stand_ins.contains(reference)
    }
}

/// A mailbox as its server lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteMailbox {
    pub id: RemoteMailboxId,
    pub role: MailboxRole,
    /// The server's name for it; as [`Mailbox::name`](crate::Mailbox::name).
    pub name: String,
    /// Where it sits under its parents; as [`Mailbox::path`](crate::Mailbox::path).
    pub path: Vec<String>,
    /// As [`Mailbox::within`](crate::Mailbox::within).
    pub within: Option<Discarded>,
    /// What the server called it while it was yet to be made, where Ore offers one the server makes only
    /// as mail first goes there ([`once_called`](Self::once_called)).
    pub formerly: Option<RemoteMailboxId>,
}

impl RemoteMailbox {
    /// A mailbox at the top: a system mailbox by its role, or a folder of the person's own.
    pub fn new(id: RemoteMailboxId, role: MailboxRole, name: impl Into<String>) -> Self {
        let name = name.into();
        let path = if role == MailboxRole::Custom { vec![name.clone()] } else { Vec::new() };
        Self { id, role, name, path, within: None, formerly: None }
    }

    /// A folder of the person's own under parents: `["Projects", "2026"]` is named "2026".
    pub fn nested(id: RemoteMailboxId, path: Vec<String>) -> Self {
        let name = path.last().cloned().unwrap_or_default();
        Self { id, role: MailboxRole::Custom, name, path, within: None, formerly: None }
    }

    /// It, thrown away `within` Junk or Trash, where it is.
    pub fn lying_in(self, within: Option<Discarded>) -> Self {
        Self { within, ..self }
    }

    /// It, listed as `formerly` as long as it was yet to be made: it is the same mailbox, with what was
    /// filed there and what still is to be.
    pub fn once_called(self, formerly: RemoteMailboxId) -> Self {
        Self { formerly: Some(formerly), ..self }
    }

    /// Where mail filed in it lies thrown away; as [`Mailbox::discarded`](crate::Mailbox::discarded).
    pub fn discarded(&self) -> Option<Discarded> {
        self.role.discarded().or(self.within)
    }
}

/// A message as its server describes it: everything the list and the reader's header show, in
/// the server's names. Its body is fetched apart, when it is opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub reference: RemoteRef,
    /// Where it is filed: one folder or any number of labels. A mailbox whose contents follow
    /// from the rest (All Mail, Flagged) is left out; the flags say what Flagged holds.
    pub mailboxes: Vec<RemoteMailboxId>,
    pub from: Address,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    /// Known for mail sent from this account (Sent, Drafts) only.
    pub bcc: Vec<Address>,
    pub reply_to: Vec<Address>,
    pub subject: String,
    /// The start of the body on one line: the server's snippet, or the start Ore read.
    pub preview: String,
    pub received: Timestamp,
    pub flags: Flags,
    pub message_id: Option<String>,
    /// The Message-ID it was handed over with, where its server sent it under one of its own and
    /// says so (Gmail's `X-Google-Original-Message-ID`).
    pub original_message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    /// The server's own conversation id, when it has one (Gmail's `threadId`).
    pub thread_hint: Option<String>,
    /// How many bytes the whole message takes on the server: as it is sent (IMAP's RFC822.SIZE,
    /// Gmail's `sizeEstimate`) or as it is kept (Outlook's, whose files aren't encoded there). None
    /// where a server doesn't say.
    pub size: Option<u64>,
    /// The mailing list it came through, as its `List-Id` header names it.
    pub list_id: Option<String>,
    pub attachments: Attachments,
    /// The draft written in Ore it is a copy of (`X-Ore-Draft-ID`), when it is one.
    pub draft_id: Option<DraftId>,
    /// Which version of the draft it is, one its server changes in place. None of any other
    /// message: what it says never changes.
    pub version: Option<DraftVersion>,
    /// Whether that server says that the draft was changed a while after it was made, as another device
    /// writing on in it does.
    pub revised: bool,
    /// The tab of the Inbox it belongs in: the server's word where it sorts mail itself (Gmail's
    /// categories), else Ore's guess from its header block ([`Category::guess`]).
    pub category: Category,
}

impl Header {
    /// The Message-IDs it has gone by: the one it has, and the one it was handed over with.
    pub fn message_ids(&self) -> impl Iterator<Item = &str> {
        self.message_id.iter().chain(&self.original_message_id).map(String::as_str)
    }

    /// Whether it has gone by the Message-ID `message_id`, however either is written.
    pub fn is_called(&self, message_id: &str) -> bool {
        self.message_ids().any(|id| same_message_id(id, message_id))
    }
}

/// How a message stands on its server: all that changes of one while it stays itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    /// Where it is filed; as [`Header::mailboxes`].
    pub mailboxes: Vec<RemoteMailboxId>,
    pub flags: Flags,
    /// The tab of the Inbox its server sorts it into, where the server sorts mail: Ore's own guess
    /// is no word of the server's.
    pub category: Option<Category>,
}

/// How all the mail an account's server holds stands. Read a list at a time while the mail goes on
/// changing, it may be a little out of date in places, each its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Survey {
    /// How each message stands, by its name.
    pub standings: HashMap<RemoteRef, Standing>,
    /// The messages Ore holds that the server wouldn't say of now, there or gone.
    pub unsaid: HashSet<RemoteRef>,
    /// Those of them Ore lacked as it asked and should have, newest first: what came since the
    /// oldest message it read the account back to, and what is flagged, which Flagged shows however
    /// old it is.
    pub lacking: Vec<RemoteRef>,
}

/// What changed in one scope on the server since its cursor, to be applied whole: the messages
/// and the cursor past them are kept together or not at all, so a sync cut short starts again
/// from the last change set kept and never skips one. The store takes the parts in the order they
/// are listed here, so a message named among `vanished` is gone, whatever else names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeSet {
    pub scope: SyncScope,
    /// The scope's names went stale (an IMAP mailbox's UIDVALIDITY changed): how far it was read is
    /// forgotten before the rest is taken, and so is what the server calls each message it held, or,
    /// of the whole account, each message. A provider whose names never go stale never sets it.
    pub reset: bool,
    /// Messages new to Ore, or changed on the server. One already here keeps its place in Ore
    /// while only its flags, filing or preview change; one that says something else is another
    /// message now and takes the old one's place. A draft in another version stays, to be read anew.
    pub upserts: Vec<Header>,
    /// Flags changed on the server, for messages already here.
    pub flags: Vec<(RemoteRef, Flags)>,
    /// Messages filed elsewhere on the server, each with every mailbox it is in now.
    pub placements: Vec<(RemoteRef, Vec<RemoteMailboxId>)>,
    /// What messages already here changed by, from a server that says what changed of a message and
    /// not where that leaves it (Gmail's history): made over what the server last said of each.
    pub changed: Vec<(RemoteRef, Change<RemoteMailboxId>)>,
    /// Messages a server that sorts mail itself has in another category now, or may have.
    pub categories: Vec<(RemoteRef, Category)>,
    /// Messages the server no longer has.
    pub vanished: Vec<RemoteRef>,
    /// Messages it says nothing certain of: here, and left out of a list of all the server has (gone,
    /// or passed over as the mail moved while it was read, page after page), or named by the server,
    /// which wouldn't or couldn't describe them. Each is read again by its name, which says.
    pub left_out: Vec<RemoteRef>,
    /// The messages that came to the server since the scope was last read, from a server that tells
    /// them from those filed anew: of what is new to Ore, only these arrived. `None` when it
    /// doesn't: all of it did.
    pub came: Option<Vec<RemoteRef>>,
    /// Where the next sync of the scope starts; `None` keeps the cursor there is.
    pub cursor: Option<SyncCursor>,
    /// Reading back in time found the oldest message. Once found, it stays found until a reset.
    pub reached_end: bool,
    /// Which way it reads the scope.
    pub reading: Reading,
    /// The scope is read through: whatever the server has in it that Ore was to have is here once
    /// this is taken, so what is sought there ([`SyncState::sought`]) and not among it isn't there.
    /// For servers that call a message by the mailbox it is in alone.
    pub is_through: bool,
    /// Of one that leaves more to read on: since when all the mail that came is in, so that what is
    /// left brings no newer. `None` while it may.
    pub all_since: Option<Timestamp>,
    /// Of one that leaves more to read on: why the server wouldn't tell it now. It is asked again with the
    /// next pass over the account, not at once.
    pub refused: Option<ServerError>,
}

/// Which way a change set reads its scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// On toward the present, from where the scope was read up to; `more` when the server has
    /// more to say since, and the scope is read again from where this leaves it.
    On { more: bool },
    /// Back in time, past the oldest message the scope was read back to, as the person asked for
    /// older mail: what it brings was there all along, so none of it arrived, and how far the
    /// scope is read up to the present stays as it was. It never resets the scope.
    Back,
}

impl ChangeSet {
    /// A change set for `scope` that changes nothing yet.
    pub fn new(scope: SyncScope) -> Self {
        Self {
            scope,
            reset: false,
            upserts: Vec::new(),
            flags: Vec::new(),
            placements: Vec::new(),
            changed: Vec::new(),
            categories: Vec::new(),
            vanished: Vec::new(),
            left_out: Vec::new(),
            came: None,
            cursor: None,
            reached_end: false,
            reading: Reading::On { more: false },
            is_through: false,
            all_since: None,
            refused: None,
        }
    }

    /// A change set for `scope` that reads it back in time and changes nothing yet.
    pub fn older(scope: SyncScope) -> Self {
        Self { reading: Reading::Back, ..Self::new(scope) }
    }

    /// How far back in time the batch it lists says its scope has been read: when the middle one of its
    /// messages came. Servers list the newest first, but now and then an old message among them (one
    /// filed anew in an IMAP folder, or that Gmail lists out of its place), which says nothing of the
    /// mail between: whatever a few of them say, the middle one says how far the list has come.
    pub(crate) fn listed_to(&self) -> Option<Timestamp> {
        let mut received: Vec<Timestamp> = self.upserts.iter().map(|header| header.received).collect();
        received.sort_unstable();
        received.get(received.len() / 2).copied()
    }

    /// Whether the server has more to say since: the scope is read on again from where this leaves
    /// it. Never for a change set that reads back in time.
    pub fn more(&self) -> bool {
        self.reading == Reading::On { more: true }
    }

    /// What it leaves to read on of its scope, at `now`: new mail is what came
    /// [recently](new_mail::is_recent).
    pub fn rest(&self, now: Timestamp) -> Rest {
        match (&self.refused, self.all_since) {
            _ if !self.more() => Rest::Nothing,
            (Some(why), _) => Rest::Refused(why.clone()),
            (None, Some(since)) if !new_mail::is_recent(since, now) => Rest::Old,
            (None, _) => Rest::New,
        }
    }
}

/// What a change set leaves to read on of its scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rest {
    /// Nothing, or nothing it was to read: it is read up to the present, or was read back.
    Nothing,
    /// What the server has to say of old mail alone.
    Old,
    /// New mail too, perhaps.
    New,
    /// What the server wouldn't tell now, for this.
    Refused(ServerError),
}

/// A synced message's copy on its server: its name there, and where the server last said it is
/// filed and how it is flagged. The message itself shows what the person sees, which differs from
/// this while a change they made is on its way to the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerCopy {
    /// None while Ore doesn't know what the server calls it: it has another name than Ore knew it by,
    /// and which wasn't said. It is sought then in the mailbox it is in there, and until it is found its
    /// server is asked nothing of it ([`SyncState::sought`]).
    pub reference: Option<RemoteRef>,
    /// Sorted, without repeats, as a message's own mailboxes are.
    pub mailboxes: Arc<[MailboxId]>,
    pub flags: Flags,
    /// What it says, in its server's words, of a draft written here that the server would change in
    /// place ([`Provider::changes_drafts_in_place`](crate::Provider::changes_drafts_in_place)): none
    /// where the server wasn't heard say so since its latest save was uploaded.
    pub wording: Option<Wording>,
    /// Which version of a draft its server changes in place this is: what was read of another is no
    /// longer what it says. Of a draft written here, the last that was known to say what Ore uploaded.
    pub version: Option<DraftVersion>,
}

/// What a server's listing says a message says: who it is to, what about and how it starts, as
/// text to keep and compare with the same server's later word on it. Its files are left out, as
/// they may come after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wording(String);

impl Wording {
    /// One kept before, as [`as_str`](Self::as_str) gave it.
    pub fn new(kept: impl Into<String>) -> Self {
        Self(kept.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn of(header: &Header) -> Self {
        let named = |addresses: &[Address]| addresses.iter().map(|to| to.email.as_str()).collect::<Vec<_>>().join(" ");
        let lines =
            [named(&header.to), named(&header.cc), named(&header.bcc), header.subject.clone(), header.preview.clone()];
        Self(lines.join("\n"))
    }
}

impl ServerCopy {
    /// Where the server has the message filed, and how flagged.
    pub fn placement(&self) -> Placement {
        Placement { mailboxes: self.mailboxes.to_vec(), flags: self.flags }
    }

    /// The copy once the server has made `change` to it.
    pub fn changed_by(&self, change: &Change) -> Self {
        let Placement { mailboxes, flags } = change.applied_to(&self.placement());
        Self { mailboxes: mailboxes.into(), flags, ..self.clone() }
    }
}

/// What applying a change set did that the app acts on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// The messages that came in whole, in the order the server gave them, new to Ore or in the
    /// place of one that said something else: whose bodies are worth fetching ahead.
    pub inserted: Vec<MessageId>,
    /// The messages new to Ore that arrived: read past where their scope had been read up to the
    /// present ([`Progress::has_caught_up`]), not by its first read, a reset or a read-back, and said
    /// to have come where the server says which did ([`ChangeSet::came`]). One Ore came by beside
    /// sync, as opening its conversation did, arrives once sync says it came; one sync never spoke
    /// of, once it is found lacking and read, when it is new to its scope ([`Progress::is_new`]).
    /// What may be new mail ([`new_mail`](crate::new_mail)).
    pub arrived: Vec<MessageId>,
}

#[cfg(test)]
mod tests;
