//! The composer: messages being written, each in a pane of its own that the host shows
//! ([`view`]). One is in front at a time, the one the person writes in; the host puts a pane
//! away or brings it back, and says so ([`Dock::put_away`], [`Dock::bring_forward`]).
//!
//! A composer writes a [`Draft`]. It opens for a [`Request`]: a new message, an answer to one, or a
//! draft to go on with, a message whose sending was taken back among them. An answer or a draft
//! written elsewhere starts once the host has read the message it starts from ([`read`]). The
//! draft is kept in Drafts as the person writes, a moment after they pause ([`poll`]), and when
//! they close the composer; an empty one isn't kept. Discarding it deletes it; sending it hands it
//! to the host, which keeps it in its outbox until it has gone. The Send button's menu sends it
//! later instead, at a time it offers or one the person picks ([`ComposerHost::schedule`]). The
//! composer never changes mail itself: the host does each of these ([`ComposerHost`]).
//!
//! Once the person has set up an assistant, a composer writes with it: the message as they tell
//! it, or what they wrote over ([`ComposerHost::assist`], [`assisted`]).
//!
//! To, Cc and Bcc suggest people as a name or an address is typed in them, whom the person
//! exchanges mail with ([`ComposerHost::people_matching`]).
//!
//! Its keys work while the keyboard is in it, before its fields see them: ⌘Return or ⇧⌘D sends,
//! ⇧⌘A attaches files, ⇧⌘⌫ discards, ⌘J opens or closes the writing assistant, and ⌥⌘1 to ⌥⌘4 go
//! to To, Cc, Bcc and Subject. The menu bar offers the same commands on the composer in front ([`offers`],
//! [`run`]).

#![forbid(unsafe_code)]

mod asking;
mod assist;
mod autosave;
mod dock;
mod enclosed;
mod fields;
mod files;
mod following;
mod formatting;
mod keys;
mod leaving;
mod link;
mod panel;
mod pictures;
mod recipients;
mod scheduling;
mod start;
mod suggestions;
mod writing;

use ore_ai::{AskId, Setup, Task};
use ore_core::document::SourceId;
use ore_core::{AccountId, Address, Document, Draft, DraftId, MailStore, MessageId, OutgoingAttachment, Timestamp};
use ore_page::Picture;
use ore_ui::Scheme;
use ore_ui::keys::ShortcutGroup;
use rune::El;

use autosave::{Effect, Event};
use leaving::discard;

pub use assist::assisted;
pub use dock::{ComposerId, Dock};
pub use files::{FileBatch, Unattached};
pub use formatting::Format;
pub use keys::{Command, offers, run, takes};
pub use start::{Original, Request};
pub use writing::Field;

/// What the composer needs from the app that embeds it.
pub trait ComposerHost: 'static {
    fn store(&self) -> &MailStore;
    fn dock(&self) -> &Dock;
    fn dock_mut(&mut self) -> &mut Dock;
    /// Shows the pane `composer` is written in: a new one for one that just opened, or the one it
    /// has, wherever it is.
    fn show_composer(&mut self, composer: ComposerId);
    /// `composer` has closed: its pane goes.
    fn composer_closed(&mut self, composer: ComposerId);
    /// A draft id no draft has had, here or on any other device.
    fn new_draft_id(&mut self) -> DraftId;
    /// Reads `message`'s text, and its files when `files`, off the UI thread, for composer
    /// `composer` to start from; hands them back with [`read`].
    fn read_message(&mut self, composer: ComposerId, message: MessageId, files: bool);
    /// Reads the files at `paths` off the UI thread, one after the other, for a composer to
    /// attach; hands each back with [`attach`] as it is read.
    fn read_files(&mut self, batch: FileBatch, paths: Vec<std::path::PathBuf>);
    /// Keeps `draft` in Drafts as it stands: in place of `taken_from`, the draft written elsewhere
    /// it was taken up from, while that is there.
    fn save_draft(&mut self, draft: Draft, taken_from: Option<MessageId>);
    /// Throws draft `id` away: what is kept of it goes, here and on the server, and so does
    /// `taken_from`, the draft written elsewhere it was taken up from.
    fn discard_draft(&mut self, id: &DraftId, taken_from: Option<MessageId>);
    /// Sends `draft`, kept in Drafts just before: its composer has closed, and keeping it until it
    /// has gone is the host's.
    fn send(&mut self, draft: Draft);
    /// Sends `draft` at `at`, as [`ComposerHost::send`] sends it now: the host keeps it until then.
    fn schedule(&mut self, draft: Draft, at: Timestamp);
    /// The assistant as the person set it up: what the composer offers of it, and how the person
    /// writes.
    fn assistant(&self) -> &Setup;
    /// Asks the assistant for `task` off the UI thread, as the request it gives back; hands the
    /// answer back with [`assisted`].
    fn assist(&mut self, task: Task) -> AskId;
    /// Opens Settings on AI, for the person to finish setting the assistant up.
    fn set_up_assistant(&mut self);
    /// Up to `limit` people `typed` could mean, for an address field to suggest: whom the person
    /// exchanges mail with, never the person themselves.
    fn people_matching(&self, typed: &str, limit: usize) -> Vec<Address>;
    /// The message composer `composer`'s draft encloses, read as a page from the HTML it was
    /// written in, for the composer to show as it was written: `None` while it is being read,
    /// and where it has no HTML, which shows as its text.
    fn enclosed_page(&self, composer: ComposerId) -> Option<&Document>;
    /// How far picture `source` of composer `composer`'s enclosed page has come: one on the web
    /// the host won't fetch for it is [`Picture::Unavailable`].
    fn enclosed_picture(&self, composer: ComposerId, source: SourceId) -> Picture<'_>;
    /// How far the picture `content_id` the person set in composer `composer`'s message has come
    /// ([`Dock::pictures`]): decoded, it shows among the words; until then, its name does.
    fn picture(&self, composer: ComposerId, content_id: &str) -> Picture<'_>;
}

/// Opens a composer for `request`, or brings forward the one already open for it. False when
/// there is nothing to write from: no account, or no message to answer.
pub fn open<H: ComposerHost>(host: &mut H, request: Request) -> bool {
    start::open(host, request)
}

/// Opens a composer for a new message as `prefill` fills it in, carrying `files`, as Gmail's
/// Forward as Attachment does with the messages it forwards. False when there is no account to
/// write from.
pub fn open_with_files<H: ComposerHost>(
    host: &mut H,
    prefill: &ore_core::Prefill,
    files: Vec<OutgoingAttachment>,
) -> bool {
    start::open_with_files(host, prefill, files)
}

/// Starts a message from `text`, an email the assistant wrote for the person to read over and
/// send, at `now`: an answer to a message, as `answering` says, or a new one from the first
/// account. An answer to that message already being written comes forward and takes the text
/// where the person is in it. False when there is nothing to write from.
pub fn open_drafted<H: ComposerHost>(
    host: &mut H,
    answering: Option<(MessageId, ore_core::Answer)>,
    text: String,
    now: f64,
) -> bool {
    let request = match answering {
        Some((message, answer)) => Request::Answer(message, answer),
        None => Request::New(Box::default()),
    };
    start::open_saying(host, request, text, now)
}

/// Puts `text` in the message the composer in front writes, at `now`: over what is selected in
/// it, or where the caret is, as one step ⌘Z takes back. False when no composer is in front and
/// written in ([`Dock::takes_text`]).
pub fn insert<H: ComposerHost>(host: &mut H, text: &str, now: f64) -> bool {
    let Some(writing) = host.dock().front().and_then(|id| host.dock_mut().writing_mut(id)) else { return false };
    writing.insert(text, now);
    true
}

/// Starts composer `composer` with `original`, what the host read for it ([`ComposerHost::read_message`]).
pub fn read<H: ComposerHost>(host: &mut H, composer: ComposerId, original: Original) {
    start::read(host, composer, original);
}

/// Attaches file `index` of `batch`, by its place among the paths the host was given
/// ([`ComposerHost::read_files`]), at `now`: `read` is the file, or why it couldn't be attached.
pub fn attach<H: ComposerHost>(
    host: &mut H,
    batch: FileBatch,
    index: usize,
    read: Result<OutgoingAttachment, Unattached>,
    now: f64,
) {
    files::came(host, batch, index, read, now);
}

/// Throws draft `id` away, here and wherever it was kept, as the person asked from outside its
/// composer: the composer writing it, if one is, closes unsaved, so it can't keep it again.
pub fn discard_draft<H: ComposerHost>(host: &mut H, id: &DraftId) {
    match host.dock().writing_draft(id) {
        Some(composer) => discard(host, composer),
        None => host.discard_draft(id, None),
    }
}

/// Opens the front composer's writing assistant, or closes it, as ⌘J does. False when no
/// composer is in front and written in.
pub fn assist<H: ComposerHost>(host: &mut H) -> bool {
    let Some(id) = host.dock().front().filter(|&id| host.dock().writing(id).is_some()) else { return false };
    assist::toggle(host, id);
    true
}

/// Keeps each draft due to be kept at `now`. True when one was: the store changed.
pub fn poll<H: ComposerHost>(host: &mut H, now: f64) -> bool {
    let due: Vec<ComposerId> = host
        .dock_mut()
        .composers_mut()
        .filter_map(|composer| {
            let writing = composer.writing_mut()?;
            (writing.saving.step(Event::Tick { now }) == Effect::Save).then_some(composer.id)
        })
        .collect();
    for &id in &due {
        save(host, id);
    }
    !due.is_empty()
}

/// Keeps every draft that has changed since it was last kept: the window is closing.
pub fn leave_all<H: ComposerHost>(host: &mut H) {
    let edited: Vec<ComposerId> = host
        .dock_mut()
        .composers_mut()
        .filter_map(|composer| {
            let writing = composer.writing_mut()?;
            (writing.saving.step(Event::Leave) == Effect::Save).then_some(composer.id)
        })
        .collect();
    for id in edited {
        save(host, id);
    }
}

/// Moves the composers writing from `account`, which is being removed with its drafts, to the
/// first account that stays, kept there at once, saying so; with none staying they stay open, kept
/// nowhere. Those getting ready to answer or go on with one of its messages close. Ask it before
/// the account leaves the store.
pub fn account_removed<H: ComposerHost>(host: &mut H, account: AccountId) {
    following::account_removed(host, account);
}

/// Moves each composer on from what the accounts no longer offer: ask it once an account is added
/// or edited, or its server lists the addresses it sends from. An address its account no longer
/// sends from gives way to the account's own, saying so; a message kept nowhere goes to the first
/// account there is. True when a composer changed.
pub fn follow_accounts<H: ComposerHost>(host: &mut H) -> bool {
    following::follow_accounts(host)
}

/// Composer `id` as its pane shows it, filling it; none once it has closed. Its menus go into
/// `layer`.
pub fn view<H: ComposerHost>(host: &H, id: ComposerId, scheme: &Scheme, layer: &mut Vec<El>) -> Option<El> {
    panel::view(host, id, scheme, layer)
}

/// Closes composer `id`, keeping its draft as it stands, as its pane closes. One kept nowhere,
/// with something in it, asks first.
pub fn close<H: ComposerHost>(host: &mut H, id: ComposerId) {
    leaving::close(host, id);
}

/// Opens a composer for `opened_for` at `stage`, in front, in a pane the host opens for it.
fn open_pane<H: ComposerHost>(host: &mut H, opened_for: dock::Opened, stage: dock::Stage) -> ComposerId {
    let id = host.dock_mut().add(opened_for, stage);
    host.show_composer(id);
    id
}

/// Brings composer `id` to the front, its pane with it.
fn bring_forward<H: ComposerHost>(host: &mut H, id: ComposerId) {
    host.dock_mut().bring_forward(id);
    host.show_composer(id);
}

/// Takes composer `id` out of the window, its pane with it, and gives it back.
fn close_pane<H: ComposerHost>(host: &mut H, id: ComposerId) -> Option<dock::Composer> {
    let closed = host.dock_mut().remove(id)?;
    host.composer_closed(id);
    Some(closed)
}

/// What the composer in front asks, laid over the window above everything else.
pub fn overlays<H: ComposerHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    asking::overlays(host, scheme, layer);
}

/// The front composer's keys, as Settings lists them.
pub fn shortcuts() -> ShortcutGroup {
    ShortcutGroup { title: "Writing", shortcuts: keys::shortcuts() }
}

/// Keeps composer `id`'s draft as it stands, unless there is nothing in it or nowhere to keep it:
/// what was kept before stays until the composer closes.
fn save<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let Some(writing) = host.dock().writing(id) else { return };
    if writing.draft.has_content() && following::is_kept_somewhere(host, id) {
        let (draft, taken_from) = (writing.draft.clone(), writing.taken_from);
        host.save_draft(draft, taken_from);
    }
}

#[cfg(test)]
mod tests;
