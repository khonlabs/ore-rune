//! Ore's headless mail domain. No UI, no GPU, no I/O: everything above it (features and the
//! desktop app) reads mail through [`MailStore`] and changes it only by applying a
//! [`MailIntent`], so the UI says *what* the person wants and the store decides *how*.

#![forbid(unsafe_code)]

mod account;
pub mod adding;
mod address;
pub mod avatar;
mod body;
pub mod category;
mod change;
pub mod charset;
pub mod chat;
pub mod compose;
pub mod copied;
pub mod density;
pub mod document;
mod draft;
pub mod file_risk;
pub mod filename;
pub mod filter;
pub mod fixture;
pub mod formatting;
mod ids;
mod intent;
pub mod later;
mod likeness;
mod mailbox;
mod message;
pub mod new_mail;
pub mod newer;
pub mod open_conversation;
pub mod outbox;
mod outgoing;
pub mod people;
pub mod picture;
mod platform;
mod remote;
pub mod renderer;
pub mod request;
pub mod retry;
mod scope;
pub mod search;
mod secret;
pub mod selection;
mod server;
pub mod server_search;
mod store;
mod subject;
pub mod sync;
pub mod thread_search;
mod unsubscribe;
mod upload;
mod weight;

pub use account::{
    Account, AccountEdit, Delivery, Directory, Organization, Provider, Revocation, SenderAlias, SortedSender,
};
pub use address::{
    Address, Typed, addr_spec, ascii_domain, breaks_line, choosing_entry, ends_line, finished_entries,
    is_complete_address, is_envelope_path, joined_lines, parse_typed, pasted_entries, phrase, same_email, single_line,
    typed_entries, typing_entry, unescape_quoted_pairs, without_comments,
};
pub use body::{Body, Content, InlineImage};
pub use category::{Categories, Category, Tabs, Traits};
pub use change::{Change, Placement, Refile};
pub use compose::{Answer, replies_to};
pub use document::Document;
pub use draft::{Doubt, Draft, LeftOut, Missing, Signature, TakenUp, Unsendable, picture_label};
pub use filter::Filter;
pub use formatting::Formatting;
pub use ids::{AccountId, MailboxId, MessageId, OutboxId, ThreadId};
pub use intent::{Action, MailIntent};
pub use jiff::Timestamp;
pub use jiff::tz::TimeZone;
pub use likeness::Likeness;
pub use mailbox::{Discarded, Labeled, Mailbox, MailboxRole};
pub use message::{Attachment, Attachments, Flags, Message, NewMessage};
pub use open_conversation::OpenConversation;
pub use outbox::{Earlier, Left, Leftover, Phase, Queued, Receipt, SentCopy, Went};
pub use outgoing::{DraftId, Enclosed, Enclosure, Envelope, OutgoingAttachment, OutgoingMessage, Prefill, Stamp};
pub use platform::Platform;
pub use remote::{
    Applied, Behind, ChangeSet, Cursors, DraftVersion, Header, Known, Progress, Reading, RemoteMailbox,
    RemoteMailboxId, RemoteRef, Rest, SearchToken, ServerCopy, Standing, Survey, SyncCursor, SyncScope, SyncState,
    Wording,
};
pub use request::{Call, Deletion, Outcome, Request, Stage, Work};
pub use scope::Scope;
pub use search::{Location, SearchQuery};
pub use secret::Secret;
pub use selection::{Carried, Selection};
pub use server::{Protocol, Security, Server, Servers};
pub use server_search::{Reached, SearchArea, SearchHits, SearchPage, ServerHits, ServerSearch};
pub use store::{
    AccountRecord, Changes, Deed, DeedId, Filtered, Gathered, Gathering, MailStore, PendingWork, Saved, SavedMessage,
    Seen, SoughtDeletion, StoreError, TabCounts, Undo, normalize_message_id,
};
pub use subject::{base_subject, display_subject, forward_subject, reply_subject};
pub use sync::{ServerError, TurnedDown};
pub use thread_search::ThreadSearch;
pub use unsubscribe::Unsubscribe;
pub use upload::{DraftSave, Hold, RefusedDraft, SaveOutcome, SavedCopy, Upload, UploadTry};
pub use weight::{LimitSetBy, MessageLimit};
