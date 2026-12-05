mod bodies;
mod disk;
#[cfg(test)]
pub(crate) mod fake_web;
mod mail;
mod wake;

use std::path::PathBuf;
use std::sync::Arc;

use ore_core::document::Href;
use ore_core::search::BodyHits;
use ore_core::{Action, MailIntent, MailStore, MailboxId, MessageId, Scope, StoreError, Undo, fixture};
use ore_feature_message_list::{self as message_list, BodySearch, ExcerptRequest, MessageList};
use ore_feature_reader::{self as reader, Reader};
use ore_net::{Fetch, Web};
use ore_ui::{Theme, format};
use rune::{OpenUrlError, Tx, Waker};
use rune_kit::shell::PaneState;

pub(crate) use bodies::Bodies;
use disk::{Disk, Done, Source};
use mail::MailEffect;
pub(crate) use mail::{Mail, MailEvent, Unopened};
use wake::Wake;

/// Ore's id among the system's apps: where its files are kept is named after it.
const APP_ID: &str = "com.khonlabs.ore";

/// The file in Ore's data folder that holds the person's mail.
const MAIL_FILE: &str = "Mail.sqlite";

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
    pub(crate) selection: Selection,
    pub(crate) message_list: MessageList,
    pub(crate) reader: Reader,
    /// The bodies the reader shows, read and with their pictures.
    pub(crate) bodies: Bodies,
    /// What takes back the last change the person made, until they make another.
    pub(crate) undo: Option<Undo>,
    /// The last thing that went wrong, shown until the person dismisses it.
    pub(crate) notice: Option<String>,
    pub(crate) sidebar: PaneState,
    /// The message list's share of the space beside the sidebar; the reader takes the rest.
    pub(crate) list_ratio: f32,
}

/// What is open: a scope in the sidebar, and maybe one of its messages in the reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Selection {
    pub(crate) scope: Scope,
    pub(crate) message: Option<MessageId>,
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
    // The mailboxes a message can be moved to, a folder within a folder among them.
    ("move-to", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_INBOX);
        reader::ask(s, reader::Command::MoveTo);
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
        if rune::is_headless() || asks_for_demo() {
            return Self::demo(web);
        }
        match rune::dirs::AppDirs::new(APP_ID) {
            Some(dirs) => Self::on_file(dirs.data().join(MAIL_FILE), web),
            None => Self::start(
                Source::Memory,
                MailStore::new(),
                Mail::Failed("Ore found no folder of yours to keep mail in.".to_owned()),
                web,
            ),
        }
    }

    /// Ore on the demo accounts, kept in memory, its pictures on the web fetched through `web`.
    pub(crate) fn demo(web: Arc<dyn Fetch>) -> Self {
        Self::start(Source::Memory, fixture::demo(), Mail::Open, web)
    }

    /// Ore on the mail in the file at `path`, made if there is none; it opens on the disk thread.
    pub(crate) fn on_file(path: PathBuf, web: Arc<dyn Fetch>) -> Self {
        Self::start(Source::File(path), MailStore::new(), Mail::Opening, web)
    }

    fn start(source: Source, store: MailStore, mail: Mail, web: Arc<dyn Fetch>) -> Self {
        let wake = Wake::default();
        Self {
            theme: Theme::ore(),
            mail,
            store,
            disk: Disk::start(source, wake.clone()),
            bodies: Bodies::new(web, wake.clone()),
            wake,
            selection: Selection { scope: Scope::AllInboxes, message: None },
            message_list: MessageList::default(),
            reader: Reader::default(),
            undo: None,
            notice: None,
            sidebar: PaneState::new(240.0).range(184.0, 360.0),
            list_ratio: 0.4,
        }
    }

    /// Hands work on other threads the window's waker, once it has one.
    pub(crate) fn setup(&mut self, waker: Waker) {
        self.wake.set(waker);
    }

    /// Takes in what work on other threads finished, saves what changed, and starts what the
    /// window now needs. True when what it shows changed.
    pub(crate) fn poll(&mut self, _: f64, _: &mut Tx) -> bool {
        let changed = self.take_disk();
        // Saved before any body is asked for, so the disk, doing its jobs in order, finds it.
        self.save_changes();
        message_list::refresh(self);
        self.refresh_bodies() | changed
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

    /// Whether everything the window asked for has come, for a snapshot to wait on.
    pub(crate) fn is_settled(&self) -> bool {
        !matches!(self.mail, Mail::Opening) && self.bodies.is_settled() && message_list::is_settled(self)
    }

    /// Takes in what the disk finished. True when what the window shows changed.
    fn take_disk(&mut self) -> bool {
        let finished: Vec<Done> = self.disk.finished().collect();
        let mut changed = false;
        for done in finished {
            changed |= match done {
                Done::Loaded(store) => {
                    self.store.replace(*store);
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
                    self.notice =
                        Some(format!("Couldn’t save your changes: {why}. Ore tries again with the next one."));
                    true
                }
                Done::Body(message, Ok(body)) => self.bodies.arrived(message, body),
                Done::Body(message, Err(why)) => {
                    self.notice = Some(format!("Couldn’t read the message: {why}."));
                    self.bodies.arrived(message, None);
                    true
                }
                Done::Found(search, Ok(hits)) => message_list::found(self, search, hits),
                // The search shows what it finds without the bodies.
                Done::Found(search, Err(why)) => {
                    self.notice = Some(format!("Couldn’t search the text of your mail: {why}."));
                    message_list::found(self, search, BodyHits::default());
                    true
                }
                Done::Excerpts(request, Ok(cut)) => message_list::excerpts_cut(self, request, cut),
                // The rows keep their previews.
                Done::Excerpts(request, Err(why)) => {
                    self.notice = Some(format!("Couldn’t show where your mail has the words: {why}."));
                    let previews = vec![None; request.messages().len()];
                    message_list::excerpts_cut(self, request, previews);
                    true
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

    /// Shows the mail file that couldn't be opened in the system's file manager.
    pub(crate) fn show_mail_file(&mut self, tx: &mut Tx) {
        let (Mail::Unopened(unopened) | Mail::ConfirmingStartOver(unopened)) = &self.mail else { return };
        if let Err(err) = tx.reveal_path(&unopened.path) {
            self.notice = Some(format!("Couldn’t show the file: {err}."));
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
        self.notice = Some(format!("Couldn’t open the link: {why}."));
    }

    /// Shows `scope`, ending any search: choosing a scope is going to it.
    pub(crate) fn open_scope(&mut self, scope: Scope) {
        message_list::end_search(self);
        if self.selection.scope != scope {
            self.selection.scope = scope;
            self.show(None);
        }
    }

    /// Opens `message` in the reader and marks it read, as reading it does. Being read by being
    /// opened is not a change of the person's to undo: ⌘Z still takes back what they last did.
    pub(crate) fn open_message(&mut self, message: MessageId) {
        let Some(m) = self.store.message(message) else {
            return self.report(StoreError::UnknownMessage(message));
        };
        let unread = !m.is_read();
        self.show(Some(message));
        if unread && let Err(err) = self.store.apply(&MailIntent::one(Action::MarkRead(true), message)) {
            self.report(err);
        }
    }

    /// Carries out `intent`, keeping what undoes it. When it takes the open message out of the
    /// open list (archiving it), the message that slides into its row opens next, as in every
    /// mail app.
    pub(crate) fn perform(&mut self, intent: MailIntent) {
        let neighbour = self.selection.message.and_then(|m| message_list::neighbour(self, m));
        match self.store.apply(&intent) {
            Ok(undo) if !undo.is_empty() => self.undo = Some(undo),
            Ok(_) => {}
            Err(err) => return self.report(err),
        }
        self.follow_list(neighbour);
    }

    /// Takes back the last change, if there is one to take back.
    pub(crate) fn undo(&mut self) -> bool {
        let Some(undo) = self.undo.take() else { return false };
        self.store.undo(&undo);
        // The message the change took away is back: it opens again where it was.
        if let Some(message) = undo.messages().next()
            && message_list::rows(self).contains(&message)
        {
            self.show(Some(message));
        }
        true
    }

    /// Shows `message` in the reader, or none. Whatever the reader asked about the one it showed
    /// (where to move it, whether to delete it, whether to open its link) ends with it.
    fn show(&mut self, message: Option<MessageId>) {
        if self.selection.message != message {
            self.reader.stop_asking();
            self.selection.message = message;
        }
    }

    pub(crate) fn dismiss_notice(&mut self) {
        self.notice = None;
    }

    /// After a change, closes the open message if it left the list, opening `neighbour` instead.
    fn follow_list(&mut self, neighbour: Option<MessageId>) {
        let Some(message) = self.selection.message else { return };
        if message_list::rows(self).contains(&message) {
            return;
        }
        self.show(None);
        if let Some(next) = neighbour {
            self.open_message(next);
        }
    }

    fn report(&mut self, err: StoreError) {
        self.notice = Some(format!("Couldn’t do that: {err}."));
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
