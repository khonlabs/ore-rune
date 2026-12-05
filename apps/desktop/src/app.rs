mod bodies;
mod disk;
#[cfg(test)]
pub(crate) mod fake_web;
mod files;
mod history;
mod mail;
mod notices;
mod wake;

use std::path::PathBuf;
use std::sync::Arc;

use ore_core::document::Href;
use ore_core::search::BodyHits;
use ore_core::selection::{self, Effect, Event};
use ore_core::{
    Action, MailIntent, MailStore, MailboxId, MessageId, Platform, Scope, Selection, StoreError, Undo, fixture,
};
use ore_feature_message_list::{self as message_list, BodySearch, ExcerptRequest, MessageList};
use ore_feature_reader::{self as reader, Reader};
use ore_net::{Fetch, Web};
use ore_ui::{Theme, format};
use rune::dirs::AppDirs;
use rune::{FileDialogOptions, OpenPathError, OpenUrlError, PointerPress, Tx, WakeKey, Waker};
use rune_kit::shell::PaneState;

pub(crate) use bodies::Bodies;
use disk::{Disk, Done, Source};
pub(crate) use files::Folders;
use files::{FileRef, Files};
pub(crate) use history::{ChangeId, History};
use mail::MailEffect;
pub(crate) use mail::{Mail, MailEvent, Unopened};
pub(crate) use notices::{Notice, Notices};
use wake::Wake;

/// Ore's id among the system's apps: where its files are kept is named after it.
const APP_ID: &str = "com.khonlabs.ore";

/// The file in Ore's data folder that holds the person's mail.
const MAIL_FILE: &str = "Mail.sqlite";

/// The wake that closes a notice once its time is up.
const NOTICE_DUE: WakeKey = WakeKey::new(1);

/// The window's state. Features reach it only through their host traits (`hosts.rs`).
pub struct App {
    pub(crate) theme: Theme,
    /// Whether the mail is there to show.
    pub(crate) mail: Mail,
    /// The mail, all but its bodies; empty until it has loaded.
    pub(crate) store: MailStore,
    /// Where the mail is kept, and its bodies read from.
    disk: Disk,
    /// What wakes the window when work on another thread finishes.
    wake: Wake,
    /// What the list shows: the scope chosen in the sidebar.
    pub(crate) scope: Scope,
    /// The messages chosen in the list: one, open in the reader, or several.
    pub(crate) selection: Selection,
    pub(crate) message_list: MessageList,
    pub(crate) reader: Reader,
    /// The bodies the reader shows, read and with their pictures.
    pub(crate) bodies: Bodies,
    /// The files the person opens and saves, on their way.
    files: Files,
    /// The changes the person made, to take back.
    pub(crate) history: History,
    /// What a change did and what went wrong, over the foot of the window.
    pub(crate) notices: Notices,
    pub(crate) sidebar: PaneState,
    /// The message list's share of the space beside the sidebar; the reader takes the rest.
    pub(crate) list_ratio: f32,
}

/// A named state for headless snapshots: its name, and how it changes the launch state.
pub(crate) type Scene = (&'static str, fn(&mut App));

/// `--snap out.png --scene reading` renders the window in that state.
pub(crate) const SCENES: &[Scene] = &[
    ("reading", |s: &mut App| {
        if let Some(first) = message_list::rows(s).first().copied() {
            s.open_message(first);
        }
    }),
    ("empty", |s: &mut App| s.open_scope(Scope::Mailbox(fixture::WORK_TRASH))),
    // The mail file couldn't be opened.
    ("failed", |s: &mut App| {
        s.store.replace(MailStore::new());
        s.mail = Mail::Unopened(scene_unopened());
    }),
    // …and the person asked to start over.
    ("start-over", |s: &mut App| {
        s.store.replace(MailStore::new());
        s.mail = Mail::ConfirmingStartOver(scene_unopened());
    }),
    // A search, its words found in bodies too, each row showing where.
    ("search", |s: &mut App| message_list::search_for(s, "providers")),
    // Spam with a link that misleads and a picture on the web, both held back.
    ("junk", |s: &mut App| scene_reading(s, fixture::WORK_SPAM)),
    // A conversation opened up in full, its open message flagged.
    ("conversation", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        let Some(open) = s.selection.open() else { return };
        if let Err(err) = s.store.apply(&MailIntent::one(Action::Flag(true), open)) {
            s.report(err);
        }
        reader::expand_all(s, true);
    }),
    // Three messages chosen together, the reader showing them as a stack.
    ("several", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_INBOX);
        s.choose(Event::ExtendBy(2));
    }),
    // The context menu of a row other than the open one, which it outlines, opened over it.
    ("menu", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_INBOX);
        if let Some(second) = message_list::rows(s).get(1).copied() {
            reader::open_menu(s, second, PointerPress { x: 600.0, y: 170.0 });
        }
    }),
    // The mailboxes a message can be moved to, a folder within a folder among them.
    ("move-to", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_INBOX);
        reader::ask(s, reader::Command::MoveTo);
    }),
    // What went wrong, and what a change did with the way to take it back.
    ("notices", |s: &mut App| {
        s.tell("Couldn’t save your changes: disk full. Ore tries again with the next one.".to_owned());
        scene_reading(s, fixture::PERSONAL_INBOX);
        if let Some(open) = s.selection.open() {
            s.perform(MailIntent::one(Action::Archive, open));
        }
    }),
    // The question before a file that isn't what its sender says opens: the spam's page sent as
    // a PDF.
    ("open-file", |s: &mut App| {
        scene_reading(s, fixture::WORK_SPAM);
        let Some(open) = s.selection.open() else { return };
        let files: Vec<String> =
            s.store.message(open).map(|m| m.files().map(|f| f.part.clone()).collect()).unwrap_or_default();
        if let Some(part) = files.first() {
            reader::ask_before_opening(s, open, part);
        }
    }),
    // The open message deleted from the store while it was open, as from another device.
    ("message-gone", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_INBOX);
        let Some(open) = s.selection.open() else { return };
        if let Err(err) = s.store.apply(&MailIntent::one(Action::DeleteForever, open)) {
            s.report(err);
        }
    }),
    // The question before a message in Trash is deleted for good.
    ("delete-forever", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_TRASH);
        reader::ask(s, reader::Command::DeleteForever);
    }),
];

/// Opens `mailbox` and its first message, for a scene.
fn scene_reading(s: &mut App, mailbox: MailboxId) {
    s.open_scope(Scope::Mailbox(mailbox));
    if let Some(first) = message_list::rows(s).first().copied() {
        s.open_message(first);
    }
}

impl App {
    /// Ore on the person's mail, kept in their data folder. A snapshot or scripted run, or
    /// `--demo` in a debug build, opens on the demo accounts instead, kept in memory for the
    /// run alone, so it never reads or changes their mail.
    pub fn new() -> Self {
        let web = Arc::new(Web::new());
        let dirs = AppDirs::new(APP_ID);
        let folders = dirs.as_ref().map(Folders::of);
        if rune::is_headless() || asks_for_demo() {
            return Self::demo(web, folders);
        }
        match dirs {
            Some(dirs) => Self::on_file(dirs.data().join(MAIL_FILE), web, folders),
            None => Self::start(
                Source::Memory,
                MailStore::new(),
                Mail::Failed("Ore found no folder of yours to keep mail in.".to_owned()),
                web,
                folders,
            ),
        }
    }

    /// Ore on the demo accounts, kept in memory, its pictures on the web fetched through `web`,
    /// and the files the person opens and saves written into `folders`.
    pub(crate) fn demo(web: Arc<dyn Fetch>, folders: Option<Folders>) -> Self {
        Self::start(Source::Memory, fixture::demo(), Mail::Open, web, folders)
    }

    /// Ore on the mail in the file at `path`, made if there is none; it opens on the disk thread.
    pub(crate) fn on_file(path: PathBuf, web: Arc<dyn Fetch>, folders: Option<Folders>) -> Self {
        Self::start(Source::File(path), MailStore::new(), Mail::Opening, web, folders)
    }

    fn start(source: Source, store: MailStore, mail: Mail, web: Arc<dyn Fetch>, folders: Option<Folders>) -> Self {
        let wake = Wake::default();
        let mut disk = Disk::start(source, wake.clone());
        if let Some(folders) = &folders {
            disk.empty(folders.written());
        }
        Self {
            theme: Theme::ore(),
            mail,
            store,
            disk,
            bodies: Bodies::new(web, wake.clone()),
            files: Files::new(folders, wake.clone()),
            wake,
            scope: Scope::AllInboxes,
            selection: Selection::None,
            message_list: MessageList::default(),
            reader: Reader::default(),
            history: History::default(),
            notices: Notices::default(),
            sidebar: PaneState::new(240.0).range(184.0, 360.0),
            list_ratio: 0.4,
        }
    }

    /// Hands work on other threads the window's waker, once it has one.
    pub(crate) fn setup(&mut self, waker: Waker) {
        self.wake.set(waker);
    }

    /// Takes in what work on other threads finished, saves what changed, starts what the window
    /// now needs, and shows and closes notices by the clock, `now`. True when what it shows
    /// changed.
    pub(crate) fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let saving = self.files.transfers().saving();
        let changed = self.take_disk(tx);
        self.take_moved(tx);
        // A file's Save button shows whether it is being saved.
        let changed = changed || self.files.transfers().saving() != saving;
        // Saved before any body is asked for, so the disk, doing its jobs in order, finds it.
        self.save_changes();
        message_list::refresh(self);
        let told = self.notices.poll(now, tx.window_visible());
        match self.notices.next_due() {
            Some(due) => tx.wake_at_key(NOTICE_DUE, due),
            None => tx.cancel_wake(NOTICE_DUE),
        }
        self.refresh_bodies() | changed | told
    }

    /// Sends what changed in the store since the last save to the disk. Whatever the disk is
    /// asked after it reads what it holds: a body, a search.
    fn save_changes(&mut self) {
        let changes = self.store.take_changes();
        if !changes.is_empty() {
            self.disk.save(changes);
        }
    }

    /// Has the disk find the bodies holding what `search` looks for, in the mail as it stands.
    pub(crate) fn find_in_bodies(&mut self, search: BodySearch) {
        self.save_changes();
        self.disk.find(search);
    }

    /// Has the disk cut the excerpts `request` asks for, from the mail as it stands.
    pub(crate) fn cut_excerpts(&mut self, request: ExcerptRequest) {
        self.save_changes();
        self.disk.excerpts(request);
    }

    /// Saves what is left to save and closes the mail file, waiting for that: the window is
    /// going, or the app quitting.
    pub(crate) fn close(&mut self, _: &mut Tx) {
        self.disk.close(self.store.take_changes());
    }

    /// Whether everything the window asked for has come, for a snapshot to wait on: the mail,
    /// the bodies it shows, a search's results, files opening and saving.
    pub(crate) fn is_settled(&self) -> bool {
        !matches!(self.mail, Mail::Opening)
            && self.bodies.is_settled()
            && message_list::is_settled(self)
            && self.files.transfers().is_idle()
    }

    /// Takes in what the disk finished. True when what the window shows changed.
    fn take_disk(&mut self, tx: &mut Tx) -> bool {
        let finished: Vec<Done> = self.disk.finished().collect();
        let mut changed = false;
        for done in finished {
            changed |= match done {
                Done::Loaded(store) => {
                    self.store.replace(*store);
                    self.history.clear();
                    self.step_mail(MailEvent::Loaded);
                    true
                }
                Done::Unopened(unopened) => {
                    self.step_mail(MailEvent::Unopened(unopened));
                    true
                }
                Done::Failed(why) => {
                    self.step_mail(MailEvent::Failed(why));
                    true
                }
                Done::SaveFailed(why) => {
                    self.tell(format!("Couldn’t save your changes: {why}. Ore tries again with the next one."));
                    false
                }
                Done::Body(message, Ok(body)) => self.bodies.arrived(message, body),
                Done::Body(message, Err(why)) => {
                    self.tell(format!("Couldn’t read the message: {why}."));
                    self.bodies.arrived(message, None);
                    true
                }
                Done::Found(search, Ok(hits)) => message_list::found(self, search, hits),
                // The search shows what it finds without the bodies.
                Done::Found(search, Err(why)) => {
                    self.tell(format!("Couldn’t search the text of your mail: {why}."));
                    message_list::found(self, search, BodyHits::default());
                    true
                }
                Done::Excerpts(request, Ok(cut)) => message_list::excerpts_cut(self, request, cut),
                // The rows keep their previews.
                Done::Excerpts(request, Err(why)) => {
                    self.tell(format!("Couldn’t show where your mail has the words: {why}."));
                    let previews = vec![None; request.messages().len()];
                    message_list::excerpts_cut(self, request, previews);
                    true
                }
                Done::Written(id, written) => {
                    self.step_files(files::Event::Written(id, written), tx);
                    false
                }
                Done::Closed => false,
            };
        }
        changed
    }

    /// Moves the mail's state on by `event`, and has the disk do what that asks.
    pub(crate) fn step_mail(&mut self, event: MailEvent) {
        match mail::step(&mut self.mail, event) {
            MailEffect::None => {}
            MailEffect::Open(path) => self.disk.open(Source::File(path)),
            // Named for the moment the person confirmed.
            MailEffect::StartOver(path) => self.disk.start_over(path, format::file_stamp(format::now())),
        }
    }

    /// Takes in the saved files moved where the person chose, or that couldn't be.
    fn take_moved(&mut self, tx: &mut Tx) {
        let moved: Vec<files::Event> = self.files.moved().collect();
        for event in moved {
            self.step_files(event, tx);
        }
    }

    /// Opens file `part` of `message` in the app the system opens its kind with. The reader has
    /// asked the person first where opening it could harm them.
    pub(crate) fn open_file(&mut self, message: MessageId, part: &str, tx: &mut Tx) {
        let Some(name) = self.file_name(message, part) else { return };
        self.step_files(files::Event::Open { file: FileRef::new(message, part), name }, tx);
    }

    /// Asks where to save file `part` of `message`, in the system's Save dialog, which starts in
    /// the person's downloads and asks before replacing a file, and saves it there.
    pub(crate) fn save_file(&mut self, message: MessageId, part: &str, tx: &mut Tx) {
        let Some(name) = self.file_name(message, part) else { return };
        let file = FileRef::new(message, part);
        let options = FileDialogOptions {
            title: "Save Attachment".to_owned(),
            directory: self.files.transfers().downloads(),
            file_name: Some(name.clone()),
            ..FileDialogOptions::default()
        };
        tx.save_file(options, move |app: &mut App, chosen, tx| match chosen {
            Ok(Some(to)) => app.step_files(files::Event::Save { file, name, to }, tx),
            // The person changed their mind.
            Ok(None) => {}
            Err(err) => app.tell(format!("Couldn’t save “{name}”: {err}.")),
        });
    }

    /// Whether file `part` of `message` is being saved.
    pub(crate) fn is_saving(&self, message: MessageId, part: &str) -> bool {
        self.files.transfers().is_saving(message, part)
    }

    /// The name file `part` of `message` is written under. `None`, said, when it has no such file.
    fn file_name(&mut self, message: MessageId, part: &str) -> Option<String> {
        match self.store.attachment(message, part) {
            Ok(attachment) => Some(attachment.file_name(Platform::current())),
            Err(err) => {
                self.report(err);
                None
            }
        }
    }

    /// Moves the transfers of files on by `event`, and does what that asks.
    fn step_files(&mut self, event: files::Event, tx: &mut Tx) {
        match self.files.step(event) {
            files::Effect::None => {}
            files::Effect::Write { id, file, to } => {
                // Saved first, so the disk, doing its jobs in order, finds a file that just came.
                self.save_changes();
                if !self.disk.write_file(id, file, to) {
                    let why = "Ore’s thread that keeps your mail stopped".to_owned();
                    self.step_files(files::Event::Written(id, Err(why)), tx);
                }
            }
            files::Effect::Open { path, name } => {
                if let Err(err) = tx.open_path(&path) {
                    let why = match err {
                        OpenPathError::Failed(why) => why,
                        other => other.to_string(),
                    };
                    self.tell(format!("Couldn’t open “{name}”: {why}."));
                }
            }
            files::Effect::Move { id, from, to } => self.files.start_move(id, from, to),
            files::Effect::Tell(problem) => self.tell(problem),
        }
    }

    /// Shows the mail file that couldn't be opened in the system's file manager.
    pub(crate) fn show_mail_file(&mut self, tx: &mut Tx) {
        let (Mail::Unopened(unopened) | Mail::ConfirmingStartOver(unopened)) = &self.mail else { return };
        if let Err(err) = tx.reveal_path(&unopened.path) {
            self.tell(format!("Couldn’t show the file: {err}."));
        }
    }

    /// Reads the bodies the reader shows and loads their pictures.
    fn refresh_bodies(&mut self) -> bool {
        let shown = reader::shown(self);
        let reader = &self.reader;
        self.bodies.refresh(&mut self.disk, &shown, |message| reader.loads_remote_images(message))
    }

    /// Opens `href` with the system: a browser for a web address, the mail app for a mail one
    /// until Ore writes mail itself. Says so when that fails.
    pub(crate) fn open_link(&mut self, href: &Href, tx: &mut Tx) {
        let asked = tx.open_url_then(href.as_str(), |app: &mut App, opened, _| {
            if let Err(err) = opened {
                app.link_failed(err);
            }
        });
        if let Err(err) = asked {
            self.link_failed(err);
        }
    }

    fn link_failed(&mut self, err: OpenUrlError) {
        let why = match err {
            OpenUrlError::Failed(why) => why,
            other => other.to_string(),
        };
        self.tell(format!("Couldn’t open the link: {why}."));
    }

    /// Shows `scope`, ending any search: choosing a scope is going to it.
    pub(crate) fn open_scope(&mut self, scope: Scope) {
        message_list::end_search(self);
        if self.scope != scope {
            self.scope = scope;
            self.choose(Event::Clear);
        }
    }

    /// Opens `message` in the reader, as a click on its row does.
    pub(crate) fn open_message(&mut self, message: MessageId) {
        self.choose(Event::Choose(message));
    }

    /// Moves what is chosen on by `event`, read against the rows the list shows. The reader
    /// follows: it leaves what it showed, and a message it opens is read by being opened. That
    /// reading is not a change of the person's to undo: ⌘Z still takes back what they last did.
    pub(crate) fn choose(&mut self, event: Event) {
        let rows = message_list::rows(self);
        match selection::step(&mut self.selection, event, &rows) {
            Effect::None => {}
            Effect::Left => self.reader.leave(),
            Effect::Opened(message) => {
                self.reader.leave();
                self.mark_read(message);
            }
        }
    }

    fn mark_read(&mut self, message: MessageId) {
        if self.store.message(message).is_some_and(|m| !m.is_read())
            && let Err(err) = self.store.apply(&MailIntent::one(Action::MarkRead(true), message))
        {
            self.report(err);
        }
    }

    /// Carries out `intent`, keeping what takes it back, and says what it did when that is not
    /// plain where it happened: "Archived", with Undo. What it takes out of the list is no longer
    /// chosen, and when nothing chosen is left, the row that slides into their place opens, as in
    /// every mail app.
    pub(crate) fn perform(&mut self, intent: MailIntent) {
        let fallback = self.selection.fallback(&message_list::rows(self));
        let undo = match self.store.apply(&intent) {
            Ok(undo) => undo,
            Err(err) => return self.report(err),
        };
        if !undo.is_empty() {
            let what = notices::what_changed(&self.store, &intent.action, undo.messages().count());
            let change = self.history.record(undo);
            if let Some(what) = what {
                self.notices.say(Notice::Changed { what, change });
            }
        }
        self.choose(Event::Changed { fallback });
    }

    /// Takes back the newest change, if one is left to take back: ⌘Z. `now` is the clock, for
    /// the notice that reported the change to close.
    pub(crate) fn undo(&mut self, now: f64) -> bool {
        let Some((change, undo)) = self.history.take_latest() else { return false };
        self.take_back(change, &undo, now);
        true
    }

    /// Takes back `change`, which a notice reports, whatever came after it: the notice's Undo.
    pub(crate) fn undo_change(&mut self, change: ChangeId, now: f64) {
        match self.history.take(change) {
            Some(undo) => self.take_back(change, &undo, now),
            // Let go of long since: there is nothing left to take back.
            None => self.notices.withdraw(change, now),
        }
    }

    fn take_back(&mut self, change: ChangeId, undo: &Undo, now: f64) {
        self.store.undo(undo);
        self.notices.withdraw(change, now);
        // What the change took away is back, chosen again where it was, and as it was: being
        // shown again doesn't read it.
        let rows = message_list::rows(self);
        if selection::step(&mut self.selection, Event::These(undo.messages().collect()), &rows) != Effect::None {
            self.reader.leave();
        }
    }

    /// Closes notice `id`: its close button. `now` is the clock.
    pub(crate) fn dismiss_notice(&mut self, id: u64, now: f64) {
        self.notices.dismiss(id, now);
    }

    fn report(&mut self, err: StoreError) {
        self.tell(format!("Couldn’t do that: {err}."));
    }

    /// Tells the person what went wrong, until they close it.
    fn tell(&mut self, problem: String) {
        self.notices.say(Notice::Problem(problem));
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

/// The mail file the `failed` and `start-over` scenes couldn't open.
fn scene_unopened() -> Unopened {
    let path = PathBuf::from("~/.local/share/com.khonlabs.ore").join(MAIL_FILE);
    let why = format!("Ore couldn’t open {}: file is not a database. Ore left the file as it was.", path.display());
    Unopened { path, why }
}

/// Whether this run asks for the demo: `--demo`, in a debug build.
fn asks_for_demo() -> bool {
    cfg!(debug_assertions) && rune::extra_args().iter().any(|arg| arg == "--demo")
}

#[cfg(test)]
mod tests;
