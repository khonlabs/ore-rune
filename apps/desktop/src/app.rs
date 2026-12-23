mod accent;
mod accounts;
mod alerts;
mod arrivals;
mod assistant;
mod avatars;
mod bodies;
mod calendar;
mod choosing;
mod compose;
mod disk;
#[cfg(test)]
pub(crate) mod fake_web;
mod files;
mod filing;
mod history;
mod icon;
mod invitations;
mod keys;
mod layout;
mod links;
mod mail;
mod mail_app;
mod motion;
mod notices;
mod notify;
mod outbox;
mod outside;
mod phone;
mod prefs;
mod quitting;
mod random;
#[cfg(test)]
mod scale;
mod scenes;
mod scheduled;
mod serving;
mod signing_in;
mod snoozes;
mod sources;
mod sync;
mod unsubscribing;
mod updates;
mod wake;
mod web_pages;
mod welcome;
mod workers;
mod workspace;

use std::path::PathBuf;
use std::sync::Arc;

use ore_calendar::store::CalendarStore;
use ore_core::selection::Cause;
use ore_core::{MailIntent, MailStore, Scope, Selection, StoreError, Timestamp, Undo, fixture};
use ore_feature_accounts::Sheet;
use ore_feature_composer::{self as composer, Dock};
use ore_feature_message_list::{self as message_list, MessageList};
use ore_feature_outbox::Outbox;
use ore_feature_overview::Overview;
use ore_feature_reader::{self as reader, Reader};
use ore_feature_settings::{Appearance, Choice, Choices, Settings};
use ore_feature_sidebar::Arrangement;
use ore_feature_workspace::Workspace;
use ore_net::{Fetch, Web};
use ore_ui::keys::Lead;
use ore_ui::prose::TextScale;
use ore_ui::{Theme, format};
use rune::dirs::AppDirs;
use rune::{Tx, WakeKey, Waker};
use rune_kit::shell::PaneState;

use accent::ChosenAccent;
pub(crate) use alerts::Alerts;
use assistant::Assistant;
pub(crate) use assistant::Purpose;
use avatars::Avatars;
pub(crate) use bodies::Bodies;
pub(crate) use calendar::{Calendar, Half};
use compose::{Attaching, Originals, Pasting};
use disk::{Disk, Source};
use files::Files;
pub(crate) use files::Folders;
pub(crate) use history::History;
use history::{Change, ChangeId};
use icon::Icon;
use invitations::{Invitations, Wanted};
use keys::{Keys, Said};
use layout::Frame;
pub(crate) use mail::{Mail, MailEvent, Unopened};
#[cfg(target_os = "macos")]
pub(crate) use mail_app::LaunchServices;
use mail_app::{DefaultMailApp, DemoLinks};
pub(crate) use notices::{Notice, Notices};
use notify::Notifications;
use outbox::Mailer;
pub(crate) use outside::Outside;
use phone::Phone;
use prefs::{Preference, Preferences};
pub(crate) use quitting::{Quitting, Unfinished};
pub(crate) use random::random_number;
use random::{random_bytes, stamp};
pub(crate) use scenes::SCENES;
use signing_in::SignIns;
use sources::Sources;
use sync::Syncs;
use sync::nearby::Nearby;
use unsubscribing::Unsubscribing;
pub(crate) use updates::Demo as DemoUpdates;
use updates::Updating;
pub(crate) use updates::{data_dir, quit_for_update, this_copy};
use wake::Wake;
use web_pages::WebPages;
use welcome::Mark;

use crate::shell::{self, MenuBar};

/// Ore's id among the system's apps: where its files are kept is named after it.
const APP_ID: &str = "com.khonlabs.ore";
/// The demo as the system knows it: its own app, beside the person's Ore.
const DEMO_ID: &str = "com.khonlabs.ore.demo";

/// The file in Ore's data folder that holds the person's mail.
const MAIL_FILE: &str = "Mail.sqlite";

/// Registers Ore with the system's notifications, under its id: before any window opens.
pub(crate) fn register_notifications() {
    notify::register(APP_ID, "Ore");
}

/// Gives Ore's windows its id as the desktop knows apps (Wayland's `app_id`, X11's `WM_CLASS`), so
/// it finds them Ore's entry, `com.khonlabs.ore.desktop`, and its icon: before any window opens.
#[cfg(target_os = "linux")]
pub(crate) fn name_windows() {
    rune::set_app_id(APP_ID);
}

/// Makes this the only Ore running, before it opens the mail or a window: false when another already
/// runs, which has then come to the front and taken this launch's links, so this one goes. Windows and
/// Linux start a process for each launch; a Mac keeps to one itself, but for a copy run outside its
/// app. An Ore an update starts on Linux waits here for the one it takes the place of to go. Where
/// this can't tell, the mail file's own lock does ([`Mail::InUse`]). The demo runs beside the
/// person's own Ore.
pub(crate) fn only_instance() -> bool {
    if asks_for_demo() {
        return rune::single_instance(DEMO_ID);
    }
    rune::single_instance(APP_ID)
}

/// The wake that closes a notice once its time is up.
const NOTICE_DUE: WakeKey = WakeKey::new(1);

/// The wake that keeps a draft once the person has paused typing.
const DRAFT_DUE: WakeKey = WakeKey::new(2);

/// The wake that asks the servers for what the search field holds once the person has paused
/// typing.
const SEARCH_DUE: WakeKey = WakeKey::new(5);

/// The wake as the day ends, when the list's dates count from the next.
const DATES_DUE: WakeKey = WakeKey::new(8);

/// The window's state. Features reach it only through their host traits (`hosts.rs`).
pub struct App {
    /// Ore's look, its signal in the accent the person chose for their computer or in ember.
    pub(crate) theme: Theme,
    /// Whether the person chose an accent, as the system last said; none where it isn't asked.
    accent: Option<ChosenAccent>,
    /// Whether the mail is there to show.
    pub(crate) mail: Mail,
    /// The mail, all but its bodies; empty until it has loaded.
    pub(crate) store: MailStore,
    /// The calendars, their events and the changes on their way; empty until they have loaded.
    pub(crate) calendars: CalendarStore,
    /// The window's tabs, and the panes side by side in each.
    pub(crate) workspace: Workspace,
    /// Where the person is in the calendar, and how they chose it look.
    pub(crate) calendar: Calendar,
    /// Where the mail is kept, and its bodies read from.
    disk: Disk,
    /// What wakes the window when work on another thread finishes.
    wake: Wake,
    /// What the list of the tab that shows shows: the scope chosen in the sidebar.
    pub(crate) scope: Scope,
    /// The messages chosen in the list: one, open in the reader, or several.
    pub(crate) selection: Selection,
    /// The first key of a two-key shortcut (g, *) while it waits for the second.
    pub(crate) lead: Lead,
    pub(crate) message_list: MessageList,
    pub(crate) overview: Overview,
    pub(crate) reader: Reader,
    /// The bodies the reader shows, read and with their pictures.
    pub(crate) bodies: Bodies,
    /// The pages the reader shows as their senders laid them out, in web views.
    pub(crate) web_pages: WebPages,
    /// The invitations the messages the reader shows carry, read and matched to the calendars.
    pub(crate) invitations: Invitations,
    /// The message the rows beside it were last fetched around.
    pub(crate) nearby: Nearby,
    /// The logos of the companies people write from, for their faces.
    avatars: Avatars,
    /// Ore's own mark, which heads the welcome.
    pub(crate) mark: Mark,
    /// The files the person opens and saves, on their way.
    files: Files,
    /// The messages saved or forwarded as files, waiting for their sources.
    sources: Sources,
    /// The messages being written, docked in the window's corner.
    pub(crate) dock: Dock,
    /// What each composer waiting for the message it starts from waits on.
    originals: Originals,
    /// The files the person attaches, being read.
    attaching: Attaching,
    /// The pictures the person pasted along with words, on their way.
    pasting: Pasting,
    /// What hands the messages sent to their servers.
    mailer: Mailer,
    /// What keeps each account up to date with its server.
    syncs: Syncs,
    /// What forgets the passwords of the accounts removed, and of those never added.
    keys: Keys,
    /// What tells the person of new mail, and alerts before events, in the system's notifications.
    pub(crate) notifications: Notifications,
    /// What hands phone links to the app that makes calls.
    phone: Phone,
    /// The alerts before events: what went off, what the person put off, what shows.
    pub(crate) alerts: Alerts,
    /// The sheet that adds an account, or renews an account's password.
    pub(crate) account_sheet: Sheet,
    /// What signs in with what the person entered on the sheet.
    sign_ins: SignIns,
    /// Settings' panel: whether it is open, and on which page.
    pub(crate) settings: Settings,
    /// What the person chose in Settings.
    pub(crate) choices: Choices,
    /// The AI provider the person reaches with their own key, as they set it up.
    pub(crate) assistant: Assistant,
    pub(crate) unsubscribing: Unsubscribing,
    /// The assistant's chat beside the mail.
    pub(crate) assistant_panel: ore_feature_assistant::Panel,
    /// The language the person's system reads in, of those the assistant knows: what mail is
    /// translated into until they name another in Settings.
    system_language: Option<ore_ai::Language>,
    /// How large the person reads what messages say.
    pub(crate) text_scale: TextScale,
    /// The appearance the window's frame was last told to take: `None` until it first is.
    window_appearance: Option<Appearance>,
    /// Ore's icon, counting the mail unread.
    pub(crate) icon: Icon,
    /// When the next message scheduled on a server goes, as the window last looked.
    next_scheduled: Option<Timestamp>,
    /// The menu bar, offering what the keys do.
    pub(crate) menu_bar: MenuBar,
    /// Which app opens email links, where the system says and lets Ore become it.
    pub(crate) mail_app: Option<DefaultMailApp>,
    /// This copy's updates, where it keeps itself current.
    pub(crate) updating: Option<Updating>,
    /// What the Outbox shows of the messages whose tries failed.
    pub(crate) outbox: Outbox,
    /// The changes the person made, to take back.
    pub(crate) history: History,
    /// What a change did and what went wrong, over the foot of the window.
    pub(crate) notices: Notices,
    /// The sidebar's width, and whether it shows, docked, as the person leaves it.
    pub(crate) sidebar: PaneState,
    /// The sidebar while the window has no room to dock it: folded away, or over the content.
    pub(crate) floating_sidebar: PaneState,
    /// Whether the window has focus: Ore in front, the person at it.
    focused: bool,
    /// How wide the window was as last laid out, in points, for the keys and the menu bar to show
    /// and hide the sidebar it has room for; unbounded before its first layout.
    pub(crate) window_width: f32,
    /// How the person arranged the sidebar.
    pub(crate) arrangement: Arrangement,
    /// Where the preferences the person changes are written.
    preferences: Preferences,
    /// Where the window is on the desktop, since it first showed, or was last left.
    frame: Option<Frame>,
    /// Where quitting stands, while it waits for what isn't finished.
    pub(crate) quitting: Quitting,
}

impl App {
    /// Ore on the person's mail and preferences, kept in their data and config folders. A
    /// snapshot or scripted run, or `--demo` in a debug build, opens on the demo accounts
    /// instead, kept in memory for the run alone with preferences of its own, so it never reads
    /// or changes the person's.
    pub fn new() -> Self {
        let web = Arc::new(Web::new());
        if cfg!(debug_assertions) && (rune::is_headless() || asks_for_demo()) {
            // Starting clears away the saves cut off as Ore last closed: the demo's folders are its
            // own, for a save under way in the person's own Ore to go on.
            let mut app = Self::demo(web, AppDirs::new(DEMO_ID).as_ref().map(Folders::of));
            // Snapshots leave the demo account out: each scene that shows it adds it.
            if !rune::is_headless() {
                app.add_demo_account();
            }
            return app;
        }
        let dirs = AppDirs::new(APP_ID);
        let outside = Outside::own(web, dirs.as_ref().map(Folders::of));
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
    /// Nothing once it is there, as `--demo` adds it under a scene that asks for it too.
    pub(crate) fn add_demo_account(&mut self) {
        let account = sync::demo::account();
        if self.store.account(account.id).is_some() {
            return;
        }
        if let Err(err) = self.store.add_account(account, Vec::new()) {
            panic!("the demo account doesn’t fit beside the fixture’s: {err}");
        }
    }

    /// Ore on the mail in the file at `path`, made if there is none, and on what is `outside`;
    /// the mail opens on the disk thread.
    pub(crate) fn on_file(path: PathBuf, outside: Outside) -> Self {
        Self::start(Source::File(path), MailStore::new(), Mail::Opening(Vec::new()), outside)
    }

    fn start(source: Source, store: MailStore, mail: Mail, outside: Outside) -> Self {
        let Outside {
            prefs,
            servers,
            keychain,
            sign_in,
            on_web,
            web,
            logos,
            folders,
            notifier,
            dialer,
            accent,
            http,
            ai_keys,
            system_language,
        } = outside;
        let wake = Wake::default();
        let (preferences, kept) = Preferences::start(prefs, wake.clone());
        let workspace = kept.workspace.restored();
        let mut disk = Disk::start(source, wake.clone());
        if let Some(folders) = &folders {
            disk.tidy(folders.clone());
        }
        let mut app = Self {
            theme: Theme::ore(),
            accent: None,
            mail,
            store,
            calendars: CalendarStore::new(),
            calendar: Calendar::new(kept.calendar_view, kept.calendar_choices),
            disk,
            bodies: Bodies::new(web.clone(), wake.clone()),
            web_pages: WebPages::new(wake.clone()),
            invitations: Invitations::new(format::zone(), wake.clone()),
            nearby: Nearby::default(),
            avatars: Avatars::new(logos, wake.clone()),
            mark: Mark::default(),
            files: Files::new(folders, wake.clone()),
            sources: Sources::default(),
            dock: Dock::default(),
            originals: Originals::default(),
            attaching: Attaching::new(wake.clone()),
            pasting: Pasting::new(web, wake.clone()),
            mailer: Mailer::new(wake.clone()),
            syncs: Syncs::new(servers, wake.clone()),
            sign_ins: SignIns::new(sign_in, on_web, keychain.clone(), wake.clone()),
            keys: Keys::start(keychain, wake.clone()),
            notifications: Notifications::start(notifier, wake.clone()),
            phone: phone::through(dialer, wake.clone()),
            alerts: Alerts::default(),
            account_sheet: Sheet::default(),
            settings: Settings::default(),
            choices: kept.choices,
            assistant: Assistant::new(kept.ai, http.clone(), ai_keys, wake.clone()),
            unsubscribing: unsubscribing::through(http, wake.clone()),
            assistant_panel: ore_feature_assistant::Panel::default(),
            system_language,
            text_scale: kept.text_scale,
            window_appearance: None,
            icon: Icon::default(),
            next_scheduled: None,
            menu_bar: MenuBar::default(),
            mail_app: None,
            updating: None,
            outbox: Outbox::default(),
            wake,
            scope: workspace.tab().left().scope,
            workspace,
            selection: Selection::None,
            lead: Lead::Idle,
            message_list: MessageList::default(),
            overview: Overview::default(),
            reader: Reader::default(),
            history: History::default(),
            notices: Notices::default(),
            sidebar: kept.layout.sidebar(),
            floating_sidebar: kept.layout.sidebar().collapsed(),
            focused: false,
            window_width: f32::INFINITY,
            arrangement: kept.arrangement,
            preferences,
            frame: kept.layout.frame,
            quitting: Quitting::default(),
        };
        if let Some(setting) = accent {
            app.follow_accent(setting);
        }
        app.settings.ai_mut().load(app.assistant.setup());
        app.keep_to_one_tab();
        app
    }

    /// Hands work on other threads the window's waker, once it has one, and has Ore's mark decoded
    /// for the welcome.
    pub(crate) fn setup(&mut self, waker: Waker) {
        self.wake.set(waker);
        self.mark.load(self.wake.waker());
    }

    /// Takes in what work on other threads finished, keeps the drafts due, starts the mail due on
    /// its way, moves each account's syncing on, saves what changed, starts what the window now
    /// needs, has the icon, the default mail app's row and the menu bar follow, and shows and closes
    /// notices and moves the calendar on by the clock, `now`. The list moves on screen as what it
    /// shows does. True when what it shows changed.
    pub(crate) fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let list = self.list_on_screen();
        let accented = self.take_accent();
        self.follow_appearance(tx);
        let tiles = self.files.transfers().shown();
        let changed = self.take_disk(tx);
        let attached = self.take_attached(now);
        self.take_files(tx);
        let kept = composer::poll(self, now);
        match self.dock.next_due() {
            Some(due) => tx.wake_at_key(DRAFT_DUE, due),
            None => tx.cancel_wake(DRAFT_DUE),
        }
        let mailed = self.take_reports() | self.poll_snoozes(now, tx) | self.poll_unsubscribing();
        // Before syncing moves on, so an account just added starts at once, and what a click on a
        // notification asks of a server is asked in this pass.
        let signed = self.take_signed_in(tx);
        self.take_keys();
        self.take_calls();
        let clicked = self.hear_notifications(tx);
        let synced = self.poll_sync(tx);
        let mailed = self.follow_conversation() | self.start_due(now) | mailed;
        self.wake_for_sync(now, tx);
        self.wake_for_outbox(now, tx);
        self.follow_notifications();
        // Saved before any body is asked for, so the disk, doing its jobs in order, finds it.
        self.save_changes();
        // After all that changed the outbox and the drafts: a question about one gone closes.
        let outboxed = ore_feature_outbox::refresh(self);
        let asked = message_list::refresh(self, now);
        match message_list::next_due(self) {
            Some(due) => tx.wake_at_key(SEARCH_DUE, due),
            None => tx.cancel_wake(SEARCH_DUE),
        }
        if let Some(due) = message_list::dates_due(self, now) {
            tx.wake_at_key(DATES_DUE, due);
        }
        let scheduled = self.follow_scheduled(now, tx);
        if let Some(why) = self.preferences.failure() {
            self.tell(why);
        }
        self.follow_unread();
        let linked = self.follow_mail_app();
        let updated = self.poll_updates(now, tx);
        shell::settle_sidebar(self);
        let menus = shell::menu_bar(self);
        self.menu_bar.show(menus);
        let told = self.notices.poll(now, tx.window_visible());
        match self.notices.next_due() {
            Some(due) => tx.wake_at_key(NOTICE_DUE, due),
            None => tx.cancel_wake(NOTICE_DUE),
        }
        let faces = self.refresh_faces() | self.mark.settle();
        let ticked = self.poll_calendar(now, tx);
        self.poll_alerts(now, tx);
        // A conversation asked for as Markdown, or summed up, goes once every body it needs has
        // come, and a message to translate once its own has.
        let read = self.refresh_bodies()
            | self.refresh_web_pages(tx)
            | reader::poll_transcript(self, tx)
            | reader::poll_summary(self)
            | reader::poll_translations(self);
        // After all that moved what the panes show.
        self.follow_calendar_pane();
        // What the reader asks about mail gone meanwhile goes with it: the window's keys wait on it.
        let closed = reader::follow_store(self);
        // An answer written under a conversation the reader no longer shows moves on from it.
        let answers_followed = composer::follow_reader(self);
        if attached || composer::comes_up(self) {
            tx.animated();
        }
        let quitting = self.follow_quit(now, tx);
        let assisted = self.poll_assistant(now);
        self.look_nearby();
        self.look_up_threads(now, tx);
        self.move_list(list, tx);
        read | (self.files.transfers().shown() != tiles)
            | self.refresh_invitations()
            | faces
            | scheduled
            | changed
            | attached
            | kept
            | closed
            | answers_followed
            | mailed
            | signed
            | clicked
            | synced
            | outboxed
            | asked
            | told
            | linked
            | updated
            | ticked
            | accented
            | assisted
            | quitting
    }

    /// Takes in what the keychain's worker said: a secret forgotten is listed to forget no more,
    /// and what went wrong is told.
    fn take_keys(&mut self) {
        while let Some(said) = self.keys.said() {
            match said {
                Said::Forgotten(account) => self.store.secret_forgotten(account),
                Said::Failed(why) => self.tell(why),
            }
        }
    }

    /// Keeps every draft being written as it stands, saved at once, finishes what is under way, has
    /// the servers take what changed and was written here, saves what came of it and closes the mail
    /// file, waiting for that, keeps how the window is laid out and puts in place an update
    /// downloaded: the window is going, or the app quitting.
    pub(crate) fn close(&mut self, tx: &mut Tx) {
        // What Settings has written, first: the composers then follow it as they are left.
        self.close_settings();
        composer::leave_all(self);
        // Before each wait for the servers, so that whoever forces Ore to quit meanwhile loses
        // nothing typed, nor what a server said of a message sent.
        self.save_changes();
        self.finish_under_way(tx);
        self.save_changes();
        self.finish_changes();
        self.finish_threads();
        // The last passwords forgotten first, so the file lists only those still kept.
        self.keys.close();
        self.take_keys();
        self.keep_chats();
        self.disk.close(self.store.take_changes(), self.calendars.take_changes());
        self.keep_layout();
        self.preferences.close();
        // Last, once all else is kept: an update downloaded goes in for the next launch.
        self.install_on_quit();
    }

    /// The window came to the front, `focused`, or left it. Ore's notifications stay quiet while it
    /// is there, and what comes into the open conversation is read ([`App::sees_page`]); the
    /// accounts' servers hear of what changed here, and Ore of what changed there, as the person
    /// comes and goes ([`App::attend`]). Back, Ore looks again at what may have changed behind its
    /// back: the time zone (the poll after this moves the dates and the calendar on with it), what
    /// the system lets it notify, which app opens email links, the accent the person chose, and the
    /// calendars while they show.
    pub(crate) fn focus(&mut self, focused: bool, _: &mut Tx) {
        self.focused = focused;
        self.attend(focused);
        if focused {
            self.notifications.returned();
            format::reread_zone();
            self.returned_to_mail_app();
            self.ask_accent();
            if self.shows_calendar() {
                self.look_at_calendars();
            }
        }
    }

    /// Keeps how the person arranged the sidebar for the next launch.
    pub(crate) fn keep_arrangement(&mut self) {
        self.preferences.keep(Preference::sidebar(&self.arrangement));
    }

    /// Takes in `choice`, made in Settings, and keeps it for the next launch. The window's frame
    /// takes a new appearance as the frame after it is drawn; logos turned off are forgotten; with
    /// tabs turned off, the window keeps the tab that shows alone.
    pub(crate) fn make_choice(&mut self, choice: Choice) {
        self.choices.apply(choice);
        self.preferences.keep(Preference::Choice(choice));
        match choice {
            Choice::SenderLogos(false) => {
                self.avatars.forget(&mut self.disk, format::now());
            }
            Choice::WindowTabs(_) => self.keep_to_one_tab(),
            _ => {}
        }
    }

    /// Closes Settings, once what it has written is kept, and what its Calendar page has open:
    /// Settings covers the window, and what comes forward (a composer, a notification's message, an
    /// alert's event) mustn't sit behind it.
    pub(crate) fn close_settings(&mut self) {
        ore_feature_settings::close(self);
        self.calendar.half.close_settings();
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
    /// the bodies it shows, which of the messages beside the one open to download ahead, a
    /// search's results, files opening and saving, what composers start from and the files they
    /// attach, the messages on their way, each account's server, the sign-ins under way, and what
    /// the system's notifications let Ore do.
    pub(crate) fn is_settled(&self) -> bool {
        !matches!(self.mail, Mail::Opening(_))
            && self.bodies.is_settled()
            && self.nearby.is_settled()
            && self.invitations.is_settled()
            && self.avatars.is_settled()
            && self.mark.is_settled()
            && message_list::is_settled(self)
            && self.files.transfers().is_idle()
            && self.sources.is_idle()
            && self.dock.is_settled()
            && !self.disk.is_noting()
            && self.mailer.is_idle()
            && self.unsubscribing.is_idle()
            && self.syncs.is_idle()
            && self.sign_ins.is_idle()
            && self.notifications.is_settled()
            && self.phone.is_idle()
            && self.accent_is_settled()
            && self.mail_app.as_ref().is_none_or(DefaultMailApp::is_settled)
            && self.updating.as_ref().is_none_or(Updating::is_settled)
            && self.assistant.is_idle()
    }

    /// Reads the invitations of the messages the reader shows, once their bodies are read, and
    /// keeps where each stands on the calendars; has the calendars that don't show one yet read
    /// again.
    fn refresh_invitations(&mut self) -> bool {
        let wanted: Vec<Wanted> = reader::shown(self)
            .into_iter()
            .filter(|&message| self.bodies.reading(message).document().is_some())
            .filter_map(|message| self.store.message(message))
            .filter_map(|message| {
                let file = message.attachments.invitation()?;
                Some(Wanted { message: message.id, account: message.account, part: file.part.clone() })
            })
            .collect();
        // The person's as it is now: the calendar's own waits for it to show.
        let zone = format::zone();
        let bodies = &self.bodies;
        let changed =
            self.invitations.refresh(&mut self.disk, &wanted, &self.calendars, &zone, |message| bodies.keeps(message));
        for account in self.invitations.take_awaited() {
            self.await_invitation(account);
        }
        changed
    }

    /// Carries out `intent`, the person's in the window, on the messages it names and no others
    /// ([`App::change_mail`]).
    pub(crate) fn perform(&mut self, intent: MailIntent) {
        let cause = self.cause_of(&intent.action, &intent.messages);
        self.change_mail(intent, cause);
    }

    /// Carries out `intent`, `cause`'s, keeping what takes it back, and says what it did when that is
    /// not plain where it happened: "Archived", with Undo. What it takes out of the list is no longer
    /// chosen, and once the person is done with the message they had open, the row that slides into
    /// its place opens, as in every mail app ([`App::follow_change`]). The change kept, where it
    /// changed any mail that can be taken back.
    fn change_mail(&mut self, intent: MailIntent, cause: Cause) -> Option<ChangeId> {
        let stood = self.stood();
        let undo = match self.store.apply(&intent, format::now()) {
            Ok(undo) => undo,
            Err(err) => {
                self.report(err);
                return None;
            }
        };
        let change = (!undo.is_empty()).then(|| {
            let what = notices::what_changed(&self.store, &intent.action, self.counted(&undo));
            let change = self.history.record(Change::Mail(undo));
            if let Some(what) = what {
                self.notices.say(Notice::Changed { what, change });
            }
            change
        });
        self.follow_change(stood, cause);
        change
    }

    /// What `undo`'s change counts in its notice: its messages, or their conversations while the
    /// list is by conversation.
    fn counted(&self, undo: &Undo) -> notices::Counted {
        if !self.choices.group_conversations {
            return notices::Counted::Messages(undo.messages().count());
        }
        let threads: std::collections::HashSet<_> =
            undo.messages().filter_map(|id| self.store.message(id)).map(|m| m.thread).collect();
        notices::Counted::Conversations(threads.len())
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
        self.told_while_quitting();
    }

    /// Tells the person of each of `problems`.
    fn tell_all(&mut self, problems: impl IntoIterator<Item = String>) {
        for problem in problems {
            self.tell(problem);
        }
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether this run asks for the demo: `--demo`, in a debug build. What ships has neither it nor the
/// [`SCENES`], and leaves both out of its file.
fn asks_for_demo() -> bool {
    cfg!(debug_assertions) && rune::extra_args().iter().any(|arg| arg == "--demo")
}

#[cfg(test)]
mod tests;
