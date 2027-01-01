//! The composer: messages being written, docked in the window's bottom-trailing corner. One is
//! expanded at a time, in the corner or filling the window; the rest wait minimized to their title
//! bars beside it.
//!
//! A composer writes a [`Draft`]. It opens for a [`Request`]: a new message, an answer to one, or a
//! draft to go on with; and again for a message whose sending was taken back ([`go_on`]). An answer or a draft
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
//! [`run`]). What is typed while it is on one of its buttons is no key of the window's either
//! ([`holds_keyboard`]).

#![forbid(unsafe_code)]

mod answering;
mod asking;
mod assist;
mod autosave;
mod dock;
mod dropping;
mod elsewhere;
mod enclosed;
mod fields;
mod files;
mod following;
mod formatting;
mod inline;
mod keys;
mod leaving;
mod left_out;
mod link;
mod panel;
mod picked;
mod pictures;
mod preparing;
mod quitting;
mod ready;
mod recipients;
mod scheduling;
mod sheet;
mod start;
mod suggestions;
mod writing;

use ore_ai::{AskId, Setup, Task};
use ore_core::copied::CopiedPicture;
use ore_core::document::SourceId;
use ore_core::{AccountId, Address, Document, Draft, DraftId, MailStore, MessageId, OutgoingAttachment, Timestamp};
use ore_page::Picture;
use ore_ui::Scheme;
use ore_ui::keys::{Keyboard, Keymap, ShortcutGroup};
use rune::{El, Tx};

use autosave::{Effect, Event};
use dock::Stage;
use leaving::discard;

pub use assist::assisted;
pub use dock::{ComposerId, Dock, Seat};
pub use files::{FileBatch, Unattached};
pub use formatting::Format;
pub use keys::{ASSIST, Command, holds_keyboard, offers, run};
pub use quitting::Quit;
pub use start::{Enclosing, Original, Reads, Request, Says};
pub use writing::Field;

/// What the composer needs from the app that embeds it.
pub trait ComposerHost: 'static {
    fn store(&self) -> &MailStore;
    fn dock(&self) -> &Dock;
    fn dock_mut(&mut self) -> &mut Dock;
    /// The keyboard as the person set it up in Settings, with their own keys.
    fn keyboard(&self) -> Keyboard<'_>;
    /// A draft id no draft has had, here or on any other device.
    fn new_draft_id(&mut self) -> DraftId;
    /// Reads what `reads` says of `message` off the UI thread, for composer `composer` to start from;
    /// hands it back with [`read`].
    fn read_message(&mut self, composer: ComposerId, message: MessageId, reads: Reads);
    /// Reads the files at `paths` off the UI thread, one after the other, for a composer to
    /// attach; hands each back with [`attach`] as it is read. Each is read no further than
    /// [`Dock::takes`] says as its turn comes, and one no longer waited for gives its turn to the next:
    /// a file on a server that stopped answering holds up none of the rest once the person stops it.
    fn read_files(&mut self, batch: FileBatch, paths: Vec<std::path::PathBuf>);
    /// The pictures among the words of `html`, which the person pasted, in the order they come.
    fn copied_pictures(&self, html: &str) -> Vec<CopiedPicture>;
    /// Gets the pictures at `addresses`, which the person pasted along with words
    /// ([`copied_pictures`](Self::copied_pictures)), off the UI thread; hands each back with [`attach`] as it
    /// comes, one of a kind mail shows, or [`Unattached::Unavailable`].
    fn fetch_pictures(&mut self, batch: FileBatch, addresses: Vec<String>);
    /// Opens `file`, attached to a message being written, in the app the system opens its kind with: a copy,
    /// as what is attached stays as it is.
    fn open_file(&mut self, file: OutgoingAttachment, tx: &mut Tx);
    /// Keeps `draft` in Drafts as it stands, and gives the message it is filed as there, none when it
    /// couldn't be: in place of `filed`, the draft written elsewhere it was taken up from, while that
    /// is there.
    fn save_draft(&mut self, draft: Draft, filed: Option<MessageId>) -> Option<MessageId>;
    /// The person is done with draft `id` for now, its composer closed: what is kept of it can go to
    /// its server without waiting for more.
    fn finish_draft(&mut self, id: &DraftId);
    /// Throws draft `id` away: what is kept of it goes, here and on the server, and so does `filed`,
    /// the draft written elsewhere it was taken up from.
    fn discard_draft(&mut self, id: &DraftId, filed: Option<MessageId>);
    /// Sends `draft`, kept in Drafts just before where its account has one: its composer has closed,
    /// and keeping it until it has gone is the host's, or handing it back should it not go
    /// ([`go_on`]).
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
    /// How far picture `source` of composer `composer`'s enclosed page has come.
    fn enclosed_picture(&self, composer: ComposerId, source: SourceId) -> Picture<'_>;
    /// Whether the pictures on the web of composer `composer`'s enclosed page load; until they do,
    /// their words stand for them.
    fn loads_enclosed_from_web(&self, composer: ComposerId) -> bool;
    /// How far the picture `content_id` the person set in composer `composer`'s message has come
    /// ([`Dock::pictures`]): decoded, it shows among the words; until then, its name does.
    fn picture(&self, composer: ComposerId, content_id: &str) -> Picture<'_>;
    /// Whether the reader shows the conversation `message` is in: an answer to it is written under
    /// it there, as Gmail writes one, rather than in the corner.
    fn answers_here(&self, message: MessageId) -> bool;
    /// Whether the reader still waits for what `message` says: it comes above the answers written
    /// under it, and moves them down.
    fn awaits_text_of(&self, message: MessageId) -> bool;
}

/// Opens a composer for `request`, or brings forward the one already open for it. False when
/// there is nothing to write from: no account, or no message to answer.
pub fn open<H: ComposerHost>(host: &mut H, request: Request) -> bool {
    start::open(host, request)
}

/// Goes on with `draft`, which left Drafts to be sent and is to be written on: taken back, or it couldn't go.
/// The composer that sent it opens as it was, or another does where none here did, and puts it back in Drafts
/// at once. With no Drafts to put it in, the composer holds it until there is one, and asks before it
/// closes. `was_for` is the time it waited for, which the composer offers to schedule it for again.
pub fn go_on<H: ComposerHost>(host: &mut H, draft: Draft, was_for: Option<Timestamp>) {
    start::go_on(host, draft, was_for);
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

/// Opens a composer for `request` as [`open`] does, its message saying `text`, an email the assistant
/// wrote for the person to read over and send, at `now`. An answer already being written comes
/// forward and takes the text where the person is in it. False when there is nothing to write from.
pub fn open_drafted<H: ComposerHost>(host: &mut H, request: Request, text: String, now: f64) -> bool {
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

/// Sends the message the composer in front writes, as ⌘Return does, or has it say why it can't go as it is.
/// False when none is in front.
pub fn send<H: ComposerHost>(host: &mut H) -> bool {
    let Some(id) = host.dock().front() else { return false };
    leaving::send(host, id);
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

/// Opens the writing assistant of the composer in front, or closes it, as ⌘J does. False when no
/// composer is in front and written in.
pub fn assist<H: ComposerHost>(host: &mut H) -> bool {
    let Some(id) = host.dock().front().filter(|&id| host.dock().writing(id).is_some()) else { return false };
    assist::toggle(host, id);
    true
}

/// Puts the files that have come where they can go now, and keeps each draft due to be kept at `now`, but
/// for one that left Drafts by other hands ([`follow_drafts`]). True when one was kept, a file went in, or
/// a composer began to ask: what shows changed. Lets go of the composers whose messages left the outbox: none
/// of those can come back.
pub fn poll<H: ComposerHost>(host: &mut H, now: f64) -> bool {
    let store = host.store();
    let waits = |draft: &DraftId| store.outbox().any(|queued| queued.draft.id == *draft);
    let gone: Vec<DraftId> = host.dock().sent().filter(|draft| !waits(draft)).cloned().collect();
    for draft in &gone {
        host.dock_mut().forget_sent(draft);
    }
    let asked = follow_drafts(host);
    let open: Vec<ComposerId> = host.dock().composers().iter().map(|composer| composer.id).collect();
    let mut took = false;
    for id in open {
        took |= files::take_in(host, id, now);
        took |= pictures::bring_along(host, id, now);
    }
    let due: Vec<ComposerId> = host
        .dock_mut()
        .composers_mut()
        .filter_map(|composer| (composer.tick(now) == Effect::Save).then_some(composer.id))
        .collect();
    let mut kept = false;
    for id in due {
        kept |= save(host, id);
    }
    kept || asked || took
}

/// Whether the app may quit with nothing of what is being written lost, a message kept nowhere or files still
/// on their way into one say, and no message sent that waits for its files to go: each draft is then kept as
/// it stands. Where one would be, its composer asks about it in front of the others, or says that it is waited
/// for; what comes of it comes from [`quit_answered`].
pub fn may_quit<H: ComposerHost>(host: &mut H) -> bool {
    quitting::may_quit(host)
}

/// What came of what quitting waits on, once ([`may_quit`]): none while the composer still asks, or its
/// message is yet to go. Gone on with, quitting asks again, for the next composer to ask about its own.
pub fn quit_answered<H: ComposerHost>(host: &mut H) -> Option<Quit> {
    quitting::answered(host)
}

/// Keeps every draft that has changed since it was last kept, and throws away those that hold nothing
/// of the person's own, as closing each composer does: the window is closing.
pub fn leave_all<H: ComposerHost>(host: &mut H) {
    let open: Vec<ComposerId> = host.dock().composers().iter().map(|composer| composer.id).collect();
    for id in open {
        leaving::leave(host, id);
    }
}

/// Moves the composers writing from `account`, which is being removed with its drafts, to the
/// first account that stays, kept there at once, saying so; with none staying they stay open, kept
/// nowhere. Those getting ready to answer or go on with one of its messages close. Ask it before
/// the account leaves the store.
pub fn account_removed<H: ComposerHost>(host: &mut H, account: AccountId) {
    following::account_removed(host, account);
}

/// Keeps each message kept nowhere, once an account can: in its account's Drafts, or, its own gone,
/// in those of the first account that has one. Ask it once an account is added, or its server lists
/// its mailboxes. True when a composer changed.
pub fn follow_accounts<H: ComposerHost>(host: &mut H) -> bool {
    following::follow_accounts(host)
}

/// Has each composer whose draft left Drafts by other hands, sent or deleted on the person's phone
/// say, ask whether to go on with it, and one whose draft is back there no longer: ask it once mail
/// may have changed. True when one began to ask or no longer does.
pub fn follow_drafts<H: ComposerHost>(host: &mut H) -> bool {
    following::follow_drafts(host)
}

/// The dock's layers, for the window to lay over its content. The From menu goes into `layer`.
pub struct Layers {
    /// The composers in the corner, side by side along the window's foot: none while none is
    /// there. What else lies along the foot keeps clear of them ([`footprint`]).
    pub corner: Option<El>,
    /// While a composer fills the window, the dimming behind it and that one, over all the rest.
    pub full_size: Vec<El>,
}

pub fn view<H: ComposerHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> Layers {
    panel::dock(host, scheme, layer)
}

/// The answers written under the conversation the reader shows ([`ComposerHost::answers_here`]),
/// oldest first, for the reader to lay under its last message: none while none is. What they lay
/// over the window, the From menu say, goes into `layer`.
pub fn inline<H: ComposerHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> Option<El> {
    inline::view(host, scheme, layer)
}

/// Where a composer writes `message`, a draft kept in Drafts, or one written elsewhere it took up,
/// for the person to see: none while none does, and while the one that does waits out of sight for
/// its conversation to show again. What the draft says is there, as the person writes it, and in
/// the message only as it was last kept.
pub fn written_in<H: ComposerHost>(host: &H, message: MessageId) -> Option<Seat> {
    let composer = host.dock().composers().iter().find(|composer| composer.filed() == Some(message))?;
    inline::shown_at(host, composer)
}

/// Moves each answer written under a conversation on from what the reader shows now: ask it
/// whenever that may have changed. One whose message is gone moves to the corner; one the person
/// wrote nothing in goes; the rest wait out of the front for their conversation to show again.
/// True when one moved.
pub fn follow_reader<H: ComposerHost>(host: &mut H) -> bool {
    inline::follow_reader(host)
}

/// Whether an answer comes up under its conversation in this change. What it starts from is read on
/// another thread, so the change isn't the press that asked for it, but moves as that does.
pub fn comes_up<H: ComposerHost>(host: &H) -> bool {
    inline::comes_up(host)
}

/// How far from the window's trailing edge the composers in the corner reach along its foot, for
/// what else lies there, notices say, to keep clear of: none while none is there. Where the window
/// is too narrow for them they take less.
pub fn footprint(dock: &Dock) -> f32 {
    panel::footprint(dock)
}

/// What the composer in front asks. It lies over all that may be open as it asks: quitting asks from over
/// whatever covers the window.
pub fn overlays<H: ComposerHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    asking::overlays(host, scheme, layer);
}

/// The keys of the composer in front as `keymap` has them, as Settings lists them.
pub fn shortcuts(keymap: &Keymap) -> ShortcutGroup {
    ShortcutGroup { title: "Writing", shortcuts: keys::shortcuts(keymap) }
}

/// Keeps composer `id`'s draft as it stands, unless there is nothing in it: what was kept before
/// stays until the composer closes. One yet to start keeps what is typed ahead of that ([`start::ahead`]).
/// With nowhere to keep it, it waits for somewhere ([`follow_accounts`]). True when it was kept.
pub(crate) fn save<H: ComposerHost>(host: &mut H, id: ComposerId) -> bool {
    let somewhere = following::is_kept_somewhere(host, id);
    elsewhere::part_if_moved_on(host, id);
    let Some(composer) = host.dock().composer(id) else { return false };
    let draft = match &composer.stage {
        Stage::Writing(writing) => Some(writing.to_keep()),
        Stage::Preparing(preparing) => start::ahead(host.store(), composer.opened_for, preparing),
    };
    let filed = composer.filed();
    let Some(draft) = draft.filter(Draft::has_content) else { return false };
    let filed = if somewhere { host.save_draft(draft, filed).or(filed) } else { filed };
    let Some(composer) = host.dock_mut().composer_mut(id) else { return false };
    if somewhere {
        composer.kept_as(filed);
    } else {
        let waits = composer.saving_mut().step(Event::NowhereToKeep);
        debug_assert_eq!(waits, Effect::None, "there is nothing to do until there is somewhere");
    }
    somewhere
}

#[cfg(test)]
mod tests;
