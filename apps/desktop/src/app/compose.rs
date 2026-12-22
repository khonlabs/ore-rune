//! What the app does for the composers docked in its window. The message an answer, or a draft
//! written elsewhere, starts from is read on the disk thread ([`App::read_original`]); one not on
//! this computer is downloaded from its server first, and read once it came ([`Originals`]). The
//! files the person attaches are read on a worker of their own ([`Attaching`]). Drafts are kept in
//! and thrown out of the store, from which the disk writes them as it writes every change; a message
//! sent goes to the outbox (`outbox.rs`). A `mailto:` link, from a message or from the system,
//! opens a composer filled in as it asks.

use std::collections::{HashSet, VecDeque};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use ore_core::selection::Event;
use ore_core::{
    AccountId, Answer, Draft, DraftId, Message, MessageId, OutgoingAttachment, OutgoingMessage, Platform, Prefill,
    Scope, file_risk,
};
use ore_feature_assistant::Drafted;
use ore_feature_composer::{self as composer, ComposerId, FileBatch, Original, Quit, Request, Unattached};
use ore_feature_message_list as message_list;
use ore_feature_workspace::Shows;
use ore_mime::{content_id, mailto};
use ore_ui::format;
use rune::{QuitResponse, Tx};

use super::disk::{FileWanted, OriginalWanted};
use super::wake::Wake;
use super::{MailEvent, random_bytes, stamp};
use crate::App;

mod originals;

use originals::Effect;
pub(crate) use originals::Originals;

/// A file read for a composer: its place among the batch's paths, and the file, or why it can't be
/// attached.
pub(crate) struct FileRead {
    batch: FileBatch,
    index: usize,
    read: Result<OutgoingAttachment, Unattached>,
}

/// Reads the files the person attaches, each batch on a worker of its own, so a large file holds
/// up no frame, and one after the other, each handed to the window as it is read.
pub(crate) struct Attaching {
    /// Where the workers hand what they read, and the window takes it from.
    read: Sender<FileRead>,
    attached: Receiver<FileRead>,
    wake: Wake,
}

impl Attaching {
    pub(crate) fn new(wake: Wake) -> Self {
        let (read, attached) = mpsc::channel();
        Self { read, attached, wake }
    }

    /// Reads the files at `paths` for `batch`; each comes in [`Attaching::attached`].
    fn start(&self, batch: FileBatch, paths: Vec<PathBuf>) {
        // Named now, for when no worker starts to read them.
        let names: Vec<String> = paths.iter().map(|path| name(path)).collect();
        let (read, wake) = (self.read.clone(), self.wake.clone());
        let started = rune::task::spawn("ore-attach", move || {
            for (index, path) in paths.iter().enumerate() {
                // Sending fails only once the window has gone, and with it anyone to read for.
                if read.send(FileRead { batch, index, read: read_file(path) }).is_err() {
                    return;
                }
                wake.wake();
            }
        });
        if started.is_err() {
            for (index, name) in names.into_iter().enumerate() {
                // The receiving end is this one's own, so it is there to take it.
                self.read.send(FileRead { batch, index, read: Err(Unattached::Unreadable(name)) }).ok();
            }
        }
    }

    /// The files read since the last look.
    fn attached(&self) -> impl Iterator<Item = FileRead> + '_ {
        self.attached.try_iter()
    }
}

/// The file at `path`, read whole, going out under its name and the type its extension gives it;
/// or why it can't be attached.
fn read_file(path: &Path) -> Result<OutgoingAttachment, Unattached> {
    let name = name(path);
    let data = read_bytes(path, &name)?;
    let mime_type = file_risk::mime_type(&name).to_owned();
    Ok(OutgoingAttachment { name, mime_type, data: data.into() })
}

/// The bytes of the file at `path`, called `name`, or why it can't be attached: it is no file to
/// read to its end (a folder, or a pipe or device, which would hold its whole batch up for good),
/// or it is larger than a message can carry.
fn read_bytes(path: &Path, name: &str) -> Result<Vec<u8>, Unattached> {
    let largest = OutgoingMessage::MOST_FILES;
    let unreadable = || Unattached::Unreadable(name.to_owned());
    let too_large = || Unattached::TooLarge(name.to_owned());
    // Looked at before it is opened: opening a pipe waits for whoever writes to it.
    let found = std::fs::metadata(path).map_err(|_| unreadable())?;
    if !found.is_file() {
        return Err(unreadable());
    }
    if found.len() > largest {
        return Err(too_large());
    }
    let mut data = Vec::new();
    // A file that grew since is read no further than a byte past the largest.
    File::open(path).and_then(|file| file.take(largest + 1).read_to_end(&mut data)).map_err(|_| unreadable())?;
    if data.len() as u64 > largest {
        return Err(too_large());
    }
    Ok(data)
}

/// The name a file goes out under: its own, as the composer showed it while it came.
fn name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

impl App {
    /// Whether the reader shows the conversation `message` is in, in a pane of the tab that shows:
    /// an answer to it is written under it there.
    pub(crate) fn reads_conversation_of(&self, message: MessageId) -> bool {
        let Some(open) = self.selection.open() else { return false };
        self.shows_pane(Shows::Page)
            && self.store.message(open).is_some()
            && self.store.message(message).is_some()
            && self.store.is_in_conversation(message, open)
    }

    /// Whether the app may quit now, asked as the person or the system quits it: not while what is
    /// being written would lose something by it. The composer asks about that first, Settings
    /// closing not to cover it, and [`App::follow_quit`] takes the answer.
    pub(crate) fn may_quit(&mut self, _: &mut Tx) -> QuitResponse {
        if composer::may_quit(self) {
            return QuitResponse::Quit;
        }
        self.close_settings();
        QuitResponse::Defer
    }

    /// Goes on quitting, or calls it off, once the person answered what a composer asked about it:
    /// a restart into an update waits for this as well.
    pub(super) fn follow_quit(&mut self, tx: &mut Tx) {
        match composer::quit_answered(self) {
            Some(Quit::GoOn) => tx.request_quit(),
            Some(Quit::Stay) => tx.cancel_quit(),
            None => {}
        }
    }

    /// Whether there is an account to write from.
    pub(crate) fn can_write(&self) -> bool {
        !self.store.accounts().is_empty()
    }

    /// Opens a composer for a new message, from the account of the mailbox the window shows, or
    /// the first. False when there is none.
    pub(crate) fn new_message(&mut self) -> bool {
        let prefill = Prefill { account: self.shown_account(), ..Prefill::default() };
        composer::open(self, Request::New(Box::new(prefill)))
    }

    /// The account of the mailbox the window shows; `None` while it shows several accounts' mail.
    pub(crate) fn shown_account(&self) -> Option<AccountId> {
        let Scope::Mailbox(mailbox) = self.scope else { return None };
        self.store.mailbox(mailbox).map(|mailbox| mailbox.account)
    }

    /// Writes the message `link` asks for, a `mailto:` link from a message or from the system:
    /// once the mail is open, if it isn't yet. False when `link` isn't a `mailto:` link.
    pub(crate) fn write_to(&mut self, link: &str) -> bool {
        let Some(prefill) = mailto::parse(link) else { return false };
        self.step_mail(MailEvent::Write(Box::new(prefill)));
        true
    }

    /// The system opened `link` with Ore: a `mailto:` link, the only kind Ore takes.
    pub(crate) fn open_url(&mut self, link: &str, _: &mut Tx) {
        self.write_to(link);
    }

    /// Opens a composer for each message `mailto:` links asked for, in order, from the account of
    /// the mailbox the window shows, or the first. Settings closes first, not to cover them.
    pub(crate) fn write_links(&mut self, messages: Vec<Prefill>) {
        self.close_settings();
        let account = self.shown_account();
        for prefill in messages {
            if !composer::open(self, Request::New(Box::new(Prefill { account, ..prefill }))) {
                self.tell("Add an account first, then open the email link again.".to_owned());
                return;
            }
        }
    }

    /// Says that the messages `mailto:` links asked for can't be written: the mail can't be
    /// opened. Settings closes first, not to cover what it says.
    pub(crate) fn links_unwritten(&mut self) {
        self.close_settings();
        self.tell("Ore can’t open its mail right now, so the email link couldn’t be opened.".to_owned());
    }

    /// Opens a composer for a new message filled in as `prefill` asks.
    pub(crate) fn write(&mut self, prefill: Prefill) {
        if !composer::open(self, Request::New(Box::new(prefill))) {
            self.tell("Ore can’t write the message: there’s no account to send it from.".to_owned());
        }
    }

    /// Has a composer take `text`, an email the assistant wrote in its chat, as `how` says, at
    /// `now` on the window's clock: the person reads it over there, and sends it themselves.
    pub(crate) fn write_drafted(&mut self, how: Drafted, text: String, now: f64) {
        let written = match how {
            Drafted::Insert => composer::insert(self, &text, now),
            Drafted::Reply(message) => composer::open_drafted(self, Some((message, Answer::Reply)), text, now),
            Drafted::ReplyAll(message) => composer::open_drafted(self, Some((message, Answer::ReplyAll)), text, now),
            Drafted::New => composer::open_drafted(self, None, text, now),
        };
        if !written {
            self.tell("Ore can’t write the message: there’s no account to send it from.".to_owned());
        }
    }

    /// A draft id no draft has had, here or on any other device: a random UUID.
    pub(crate) fn new_draft_id(&mut self) -> DraftId {
        DraftId::random(random_bytes())
    }

    /// Reads `message`'s text, and its files when `files`, for composer `composer` to start from:
    /// from the disk, or from its server when its body isn't on this computer.
    pub(crate) fn read_original(&mut self, composer: ComposerId, message: MessageId, files: bool) {
        self.step_originals(originals::Event::Open { composer, message, files });
    }

    /// The disk read composer `composer`'s original as `original`.
    pub(crate) fn original_read(&mut self, composer: ComposerId, original: Original) {
        self.step_originals(originals::Event::Read(composer, original));
    }

    /// `message` came from its server, or couldn't (not `came`). True when a composer waiting for
    /// it started.
    pub(crate) fn original_downloaded(&mut self, message: MessageId, came: bool) -> bool {
        self.step_originals(originals::Event::Downloaded { message, came })
    }

    /// Forgets what composers closed since waited for: those of an account removed, whose
    /// downloads end with it unreported.
    pub(crate) fn forget_closed_originals(&mut self) {
        let dock = &self.dock;
        self.originals.retain(|composer| dock.is_preparing(composer));
    }

    /// Moves the composers waiting for their originals on by `event`, doing what that asks. True
    /// when one started.
    fn step_originals(&mut self, event: originals::Event) -> bool {
        let mut events = VecDeque::from([event]);
        let mut started = false;
        while let Some(event) = events.pop_front() {
            for effect in self.originals.step(event) {
                match effect {
                    Effect::Read { composer, message, files } => {
                        if !self.read_from_disk(composer, message, files) {
                            events.push_back(originals::Event::Unreadable(composer));
                        }
                    }
                    Effect::Download(message) => {
                        if !self.download_original(message) {
                            events.push_back(originals::Event::Downloaded { message, came: false });
                        }
                    }
                    Effect::Start(composer, original) => {
                        composer::read(self, composer, original);
                        started = true;
                    }
                }
            }
        }
        started
    }

    /// Has the disk read `message` for composer `composer`, with its files when `files`, once what
    /// changed is written: what came from its server among it. False when the disk is gone, which
    /// the window hears.
    fn read_from_disk(&mut self, composer: ComposerId, message: MessageId, files: bool) -> bool {
        let mut wanted = OriginalWanted { message, listed: HashSet::new(), files: Vec::new() };
        for file in self.store.message(message).into_iter().flat_map(Message::files) {
            wanted.listed.extend(file.content_id.as_deref().map(content_id::normalized));
            if files {
                wanted.files.push(FileWanted {
                    part: file.part.clone(),
                    name: file.file_name(Platform::current()),
                    mime_type: file.mime_type.clone(),
                });
            }
        }
        self.save_changes();
        self.disk.original(composer, wanted)
    }

    /// Reads the files at `paths` for `batch`, off the UI thread.
    pub(crate) fn read_files(&mut self, batch: FileBatch, paths: Vec<PathBuf>) {
        self.attaching.start(batch, paths);
    }

    /// Hands the composers the files read for them since the last look, at `now`. True when any
    /// came.
    pub(crate) fn take_attached(&mut self, now: f64) -> bool {
        let attached: Vec<FileRead> = self.attaching.attached().collect();
        let came = !attached.is_empty();
        for FileRead { batch, index, read } in attached {
            composer::attach(self, batch, index, read, now);
        }
        came
    }

    /// Keeps `draft` in its account's Drafts as it stands, in place of `filed`, the draft written
    /// elsewhere it was taken up from, and gives the message it is filed as: none when it couldn't
    /// be, which is said.
    pub(crate) fn save_draft(&mut self, draft: Draft, filed: Option<MessageId>) -> Option<MessageId> {
        let saved = self.store.save_draft(draft, filed, stamp(format::now()));
        saved.map_err(|err| self.tell(format!("Couldn’t keep your draft: {err}."))).ok()
    }

    /// Has draft `id`, whose composer closed, go to its server without waiting for more of it.
    pub(crate) fn finish_draft(&mut self, id: &DraftId) {
        self.store.finish_draft(id, format::now());
    }

    /// Throws draft `id` away, and `filed`, the draft written elsewhere it was taken up from. What
    /// it takes out of the list is no longer chosen, as with any change.
    pub(crate) fn discard_draft(&mut self, id: &DraftId, filed: Option<MessageId>) {
        let fallback = self.selection.fallback(&message_list::chosen_rows(self));
        self.store.discard_draft(id, filed, format::now());
        self.choose(Event::Changed { fallback });
    }
}

#[cfg(test)]
mod tests;
