//! What the app does for the composers docked in its window. The message an answer, or a draft
//! written elsewhere, starts from is read on the disk thread ([`App::read_original`]); one not on
//! this computer is downloaded from its server first, and read once it came ([`Originals`]). The
//! files the person attaches are read on workers of their own ([`Attaching`]), and the pictures they
//! paste along with words got on others ([`Pasting`]). Drafts are kept in
//! and thrown out of the store, from which the disk writes them as it writes every change; a message
//! sent goes to the outbox (`outbox.rs`). A `mailto:` link, from a message or from the system,
//! opens a composer filled in as it asks.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;

use ore_core::selection::Cause;
use ore_core::{AccountId, Answer, Attachments, Draft, DraftId, MessageId, Platform, Prefill, Scope};
use ore_feature_assistant::Drafted;
use ore_feature_composer::{self as composer, ComposerId, FileBatch, Original, Reads, Request};
use ore_feature_workspace::Shows;
use ore_mime::{content_id, mailto};
use ore_ui::format;
use rune::Tx;

use super::disk::{FileWanted, OriginalWanted};
use super::{MailEvent, random_bytes, stamp};
use crate::App;

mod attaching;
mod originals;
mod pasting;

pub(crate) use attaching::Attaching;
use attaching::FileRead;
use originals::Effect;
pub(crate) use originals::Originals;
pub(crate) use pasting::Pasting;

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

    /// Whether there is an account to write from.
    pub(crate) fn can_write(&self) -> bool {
        !self.store.accounts().is_empty()
    }

    /// Opens a composer for a new message, from the account of the mailbox the window shows, or
    /// the first. False when there is none.
    pub(crate) fn new_message(&mut self) -> bool {
        let request = self.new_here(Prefill::default());
        composer::open(self, request)
    }

    /// A new message as `prefill` fills it in, from the account of the mailbox the window shows, or the
    /// first.
    fn new_here(&self, prefill: Prefill) -> Request {
        Request::New(Box::new(Prefill { account: self.shown_account(), ..prefill }))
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
        for prefill in messages {
            let request = self.new_here(prefill);
            if !composer::open(self, request) {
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
        let request = match how {
            Drafted::Insert => None,
            Drafted::Reply(message) => Some(Request::Answer(message, Answer::Reply)),
            Drafted::ReplyAll(message) => Some(Request::Answer(message, Answer::ReplyAll)),
            Drafted::New => Some(self.new_here(Prefill::default())),
        };
        let written = match request {
            Some(request) => composer::open_drafted(self, request, text, now),
            None => composer::insert(self, &text, now),
        };
        if !written {
            self.tell("Ore can’t write the message: there’s no account to send it from.".to_owned());
        }
    }

    /// A draft id no draft has had, here or on any other device: a random UUID.
    pub(crate) fn new_draft_id(&mut self) -> DraftId {
        DraftId::random(random_bytes())
    }

    /// Reads what `reads` says of `message` for composer `composer` to start from: from the disk, or
    /// from its server when its body isn't on this computer.
    pub(crate) fn read_original(&mut self, composer: ComposerId, message: MessageId, reads: Reads) {
        self.step_originals(originals::Event::Open { composer, message, reads });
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
                    Effect::Read { composer, message, reads } => {
                        if !self.read_from_disk(composer, message, reads) {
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

    /// Has the disk read what `reads` says of `message` for composer `composer`, once what changed is
    /// written: what came from its server among it. False when the disk is gone, which the window
    /// hears.
    fn read_from_disk(&mut self, composer: ComposerId, message: MessageId, reads: Reads) -> bool {
        let known = self.store.message(message).map(|message| &message.attachments);
        let mut wanted = OriginalWanted {
            message,
            reads,
            listed: HashSet::new(),
            files: Vec::new(),
            unlisted: matches!(known, Some(Attachments::Unlisted { files: true })) && reads != Reads::Quoted,
            pictures: HashMap::new(),
        };
        for file in known.into_iter().flat_map(Attachments::listed) {
            let content_id = file.content_id.as_deref().map(content_id::normalized);
            if file.inline {
                wanted.pictures.extend(content_id.map(|id| (id, file.name.clone())));
                continue;
            }
            wanted.listed.extend(content_id);
            if reads != Reads::Quoted {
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
        self.attaching.start(batch, paths, &self.dock);
    }

    /// Gets the pictures at `addresses` for `batch`, off the UI thread.
    pub(crate) fn fetch_pictures(&mut self, batch: FileBatch, addresses: Vec<String>) {
        self.pasting.start(batch, addresses);
    }

    /// Hands the composers the files read and the pictures got for them since the last look, at `now`,
    /// and goes on to those behind them. True when any came: the composer moves to make room for them,
    /// though what the person did to add them was a while ago.
    pub(crate) fn take_attached(&mut self, now: f64, tx: &mut Tx) -> bool {
        let mut attached = self.attaching.attached(&self.dock);
        attached.extend(self.pasting.got(&self.dock));
        let came = !attached.is_empty();
        for FileRead { batch, index, read } in attached {
            composer::attach(self, batch, index, read, now);
        }
        if came {
            tx.animated();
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
    /// it takes out of the list is no longer chosen, and nothing opens in its place: the person was
    /// in the composer.
    pub(crate) fn discard_draft(&mut self, id: &DraftId, filed: Option<MessageId>) {
        let stood = self.stood();
        self.store.discard_draft(id, filed, format::now());
        self.follow_change(stood, Cause::Elsewhere);
    }
}

#[cfg(test)]
mod tests;
