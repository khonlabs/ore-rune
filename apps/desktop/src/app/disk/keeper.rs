//! The disk thread's side: the file while it is open, what a failed save left to write, and each
//! [`Job`] done in turn.

use std::collections::HashMap;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Weak};
use std::time::Duration;

use ore_ai::ChatChange;
use ore_calendar::store::CalendarChanges;
use ore_core::avatar::Kept;
use ore_core::search::{BodyHits, excerpt};
use ore_core::{Body, Changes, InlineImage, MessageId, Missing, OutgoingAttachment};
use ore_feature_composer::{Enclosing, Original, Reads, Says};
use ore_feature_message_list::{BodySearch, ExcerptRequest};
use ore_mime::document::taken_up;
use ore_mime::text::quotable_text;
use ore_mime::{content_id, enclosing};
use ore_store::Database;

use super::opening::{Unloaded, load};
use super::{Done, Job, OriginalWanted, Source};
use crate::app::files::why;
use crate::app::mail::Unopened;
use crate::app::wake::Wake;

/// The database once open, and the changes a failed save left.
pub(super) struct Keeper {
    pub(super) database: Option<Database>,
    pub(super) unsaved: Changes,
    unsaved_calendars: CalendarChanges,
    /// Why the last save failed, while anything is left to write.
    failing: Option<String>,
    again: SaveAgain,
    answers: Sender<Done>,
    wake: Wake,
    /// How many finds the window has asked for.
    finds: Arc<AtomicU64>,
}

/// Has the thread try a failed save again by the clock, while the window's side is there.
pub(super) struct SaveAgain {
    jobs: Weak<Sender<Job>>,
    after: Duration,
    /// Whether a try is on its way already.
    is_set: bool,
}

impl SaveAgain {
    /// Tries again `after` a save fails, by a job sent through `jobs`.
    pub(super) fn through(jobs: &Arc<Sender<Job>>, after: Duration) -> Self {
        Self { jobs: Arc::downgrade(jobs), after, is_set: false }
    }

    fn set(&mut self) {
        if self.is_set {
            return;
        }
        let jobs = self.jobs.clone();
        let due = move || {
            if let Some(jobs) = jobs.upgrade() {
                // The thread is gone only once nothing is left to save.
                jobs.send(Job::SaveAgain).ok();
            }
        };
        // Without a timer it is tried with the next save, and as Ore closes.
        self.is_set = rune::task::spawn_after("ore-save-again", self.after, due).is_ok();
    }
}

impl Keeper {
    /// Without a file open yet: [`Job::Open`] opens it.
    pub(super) fn new(again: SaveAgain, answers: Sender<Done>, wake: Wake, finds: Arc<AtomicU64>) -> Self {
        Self {
            database: None,
            unsaved: Changes::default(),
            unsaved_calendars: CalendarChanges::default(),
            failing: None,
            again,
            answers,
            wake,
            finds,
        }
    }

    /// Does `job`; breaks once the file is closed.
    pub(super) fn run(&mut self, job: Job) -> ControlFlow<()> {
        match job {
            Job::Open(source) => self.open(source),
            Job::StartOver { path, stamp } => self.start_over(path, &stamp),
            Job::Save(mail, calendars) => self.save(*mail, calendars),
            Job::SaveAgain => {
                self.again.is_set = false;
                self.save_unsaved();
            }
            Job::Ask => {
                self.save_unsaved();
                self.answer(Done::Asked { has_all: self.failing.is_none() });
            }
            Job::Note(going) => self.answer(match &self.failing {
                Some(why) if !self.unsaved.is_empty() => Done::Unnoted(going, why.clone()),
                _ => Done::Noted(going),
            }),
            Job::Body(message) => {
                let body = self.body(message);
                self.answer(Done::Body(message, body));
            }
            Job::WithoutBodies(messages) => {
                let without = self.without_bodies(messages);
                self.answer(Done::WithoutBodies(without));
            }
            Job::Invitation { message, part } => {
                let bytes = self.file(message, &part).map_err(|err| err.to_string());
                self.answer(Done::Invitation(message, bytes));
            }
            // A later find stands in for this one.
            Job::Find { nth, search } if nth == self.finds.load(Ordering::Relaxed) => {
                let hits = self.find(&search);
                self.answer(Done::Found(search, hits));
            }
            Job::Find { .. } => {}
            Job::Excerpts(request) => {
                let cut = self.excerpts(&request);
                self.answer(Done::Excerpts(request, cut));
            }
            Job::WriteFile { id, file, content_id, out } => {
                let written = self.write_file(&file, content_id.as_deref(), &out);
                self.answer(Done::Written(id, written.map_err(|err| why(&err))));
            }
            Job::Print { id, printout, messages, out } => {
                let written = self.print(&printout, &messages, &out);
                self.answer(Done::Written(id, written.map_err(|err| why(&err))));
            }
            Job::Files { ask, files } => {
                let read = files.iter().map(|file| self.file(file.message, &file.part).ok().flatten()).collect();
                self.answer(Done::Files(ask, read));
            }
            Job::Original(composer, wanted) => {
                let original = self.original(wanted);
                self.answer(Done::Original(composer, original));
            }
            Job::Tidy(folders) => folders.tidy(rune::time::system_now()),
            Job::RecallLogo(domain) => {
                let kept = self.recall_logo(&domain);
                self.answer(Done::Logo(domain, kept));
            }
            Job::KeepLogo { domain, kept } => self.keep_logo(&domain, &kept),
            Job::ClearLogos => self.clear_logos(),
            Job::Chats(changes) => self.keep_chats(&changes),
            Job::Close => {
                self.save_unsaved();
                self.scrub();
                // Closing the connection folds its write-ahead log back into the file.
                self.database = None;
                self.answer(Done::Closed);
                return ControlFlow::Break(());
            }
            #[cfg(test)]
            Job::Trip => panic!("as the test has it"),
        }
        ControlFlow::Continue(())
    }

    fn open(&mut self, source: Source) {
        match source {
            Source::Memory => match Database::in_memory() {
                Ok(database) => self.database = Some(database),
                Err(err) => self.answer(Done::Failed(format!("Ore couldn’t keep mail in memory: {err}."))),
            },
            Source::File(path) => match load(&path) {
                Ok((database, loaded)) => {
                    self.database = Some(database);
                    self.answer(Done::Loaded(Box::new(loaded)));
                    // One a quit cut off, after the window has its mail.
                    self.scrub();
                }
                Err(Unloaded::InUse) => self.answer(Done::InUse(path)),
                Err(Unloaded::Unreadable(why)) => self.answer(Done::Unopened(Unopened { path, why })),
            },
        }
    }

    /// Sets the file at `path` aside and opens a new one in its place. When it can't be set
    /// aside, it is as it was, and the window hears why.
    fn start_over(&mut self, path: PathBuf, stamp: &str) {
        // A file can't be open while it moves.
        self.database = None;
        match Database::set_aside(&path, stamp) {
            Ok(_) => self.open(Source::File(path)),
            Err(err) => {
                let why = format!("Ore couldn’t set your mail file aside to start over. {err}.");
                self.answer(Done::Unopened(Unopened { path, why }));
            }
        }
    }

    /// Writes what changed with any a failed save left: the mail all in one, the calendars all in
    /// another; then, when they removed an account and all is written, scrubs the file. Without a
    /// database (it couldn't be opened, which the window was told) there is nowhere to write them.
    fn save(&mut self, mail: Changes, calendars: CalendarChanges) {
        let Some(database) = &mut self.database else { return };
        self.unsaved.merge(mail);
        self.unsaved_calendars.merge(calendars);
        let removing = self.unsaved.removed_accounts().next().is_some();
        let mut failed = None;
        if !self.unsaved.is_empty() {
            match database.save(&self.unsaved) {
                Ok(()) => self.unsaved = Changes::default(),
                Err(err) => failed = Some(err),
            }
        }
        if !self.unsaved_calendars.is_empty() {
            match database.save_calendars(&self.unsaved_calendars) {
                Ok(()) => self.unsaved_calendars = CalendarChanges::default(),
                Err(err) => failed = failed.or(Some(err)),
            }
        }
        let was_failing = self.failing.is_some();
        self.failing = failed.map(|err| err.to_string());
        if was_failing && self.failing.is_none() {
            self.answer(Done::SavedAgain);
        }
        match &self.failing {
            None if removing => self.scrub(),
            None => {}
            Some(why) => {
                self.again.set();
                if !was_failing {
                    self.answer(Done::SaveFailed(why.clone()));
                }
            }
        }
    }

    /// Writes what failed saves left, when they left anything.
    fn save_unsaved(&mut self) {
        self.save(Changes::default(), CalendarChanges::default());
    }

    /// Scrubs the file when it is owed a scrub ([`Database::scrub_due`]). One that fails stays
    /// owed, and no one is told: the account and its mail are gone from the window, and what the
    /// file still keeps of them is cleared on the next try.
    fn scrub(&mut self) {
        if let Some(database) = &mut self.database
            && database.scrub_due().unwrap_or(false)
        {
            database.scrub().ok();
        }
    }

    /// `message`'s body: from a save still to be written, else from the file.
    pub(super) fn body(&self, message: MessageId) -> Result<Option<Body>, String> {
        if let Some(body) = self.unsaved.body(message) {
            return Ok(Some(body.clone()));
        }
        let Some(database) = &self.database else { return Ok(None) };
        database.body(message).map_err(|err| err.to_string())
    }

    /// Of `messages`, those with a body neither in a save still to be written nor in the file.
    fn without_bodies(&self, messages: Vec<MessageId>) -> Result<Vec<MessageId>, String> {
        let unsaved: Vec<MessageId> =
            messages.into_iter().filter(|&message| self.unsaved.body(message).is_none()).collect();
        let Some(database) = &self.database else { return Ok(unsaved) };
        database.without_bodies(&unsaved).map_err(|err| err.to_string())
    }

    /// What a composer starts from, as `wanted` asks: what a message says, to enclose or to go on
    /// with, and its files. A body or a file that isn't here, or can't be read, is left out.
    fn original(&self, wanted: OriginalWanted) -> Original {
        let OriginalWanted { message, reads, listed, files, unlisted, pictures } = wanted;
        let mut original = Original::default();
        let mut missing = Vec::new();
        for file in files {
            match self.file(message, &file.part) {
                Ok(Some(data)) => {
                    original.files.push(OutgoingAttachment { name: file.name, mime_type: file.mime_type, data });
                }
                Ok(None) | Err(_) => missing.push(file.name),
            }
        }
        original.missing = match missing.is_empty() {
            _ if unlisted => Missing::Unnamed,
            true => Missing::Nothing,
            false => Missing::Named(missing),
        };
        let Some(body) = self.body(message).ok().flatten() else { return original };
        let says = match reads {
            Reads::Draft => Says::Draft(Box::new(taken_up(&body, &listed))),
            Reads::Quoted | Reads::Forwarded => {
                let html = body.html.as_deref().and_then(|html| enclosing::enclosable(html, &listed));
                let images = html.as_deref().map(|html| enclosing::shown(html, &body.images)).unwrap_or_default();
                let text = quotable_text(body.text.as_deref(), body.html.as_deref()).into_owned();
                Says::Enclosed(Enclosing { text, html, images })
            }
        };
        if reads != Reads::Quoted {
            // A picture shown nowhere in what goes on is lost with the page: it goes as a file.
            let left = body.images.into_iter().filter(|image| !listed.contains(&image.content_id));
            let left = left.filter(|image| !says.shows(&content_id::plain(&image.content_id)));
            original.files.extend(left.map(|image| as_file(image, &pictures)));
        }
        original.says = Some(says);
        original
    }

    /// The bytes of `message`'s file `part`: from a save still to be written, else from the file.
    /// `None` when neither holds it.
    pub(super) fn file(&self, message: MessageId, part: &str) -> Result<Option<Arc<[u8]>>, ore_store::Error> {
        if let Some(data) = self.unsaved.file(message, part) {
            return Ok(Some(Arc::clone(data)));
        }
        let Some(database) = &self.database else { return Ok(None) };
        let mut data = Vec::new();
        Ok(database.write_file(message, part, &mut data)?.then(|| data.into()))
    }

    /// The bodies holding what `search` looks for. Without a database there are none.
    fn find(&self, search: &BodySearch) -> Result<BodyHits, String> {
        let Some(database) = &self.database else { return Ok(BodyHits::default()) };
        database.search_bodies(search.needles()).map_err(|err| err.to_string())
    }

    /// The excerpts `request` asks for, cut from what search reads of each message.
    fn excerpts(&self, request: &ExcerptRequest) -> Result<Vec<Option<String>>, String> {
        let Some(database) = &self.database else { return Ok(vec![None; request.messages().len()]) };
        request
            .messages()
            .iter()
            .map(|&message| {
                let text = database.search_text(message).map_err(|err| err.to_string())?;
                Ok(text.and_then(|text| excerpt(request.words(), &text)))
            })
            .collect()
    }

    /// What was kept of `domain`'s logo. Logos are a convenience kept beside the mail: one that
    /// can't be read is as good as none, and is fetched again.
    fn recall_logo(&self, domain: &str) -> Option<Kept> {
        self.database.as_ref()?.logo(domain).ok().flatten()
    }

    /// Keeps `kept` for `domain`. One that can't be written is fetched again by the next run;
    /// the person hears of a failing disk from the mail that couldn't be saved.
    fn keep_logo(&mut self, domain: &str, kept: &Kept) {
        if let Some(database) = &mut self.database {
            database.keep_logo(domain, kept).ok();
        }
    }

    /// Forgets every logo kept. Ones that can't be removed stand until they're next checked.
    fn clear_logos(&mut self) {
        if let Some(database) = &mut self.database {
            database.clear_logos().ok();
        }
    }

    /// Writes what became of the chats. Chats that can't be written are as the file last had
    /// them the next time it opens; the person hears of a failing disk from the mail that
    /// couldn't be saved.
    fn keep_chats(&mut self, changes: &[ChatChange]) {
        if let Some(database) = &mut self.database {
            database.save_chats(changes).ok();
        }
    }

    pub(super) fn answer(&self, done: Done) {
        // Sending fails only once the window has gone, and with it anyone to wake.
        if self.answers.send(done).is_ok() {
            self.wake.wake();
        }
    }
}

/// The thread goes by a problem of Ore's, not as the file is closed: the window hears at once.
impl Drop for Keeper {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.answer(Done::Failed("Ore’s thread that keeps your mail stopped unexpectedly.".to_owned()));
        }
    }
}

/// `image`, which a page shows, as a file of its own: under what `names` calls it by its Content-ID, or
/// failing that its type.
fn as_file(image: InlineImage, names: &HashMap<String, String>) -> OutgoingAttachment {
    let InlineImage { content_id, mime_type, data } = image;
    let named = names.get(&content_id).map(|name| name.trim()).filter(|name| !name.is_empty());
    let name = named.map_or_else(
        || mime_type.split_once('/').map_or_else(|| "image".to_owned(), |(_, kind)| format!("image.{kind}")),
        str::to_owned,
    );
    OutgoingAttachment { name, mime_type, data }
}
