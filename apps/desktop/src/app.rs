mod accounts;
mod avatars;
mod bodies;
mod calendar;
mod compose;
mod disk;
#[cfg(test)]
pub(crate) mod fake_web;
mod files;
mod history;
mod icon;
mod keys;
mod mail;
mod mail_app;
mod notices;
mod notify;
mod outbox;
mod outside;
mod prefs;
mod scenes;
mod serving;
mod signing_in;
mod sync;
mod wake;
mod workers;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use ore_calendar::store::CalendarStore;
use ore_core::document::{Destination, Href};
use ore_core::search::BodyHits;
use ore_core::selection::{self, Effect, Event};
use ore_core::{
    Action, MailIntent, MailStore, MessageId, Platform, Scope, Selection, Stamp, StoreError, Timestamp, Undo, fixture,
};
use ore_feature_accounts::Sheet;
use ore_feature_composer::{self as composer, Dock};
use ore_feature_message_list::{self as message_list, BodySearch, ExcerptRequest, MessageList};
use ore_feature_outbox::Outbox;
use ore_feature_reader::{self as reader, Reader};
use ore_feature_settings::{Appearance, Choice, Choices, Settings};
use ore_feature_sidebar::Arrangement;
use ore_net::{Fetch, Web};
use ore_ui::prose::TextScale;
use ore_ui::{Theme, format};
use rune::dirs::AppDirs;
use rune::{FileDialogOptions, Image, OpenPathError, OpenUrlError, Tx, WakeKey, Waker};
use rune_kit::shell::PaneState;

use avatars::Avatars;
pub(crate) use bodies::Bodies;
pub(crate) use calendar::{Calendar, Half};
use compose::{Attaching, Originals};
use disk::{Disk, Done, Loaded, Source};
pub(crate) use files::Folders;
use files::{FileRef, Files};
use history::Change;
pub(crate) use history::{ChangeId, History};
use icon::Icon;
use keys::Keys;
use mail::MailEffect;
pub(crate) use mail::{Mail, MailEvent, Unopened};
#[cfg(target_os = "macos")]
pub(crate) use mail_app::LaunchServices;
use mail_app::{DefaultMailApp, DemoLinks};
pub(crate) use notices::{Notice, Notices};
use notify::Notifications;
use outbox::Mailer;
pub(crate) use outside::Outside;
use prefs::{Preference, Preferences};
pub(crate) use scenes::SCENES;
use signing_in::SignIns;
use sync::Syncs;
use wake::Wake;

use crate::shell::{self, MenuBar};

/// Ore's id among the system's apps: where its files are kept is named after it.
const APP_ID: &str = "com.khonlabs.ore";

/// The file in Ore's data folder that holds the person's mail.
const MAIL_FILE: &str = "Mail.sqlite";

/// Registers Ore with the system's notifications, under its id: before any window opens.
pub(crate) fn register_notifications() {
    notify::register(APP_ID, "Ore");
}

/// The wake that closes a notice once its time is up.
const NOTICE_DUE: WakeKey = WakeKey::new(1);

/// The wake that keeps a draft once the person has paused typing.
const DRAFT_DUE: WakeKey = WakeKey::new(2);

/// The wake that asks the servers for what the search field holds once the person has paused
/// typing.
const SEARCH_DUE: WakeKey = WakeKey::new(5);

/// The window's state. Features reach it only through their host traits (`hosts.rs`).
pub struct App {
    pub(crate) theme: Theme,
    /// Whether the mail is there to show.
    pub(crate) mail: Mail,
    /// The mail, all but its bodies; empty until it has loaded.
    pub(crate) store: MailStore,
    /// The calendars, their events and the changes on their way; empty until they have loaded.
    pub(crate) calendars: CalendarStore,
    /// The half of the window that shows: the mail or the calendar.
    pub(crate) half: Half,
    /// Where the person is in the calendar, and how they chose it look.
    pub(crate) calendar: Calendar,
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
    /// The logos of the companies people write from, for their faces.
    avatars: Avatars,
    /// The files the person opens and saves, on their way.
    files: Files,
    /// The messages being written, docked in the window's corner.
    pub(crate) dock: Dock,
    /// What each composer waiting for the message it starts from waits on.
    originals: Originals,
    /// The files the person attaches, being read.
    attaching: Attaching,
    /// What hands the messages sent to their servers.
    mailer: Mailer,
    /// What keeps each account up to date with its server.
    syncs: Syncs,
    /// What forgets the passwords of the accounts removed, and of those never added.
    keys: Keys,
    /// What tells the person of new mail in the system's notifications.
    pub(crate) notifications: Notifications,
    /// The sheet that adds an account, or renews an account's password.
    pub(crate) account_sheet: Sheet,
    /// What signs in with what the person entered on the sheet.
    sign_ins: SignIns,
    /// Settings' panel: whether it is open, and on which page.
    pub(crate) settings: Settings,
    /// What the person chose in Settings.
    pub(crate) choices: Choices,
    /// How large the person reads what messages say.
    pub(crate) text_scale: TextScale,
    /// The appearance the window's frame was last told to take: `None` until it first is.
    window_appearance: Option<Appearance>,
    /// Ore's icon, counting the mail unread.
    pub(crate) icon: Icon,
    /// The menu bar, offering what the keys do.
    pub(crate) menu_bar: MenuBar,
    /// Which app opens email links, where the system says and lets Ore become it.
    pub(crate) mail_app: Option<DefaultMailApp>,
    /// What the Outbox shows of the messages whose tries failed.
    pub(crate) outbox: Outbox,
    /// The changes the person made, to take back.
    pub(crate) history: History,
    /// What a change did and what went wrong, over the foot of the window.
    pub(crate) notices: Notices,
    pub(crate) sidebar: PaneState,
    /// How the person arranged the sidebar.
    pub(crate) arrangement: Arrangement,
    /// Where the preferences the person changes are written.
    preferences: Preferences,
    /// The message list's share of the space beside the sidebar; the reader takes the rest.
    pub(crate) list_ratio: f32,
}

impl App {
    /// Ore on the person's mail and preferences, kept in their data and config folders. A
    /// snapshot or scripted run, or `--demo` in a debug build, opens on the demo accounts
    /// instead, kept in memory for the run alone with preferences of its own, so it never reads
    /// or changes the person's.
    pub fn new() -> Self {
        let web = Arc::new(Web::new());
        let dirs = AppDirs::new(APP_ID);
        let folders = dirs.as_ref().map(Folders::of);
        // Snapshots leave the demo account out: each scene that shows it adds it.
        if rune::is_headless() {
            return Self::demo(web, folders);
        }
        if asks_for_demo() {
            let mut app = Self::demo(web, folders);
            app.add_demo_account();
            return app;
        }
        let outside = Outside::own(web, folders);
        match dirs {
            Some(dirs) => Self::on_file(dirs.data().join(MAIL_FILE), outside),
            None => Self::start(
                Source::Memory,
                MailStore::new(),
                Mail::Failed("Ore found no folder of yours to keep mail in.".to_owned()),
                outside,
            ),
        }
    }

    /// Ore on the demo accounts, kept in memory with its preferences and passwords, its pictures
    /// on the web fetched through `web`, and the files the person opens and saves written into
    /// `folders`.
    pub(crate) fn demo(web: Arc<dyn Fetch>, folders: Option<Folders>) -> Self {
        Self::start(Source::Memory, fixture::demo(), Mail::Open, Outside::memory(web, folders))
    }

    /// Adds the demo account beside the fixture's, its mailboxes and mail on its server in memory.
    pub(crate) fn add_demo_account(&mut self) {
        if let Err(err) = self.store.add_account(sync::demo::account(), Vec::new()) {
            panic!("the demo account doesn’t fit beside the fixture’s: {err}");
        }
    }

    /// Ore on the mail in the file at `path`, made if there is none, and on what is `outside`;
    /// the mail opens on the disk thread.
    pub(crate) fn on_file(path: PathBuf, outside: Outside) -> Self {
        Self::start(Source::File(path), MailStore::new(), Mail::Opening(Vec::new()), outside)
    }

    fn start(source: Source, store: MailStore, mail: Mail, outside: Outside) -> Self {
        let Outside { prefs, servers, keychain, sign_in, on_web, web, logos, folders, notifier } = outside;
        let wake = Wake::default();
        let (preferences, kept) = Preferences::start(prefs, wake.clone());
        let mut disk = Disk::start(source, wake.clone());
        if let Some(folders) = &folders {
            disk.empty(folders.written());
        }
        Self {
            theme: Theme::ore(),
            mail,
            store,
            calendars: CalendarStore::new(),
            half: kept.half,
            calendar: Calendar::new(kept.calendar_view, kept.calendar_choices),
            disk,
            bodies: Bodies::new(web, wake.clone()),
            avatars: Avatars::new(logos, wake.clone()),
            files: Files::new(folders, wake.clone()),
            dock: Dock::default(),
            originals: Originals::default(),
            attaching: Attaching::new(wake.clone()),
            mailer: Mailer::new(wake.clone()),
            syncs: Syncs::new(servers, wake.clone()),
            sign_ins: SignIns::new(sign_in, on_web, keychain.clone(), wake.clone()),
            keys: Keys::start(keychain, wake.clone()),
            notifications: Notifications::start(notifier, wake.clone()),
            account_sheet: Sheet::default(),
            settings: Settings::default(),
            choices: kept.choices,
            text_scale: kept.text_scale,
            window_appearance: None,
            icon: Icon::default(),
            menu_bar: MenuBar::default(),
            mail_app: None,
            outbox: Outbox::default(),
            wake,
            scope: Scope::AllInboxes,
            selection: Selection::None,
            message_list: MessageList::default(),
            reader: Reader::default(),
            history: History::default(),
            notices: Notices::default(),
            sidebar: PaneState::new(240.0).range(184.0, 360.0),
            arrangement: kept.arrangement,
            preferences,
            list_ratio: 0.4,
        }
    }

    /// Hands work on other threads the window's waker, once it has one.
    pub(crate) fn setup(&mut self, waker: Waker) {
        self.wake.set(waker);
    }

    /// Takes in what work on other threads finished, keeps the drafts due, starts the mail due on
    /// its way, moves each account's syncing on, saves what changed, starts what the window now
    /// needs, has the icon, the default mail app's row and the menu bar follow, and shows and closes
    /// notices and moves the calendar on by the clock, `now`. True when what it shows changed.
    pub(crate) fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        self.follow_appearance(tx);
        let saving = self.files.transfers().saving();
        let changed = self.take_disk(tx);
        self.take_moved(tx);
        let attached = self.take_attached(now);
        // A file's Save button shows whether it is being saved.
        let changed = changed || attached || self.files.transfers().saving() != saving;
        let kept = composer::poll(self, now);
        match self.dock.next_due() {
            Some(due) => tx.wake_at_key(DRAFT_DUE, due),
            None => tx.cancel_wake(DRAFT_DUE),
        }
        let mailed = self.poll_outbox(now, tx);
        // Before syncing moves on, so an account just added starts at once, and what a click on a
        // notification asks of a server is asked in this pass.
        let signed = self.take_signed_in(tx);
        let clicked = self.hear_notifications();
        let synced = self.poll_sync(now, tx);
        self.follow_notifications();
        // Saved before any body is asked for, so the disk, doing its jobs in order, finds it.
        self.save_changes();
        let asked = message_list::refresh(self, now);
        match message_list::next_due(self) {
            Some(due) => tx.wake_at_key(SEARCH_DUE, due),
            None => tx.cancel_wake(SEARCH_DUE),
        }
        if let Some(why) = self.preferences.failure() {
            self.tell(why);
        }
        while let Some(why) = self.keys.failure() {
            self.tell(why);
        }
        self.follow_unread();
        let linked = self.follow_mail_app();
        let menus = shell::menu_bar(self);
        self.menu_bar.show(menus);
        let told = self.notices.poll(now, tx.window_visible());
        match self.notices.next_due() {
            Some(due) => tx.wake_at_key(NOTICE_DUE, due),
            None => tx.cancel_wake(NOTICE_DUE),
        }
        let faces = self.refresh_faces();
        let ticked = self.poll_calendar(now, tx);
        self.refresh_bodies()
            | faces
            | changed
            | kept
            | mailed
            | signed
            | clicked
            | synced
            | asked
            | told
            | linked
            | ticked
    }

    /// Sends what changed in the mail and the calendars since the last save to the disk.
    /// Whatever the disk is asked after it reads what it holds: a body, a search.
    fn save_changes(&mut self) {
        self.disk.save(self.store.take_changes(), self.calendars.take_changes());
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

    /// Keeps every draft being written as it stands, saves what is left to save and closes the
    /// mail file, waiting for that: the window is going, or the app quitting.
    pub(crate) fn close(&mut self, _: &mut Tx) {
        composer::leave_all(self);
        self.disk.close(self.store.take_changes(), self.calendars.take_changes());
        self.preferences.close();
        self.keys.close();
    }

    /// The window came to the front, `focused`, or left it. Ore's notifications stay quiet while
    /// it is there; back, Ore looks again at what may have changed behind its back: what the
    /// system lets it notify, which app opens email links, and the calendars while they show.
    pub(crate) fn focus(&mut self, focused: bool, _: &mut Tx) {
        self.notifications.focus(focused);
        if focused {
            self.returned_to_mail_app();
            if self.half == Half::Calendar {
                self.look_at_calendars();
            }
        }
    }

    /// Keeps how the person arranged the sidebar for the next launch.
    pub(crate) fn keep_arrangement(&mut self) {
        self.preferences.keep(Preference::sidebar(&self.arrangement));
    }

    /// Takes in `choice`, made in Settings, and keeps it for the next launch. The window's frame
    /// takes a new appearance as the frame after it is drawn; logos turned off are forgotten.
    pub(crate) fn make_choice(&mut self, choice: Choice) {
        self.choices.apply(choice);
        self.preferences.keep(Preference::Choice(choice));
        if choice == Choice::SenderLogos(false) {
            self.avatars.forget(&mut self.disk, format::now());
        }
    }

    /// The logo the face of the person writing from `email` shows, where the person shows logos
    /// and one has come.
    pub(crate) fn logo(&self, email: &str) -> Option<&Image> {
        if !self.choices.sender_logos {
            return None;
        }
        self.avatars.logo(&self.store.logo_domain(email)?)
    }

    /// Has the logos of the faces the list and the reader show come, while the person shows
    /// logos. True when one the window draws came or changed.
    fn refresh_faces(&mut self) -> bool {
        let domains: Vec<String> = if self.choices.sender_logos {
            let faces = message_list::faces(self).into_iter().chain(reader::faces(self));
            faces.filter_map(|email| self.store.logo_domain(email)).collect()
        } else {
            Vec::new()
        };
        self.avatars.show(&domains, &mut self.disk, format::now())
    }

    /// Sets how large the person reads what messages say, and keeps it for the next launch. False
    /// when the text was that size already.
    pub(crate) fn scale_text(&mut self, scale: TextScale) -> bool {
        if self.text_scale == scale {
            return false;
        }
        self.text_scale = scale;
        self.preferences.keep(Preference::TextScale(scale));
        true
    }

    /// Has the window's frame, and the system's menus over it, take the appearance chosen, once
    /// for each time it changes: the first time before the window first shows.
    fn follow_appearance(&mut self, tx: &mut Tx) {
        let appearance = self.choices.appearance;
        if self.window_appearance != Some(appearance) {
            tx.set_color_scheme(appearance.color_scheme());
            self.window_appearance = Some(appearance);
        }
    }

    /// Whether everything the window asked for has come, for a snapshot to wait on: the mail,
    /// the bodies it shows, a search's results, files opening and saving, what composers start
    /// from and the files they attach, the messages on their way, each account's server, the
    /// sign-ins under way, and what the system's notifications let Ore do.
    pub(crate) fn is_settled(&self) -> bool {
        !matches!(self.mail, Mail::Opening(_))
            && self.bodies.is_settled()
            && self.avatars.is_settled()
            && message_list::is_settled(self)
            && self.files.transfers().is_idle()
            && self.dock.is_settled()
            && self.mailer.is_idle()
            && self.syncs.is_idle()
            && self.sign_ins.is_idle()
            && self.notifications.is_settled()
            && self.mail_app.as_ref().is_none_or(DefaultMailApp::is_settled)
    }

    /// Takes in what the disk finished. True when what the window shows changed.
    fn take_disk(&mut self, tx: &mut Tx) -> bool {
        let finished: Vec<Done> = self.disk.finished().collect();
        let mut changed = false;
        for done in finished {
            changed |= match done {
                Done::Loaded(loaded) => {
                    let Loaded { mail, calendars, calendars_unread } = *loaded;
                    self.store.replace(mail);
                    self.calendars = calendars;
                    self.history.clear();
                    if let Some(why) = calendars_unread {
                        self.tell(why);
                    }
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
                Done::Body(message, Ok(Some(body))) => self.bodies.arrived(message, Some(body)),
                Done::Body(message, Ok(None)) => self.body_missing(message),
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
                Done::Original(composer, original) => {
                    self.original_read(composer, original);
                    true
                }
                Done::Logo(domain, kept) => self.avatars.recalled(domain, kept, &mut self.disk, format::now()),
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
            MailEffect::Write(messages) => messages.into_iter().for_each(|prefill| self.write(prefill)),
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
        let from_web: HashSet<MessageId> =
            shown.iter().copied().filter(|&message| reader::loads_remote_images(self, message)).collect();
        self.bodies.refresh(&mut self.disk, &shown, |message| from_web.contains(&message))
    }

    /// Opens `href`: a mail address in a composer of Ore's own, anything else with the system, a
    /// browser for a web address. Says so when that fails.
    pub(crate) fn open_link(&mut self, href: &Href, tx: &mut Tx) {
        if href.destination() == Destination::Mail && self.write_to(href.as_str()) {
            return;
        }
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
        self.tell(format!("Couldn’t open the link: {}.", unopened(err)));
    }

    /// Shows `scope`, ending any search: choosing a scope is going to it.
    pub(crate) fn open_scope(&mut self, scope: Scope) {
        message_list::end_search(self);
        if self.scope != scope {
            self.scope = scope;
            self.forget_failed_older();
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
            && let Err(err) = self.store.apply(&MailIntent::one(Action::MarkRead(true), message), format::now())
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
        let undo = match self.store.apply(&intent, format::now()) {
            Ok(undo) => undo,
            Err(err) => return self.report(err),
        };
        if !undo.is_empty() {
            let what = notices::what_changed(&self.store, &intent.action, undo.messages().count());
            let change = self.history.record(Change::Mail(undo));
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
        self.take_back(change, undo, now);
        true
    }

    /// Takes back `change`, which a notice reports, whatever came after it: the notice's Undo.
    pub(crate) fn undo_change(&mut self, change: ChangeId, now: f64) {
        match self.history.take(change) {
            Some(undo) => self.take_back(change, undo, now),
            // Let go of long since: there is nothing left to take back.
            None => self.notices.withdraw(change, now),
        }
    }

    fn take_back(&mut self, change: ChangeId, undo: Change, now: f64) {
        match undo {
            Change::Mail(undo) => self.take_back_mail(change, &undo, now),
            Change::Send(message) => self.unsend(message, change, now),
            Change::Calendar(calendars) => self.take_back_calendars(change, &calendars, now),
        }
    }

    fn take_back_mail(&mut self, change: ChangeId, undo: &Undo, now: f64) {
        self.store.undo(undo, format::now());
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

/// A random number, for the ids of events and video calls made here.
pub(crate) fn random_number() -> u128 {
    u128::from_le_bytes(random_bytes())
}

/// 16 random bytes, for the ids a draft or a message sent has everywhere it is copied.
fn random_bytes() -> [u8; 16] {
    let mut bytes = [0; 16];
    // The system's randomness is there wherever Ore runs: the window's own event loop, and the
    // standard library's hash maps, are built on it the same way.
    #[expect(clippy::expect_used, reason = "every platform Ore runs on gives random bytes")]
    getrandom::fill(&mut bytes).expect("the system gives random bytes");
    bytes
}

/// Why the system didn't open a page or a link, in the words of a sentence's end.
fn unopened(err: OpenUrlError) -> String {
    match err {
        OpenUrlError::Failed(why) => why,
        other => other.to_string(),
    }
}

/// What makes mail written at `date` its own wherever it is copied: that date, which its Date
/// header says, and a random number its Message-ID and MIME boundaries are made of.
fn stamp(date: Timestamp) -> Stamp {
    Stamp { date, unique: random_number() }
}

/// Whether this run asks for the demo: `--demo`, in a debug build.
fn asks_for_demo() -> bool {
    cfg!(debug_assertions) && rune::extra_args().iter().any(|arg| arg == "--demo")
}

#[cfg(test)]
mod tests;
