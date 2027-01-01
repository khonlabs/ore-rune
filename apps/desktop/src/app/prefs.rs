//! The person's preferences, kept between launches by `rune::prefs`: `prefs.json` in Ore's config
//! folder. They are read once, as Ore starts and before its first frame, which shows them; the
//! file holds a few lines. Each change is written on a worker of its own, in the order made, so a
//! slow disk never holds up a frame, and quitting waits for the last of them, as for the mail. One
//! that can't be written is tried again with the next, and as Ore closes. What the file holds that this
//! Ore can't read stays in it: a newer one, or the person, may have written it.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use ore_ai::{Change, Language, Provider, Setup};
use ore_core::chat::{ChatOrder, ConversationView};
use ore_core::density::Density;
use ore_core::document::RemoteContent;
use ore_core::new_mail::Notify;
use ore_core::newer::Reveal;
use ore_core::renderer::Renderer;
use ore_core::{AccountId, Tabs};
use ore_feature_calendar::{CalendarChoice, CalendarChoices, HourHeight, Kind, WeekStart, WorkingHours};
use ore_feature_settings::{Appearance, Choice, Choices, UNDO_SEND_CHOICES};
use ore_feature_sidebar::Arrangement;
use ore_ui::PaneStyle;
use ore_ui::keys::Keymap;
use ore_ui::prose::TextScale;
use rune::prefs::{FromPrefsValue, Prefs, PrefsError, ToPrefsValue};
use rune::rune_json::Value;

use super::alerts::KeptAlerts;
use super::layout::Layout;
use super::wake::Wake;
use super::workspace::KeptWorkspace;

/// The longest quitting waits for the preferences still to be written.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

/// Where each preference is kept in the file. Never changed: a file an earlier Ore wrote reads by
/// them.
const SIDEBAR_ORDER: &str = "sidebar.order";
const CLOSED_ACCOUNTS: &str = "sidebar.closed-accounts";
const APPEARANCE: &str = "appearance";
/// "separate" or "joined".
const PANES: &str = "window.panes";
const LOAD_REMOTE_CONTENT: &str = "reading.load-remote-content";
/// "ore", "web-view" or "automatic".
const RENDERER: &str = "reading.renderer";
const TEXT_SCALE: &str = "reading.text-scale-percent";
const SENDER_LOGOS: &str = "reading.sender-logos";
const GROUP_CONVERSATIONS: &str = "reading.group-conversations";
/// "thread" or "chat".
const CONVERSATION_VIEW: &str = "reading.conversation-view";
const CHAT_NEWEST_FIRST: &str = "reading.chat-newest-first";
/// "full" or "compact".
const LIST_DENSITY: &str = "reading.list-density";
/// "button" or "scroll".
const NEWER_MAIL: &str = "reading.newer-mail";
/// The categories with tabs over the Inbox beside Primary, by their names.
const INBOX_TABS: &str = "inbox.tabs";
const UNDO_SEND_SECONDS: &str = "sending.undo-send-seconds";
const UNREAD_BADGE: &str = "app-icon.unread-count";
/// "off", "primary" or "all"; an earlier Ore kept whether it told of new mail at all.
const NOTIFY_NEW_MAIL: &str = "notifications.new-mail";
const EVENT_ALERTS: &str = "notifications.event-alerts";
/// How far the alerts before events had come, as `alerts::KeptAlerts` writes it.
const ALERTS: &str = "notifications.alerts";
const SINGLE_KEYS: &str = "shortcuts.single-keys";
/// The shortcuts whose keys the person changed, by their names, as `Keymap::written` writes them.
const KEYMAP: &str = "shortcuts.keys";
/// The window's tabs and their panes, as `workspace::KeptWorkspace` writes them.
const TABS: &str = "window.tabs";
/// Whether the window works in tabs at all.
const USE_TABS: &str = "window.use-tabs";
const CALENDAR_VIEW: &str = "calendar.view";
const WEEK_START: &str = "calendar.week-start";
const WEEKENDS: &str = "calendar.weekends";
const BUSY_YEAR: &str = "calendar.busy-year";
const WEEK_NUMBERS: &str = "calendar.week-numbers";
const DAY_START_HOUR: &str = "calendar.day-start-hour";
const DAY_END_HOUR: &str = "calendar.day-end-hour";
/// An IANA zone's name; empty for none.
const SECOND_ZONE: &str = "calendar.second-zone";
const SHOW_DECLINED: &str = "calendar.show-declined";
const DIM_PAST: &str = "calendar.dim-past";
const HOUR_HEIGHT: &str = "calendar.hour-height";
/// Where the window was on the desktop, as `layout::Frame` writes it.
const WINDOW_FRAME: &str = "window.frame";
const SIDEBAR_WIDTH: &str = "sidebar.width";
const SIDEBAR_SHOWN: &str = "sidebar.shown";
/// The AI provider chosen, by its name; empty for none.
const AI_PROVIDER: &str = "ai.provider";
/// The address of the OpenAI-compatible server.
const AI_ENDPOINT: &str = "ai.endpoint";
/// The server its key was saved for; an earlier Ore kept none, and its key is for the address kept.
const AI_KEY_SERVER: &str = "ai.compatible.key-server";
/// The person's own language, by its code; empty for none.
const AI_LANGUAGE: &str = "ai.language";
/// How the person writes from each of their addresses: their style guides, by the address.
const AI_STYLES: &str = "ai.styles";

/// Where the model chosen at `provider` is kept.
fn ai_model(provider: Provider) -> String {
    format!("ai.{}.model", provider.name())
}

/// Where whether the credential store keeps a key for `provider` is kept: never the key.
fn ai_key(provider: Provider) -> String {
    format!("ai.{}.key", provider.name())
}

/// A preference the person changed.
pub(crate) enum Preference {
    /// How they arranged the sidebar.
    Sidebar(Vec<&'static str>, Vec<AccountId>),
    /// One of their choices in Settings.
    Choice(Choice),
    /// The keys they changed in Settings.
    Keymap(Keymap),
    /// How large they read what messages say.
    TextScale(TextScale),
    /// The calendar's view they chose last.
    CalendarView(Kind),
    /// One of their choices of how the calendar looks.
    Calendar(CalendarChoice),
    /// How the window was laid out as it closed.
    Layout(Layout),
    /// Its tabs and their panes as it closed.
    Workspace(KeptWorkspace),
    /// How far the alerts before events have come.
    Alerts(KeptAlerts),
    /// How they set up the assistant.
    Ai(Change),
}

impl Preference {
    pub(crate) fn sidebar(arrangement: &Arrangement) -> Self {
        Self::Sidebar(arrangement.order(), arrangement.closed().collect())
    }
}

/// What the preferences held as Ore started.
pub(crate) struct Kept {
    pub(crate) arrangement: Arrangement,
    pub(crate) choices: Choices,
    pub(crate) keymap: Keymap,
    pub(crate) text_scale: TextScale,
    pub(crate) workspace: KeptWorkspace,
    pub(crate) alerts: Option<KeptAlerts>,
    pub(crate) calendar_view: Kind,
    pub(crate) calendar_choices: CalendarChoices,
    pub(crate) layout: Layout,
    pub(crate) ai: Setup,
}

impl Kept {
    /// What `prefs` holds, each preference it lacks or can't read at its default.
    fn read(prefs: &Prefs) -> Self {
        let order: Vec<String> = prefs.get(SIDEBAR_ORDER).unwrap_or_default();
        let closed: Vec<u64> = prefs.get(CLOSED_ACCOUNTS).unwrap_or_default();
        let defaults = Choices::DEFAULT;
        let appearance = prefs.get::<String>(APPEARANCE).and_then(|name| Appearance::named(&name));
        let panes = prefs.get::<String>(PANES).and_then(|name| PaneStyle::named(&name));
        let remote_content = prefs
            .get::<bool>(LOAD_REMOTE_CONTENT)
            .map(|load| if load { RemoteContent::Load } else { RemoteContent::Ask });
        let renderer = prefs.get::<String>(RENDERER).and_then(|name| Renderer::named(&name));
        let conversation_view = prefs.get::<String>(CONVERSATION_VIEW).and_then(|name| ConversationView::named(&name));
        let chat_order = prefs.get::<bool>(CHAT_NEWEST_FIRST).map(ChatOrder::newest_first);
        let newer_mail = prefs.get::<String>(NEWER_MAIL).and_then(|name| Reveal::named(&name));
        let list_density = prefs.get::<String>(LIST_DENSITY).and_then(|name| Density::named(&name));
        let undo_send = prefs
            .get::<u64>(UNDO_SEND_SECONDS)
            .map(Duration::from_secs)
            .filter(|hold| UNDO_SEND_CHOICES.contains(hold));
        Self {
            arrangement: Arrangement::restore(&order, closed.into_iter().map(AccountId)),
            choices: Choices {
                appearance: appearance.unwrap_or(defaults.appearance),
                panes: panes.unwrap_or(defaults.panes),
                window_tabs: prefs.get(USE_TABS).unwrap_or(defaults.window_tabs),
                list_density: list_density.unwrap_or(defaults.list_density),
                remote_content: remote_content.unwrap_or(defaults.remote_content),
                renderer: renderer.unwrap_or(defaults.renderer),
                sender_logos: prefs.get(SENDER_LOGOS).unwrap_or(defaults.sender_logos),
                group_conversations: prefs.get(GROUP_CONVERSATIONS).unwrap_or(defaults.group_conversations),
                inbox_tabs: prefs
                    .get::<Vec<String>>(INBOX_TABS)
                    .map_or(defaults.inbox_tabs, |names| Tabs::named(&names)),
                conversation_view: conversation_view.unwrap_or(defaults.conversation_view),
                chat_order: chat_order.unwrap_or(defaults.chat_order),
                newer_mail: newer_mail.unwrap_or(defaults.newer_mail),
                undo_send: undo_send.unwrap_or(defaults.undo_send),
                unread_badge: prefs.get(UNREAD_BADGE).unwrap_or(defaults.unread_badge),
                notify_new_mail: notify_new_mail(prefs).unwrap_or(defaults.notify_new_mail),
                event_alerts: prefs.get(EVENT_ALERTS).unwrap_or(defaults.event_alerts),
                single_keys: prefs.get(SINGLE_KEYS).unwrap_or(defaults.single_keys),
            },
            keymap: Keymap::read(prefs.get(KEYMAP).unwrap_or_default()),
            text_scale: prefs.get(TEXT_SCALE).map(TextScale::nearest).unwrap_or_default(),
            workspace: prefs.get(TABS).unwrap_or_default(),
            alerts: prefs.get(ALERTS),
            calendar_view: prefs.get::<String>(CALENDAR_VIEW).and_then(|name| Kind::named(&name)).unwrap_or_default(),
            calendar_choices: calendar_choices(prefs),
            layout: Layout::kept(prefs.get(WINDOW_FRAME), prefs.get(SIDEBAR_WIDTH), prefs.get(SIDEBAR_SHOWN)),
            ai: ai_setup(prefs),
        }
    }
}

/// Which new mail `prefs` holds that Ore tells of, if it holds that in a shape Ore can read. Told of
/// new mail by an earlier Ore, which knew no tabs to tell it by, the person is told of Primary's.
fn notify_new_mail(prefs: &Prefs) -> Option<Notify> {
    let named = || prefs.get::<String>(NOTIFY_NEW_MAIL).and_then(|name| Notify::named(&name));
    let earlier = prefs.get::<bool>(NOTIFY_NEW_MAIL).map(|on| if on { Notify::Primary } else { Notify::Off });
    earlier.or_else(named)
}

/// The assistant as `prefs` holds it set up, each part it lacks or can't read unset.
fn ai_setup(prefs: &Prefs) -> Setup {
    let mut setup = Setup::default();
    setup.apply(Change::Provider(prefs.get::<String>(AI_PROVIDER).and_then(|name| Provider::named(&name))));
    // Ahead of the keys: one kept with no server named is for this address.
    if let Some(endpoint) = prefs.get::<String>(AI_ENDPOINT) {
        setup.apply(Change::Endpoint(endpoint));
    }
    if let Some(server) = prefs.get::<String>(AI_KEY_SERVER) {
        setup.apply(Change::KeyServer(server));
    }
    for provider in Provider::ALL {
        if let Some(model) = prefs.get::<String>(&ai_model(provider)) {
            setup.apply(Change::Model(provider, model));
        }
        setup.apply(Change::Key(provider, prefs.get(&ai_key(provider)).unwrap_or(false)));
    }
    setup.apply(Change::Language(prefs.get::<String>(AI_LANGUAGE).and_then(|code| Language::coded(&code))));
    read_styles(&mut setup, &prefs.get(AI_STYLES).unwrap_or_default());
    setup
}

/// Has `setup` take in the style guides `kept` by address, those of them that are text.
fn read_styles(setup: &mut Setup, kept: &BTreeMap<String, Value>) {
    for (address, guide) in kept {
        if let Some(guide) = guide.as_str() {
            setup.apply(Change::Style { address: address.clone(), guide: guide.to_owned() });
        }
    }
}

/// The calendar's choices `prefs` holds, each it lacks or can't read at its default.
fn calendar_choices(prefs: &Prefs) -> CalendarChoices {
    let defaults = CalendarChoices::DEFAULT;
    let hours = defaults.working_hours;
    CalendarChoices {
        week_start: prefs
            .get::<String>(WEEK_START)
            .and_then(|name| WeekStart::named(&name))
            .unwrap_or(defaults.week_start),
        weekends: prefs.get(WEEKENDS).unwrap_or(defaults.weekends),
        week_numbers: prefs.get(WEEK_NUMBERS).unwrap_or(defaults.week_numbers),
        busy_year: prefs.get(BUSY_YEAR).unwrap_or(defaults.busy_year),
        working_hours: WorkingHours::new(
            prefs.get(DAY_START_HOUR).unwrap_or(hours.start()),
            prefs.get(DAY_END_HOUR).unwrap_or(hours.end()),
        ),
        second_zone: prefs.get::<String>(SECOND_ZONE).filter(|zone| !zone.is_empty()).or(defaults.second_zone),
        declined: prefs.get(SHOW_DECLINED).unwrap_or(defaults.declined),
        dim_past: prefs.get(DIM_PAST).unwrap_or(defaults.dim_past),
        hour_height: prefs.get(HOUR_HEIGHT).map(HourHeight::nearest).unwrap_or(defaults.hour_height),
    }
}

enum Job {
    Keep(Preference),
    /// Write nothing more; say so on the channel once everything before has been written.
    Close(Sender<()>),
}

/// Writes the preferences the person changes, on a worker.
pub(crate) struct Preferences {
    /// Where changes go; `None` once closed, or when no worker started.
    jobs: Option<Sender<Job>>,
    /// Why the preferences couldn't be read, or written from some change on.
    failures: Receiver<String>,
}

impl Preferences {
    /// Reads `prefs`, then hands it to a worker that writes each change made from now on, waking
    /// the window through `wake` when one can't be.
    pub(crate) fn start(prefs: Prefs, wake: Wake) -> (Self, Kept) {
        let kept = Kept::read(&prefs);
        let (jobs, inbox) = mpsc::channel();
        let (failed, failures) = mpsc::channel();
        // Sending fails only once the window has gone, and with it anyone to tell.
        if let Some(why) = unread(&prefs) {
            failed.send(why).ok();
        }
        let mut writer = Writer { prefs, unwritten: BTreeMap::new(), failed: failed.clone(), wake };
        let jobs = match rune::task::serve("ore-prefs", inbox, move |job| writer.run(job)) {
            Ok(()) => Some(jobs),
            Err(err) => {
                failed.send(format!("Ore couldn’t start keeping your preferences: {err}.")).ok();
                None
            }
        };
        (Self { jobs, failures }, kept)
    }

    /// Writes `preference`, after those changed before it.
    pub(crate) fn keep(&mut self, preference: Preference) {
        if let Some(jobs) = &self.jobs {
            // Sending fails only once the worker has gone, which `failure` has said.
            jobs.send(Job::Keep(preference)).ok();
        }
    }

    /// Why the preferences couldn't be read, or keeping them started failing, if it wasn't told yet.
    pub(crate) fn failure(&mut self) -> Option<String> {
        self.failures.try_recv().ok()
    }

    /// Writes nothing more, waiting a moment for the changes not yet written.
    pub(crate) fn close(&mut self) {
        let Some(jobs) = self.jobs.take() else { return };
        let (done, written) = mpsc::channel();
        if jobs.send(Job::Close(done)).is_ok() {
            written.recv_timeout(CLOSE_WAIT).ok();
        }
    }
}

/// Why `prefs` holds nothing of what an earlier run kept, if that is so: `rune::prefs` opens a file
/// it can't read as an empty one, having put one that isn't JSON aside, beside where it was.
fn unread(prefs: &Prefs) -> Option<String> {
    let path = prefs.path()?;
    match fs::read(path) {
        Ok(_) => None,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            let mut aside = path.as_os_str().to_owned();
            aside.push(".bad");
            let aside = Path::new(&aside);
            let says =
                || format!("Ore couldn’t read your preferences and starts afresh. They are in {}.", aside.display());
            aside.exists().then(says)
        }
        Err(err) => Some(format!("Ore couldn’t read your preferences: {err}.")),
    }
}

/// The worker's side: the preferences, written to as changes come.
struct Writer {
    prefs: Prefs,
    /// What the file is still to hold, the newest under each key: what couldn't be written.
    unwritten: BTreeMap<String, Value>,
    failed: Sender<String>,
    wake: Wake,
}

impl Writer {
    fn run(&mut self, job: Job) -> ControlFlow<()> {
        match job {
            Job::Keep(preference) => {
                // A run of failures is told once.
                let failing = !self.unwritten.is_empty();
                if let Err(err) = self.keep(preference)
                    && !failing
                    && self.failed.send(format!("Ore couldn’t keep your preferences: {err}.")).is_ok()
                {
                    self.wake.wake();
                }
                ControlFlow::Continue(())
            }
            Job::Close(done) => {
                // The last chance of what couldn't be written, which the person was told of.
                self.write().ok();
                done.send(()).ok();
                ControlFlow::Break(())
            }
        }
    }

    fn keep(&mut self, preference: Preference) -> Result<(), PrefsError> {
        let entries = self.entries(preference).map_err(PrefsError::Serialize)?;
        self.unwritten.extend(entries);
        self.write()
    }

    /// Writes what isn't yet, up to the first that can't be.
    fn write(&mut self) -> Result<(), PrefsError> {
        while let Some(entry) = self.unwritten.first_entry() {
            self.prefs.set(entry.key(), entry.get())?;
            entry.remove();
        }
        Ok(())
    }

    /// What is kept under `key`, be it written yet or not.
    fn kept<T: FromPrefsValue>(&self, key: &str) -> Option<T> {
        self.unwritten.get(key).map_or_else(|| self.prefs.get(key), T::from_prefs_value)
    }

    /// What the file is to hold for `preference`, by its keys, each in a shape that reads back without
    /// Ore's types.
    fn entries(&self, preference: Preference) -> Result<BTreeMap<String, Value>, String> {
        let entries: Vec<Result<(String, Value), String>> = match preference {
            Preference::Sidebar(order, closed) => {
                let closed: Vec<u64> = closed.into_iter().map(|account| account.0).collect();
                vec![entry(SIDEBAR_ORDER, &order), entry(CLOSED_ACCOUNTS, &closed)]
            }
            Preference::Choice(Choice::Appearance(appearance)) => vec![entry(APPEARANCE, appearance.name())],
            Preference::Choice(Choice::Panes(panes)) => vec![entry(PANES, panes.name())],
            Preference::Choice(Choice::WindowTabs(on)) => vec![entry(USE_TABS, &on)],
            Preference::Choice(Choice::Renderer(renderer)) => vec![entry(RENDERER, renderer.name())],
            Preference::Choice(Choice::ListDensity(density)) => vec![entry(LIST_DENSITY, density.name())],
            Preference::Choice(Choice::RemoteContent(remote_content)) => {
                vec![entry(LOAD_REMOTE_CONTENT, &(remote_content == RemoteContent::Load))]
            }
            Preference::Choice(Choice::SenderLogos(on)) => vec![entry(SENDER_LOGOS, &on)],
            Preference::Choice(Choice::GroupConversations(on)) => vec![entry(GROUP_CONVERSATIONS, &on)],
            Preference::Choice(Choice::InboxTabs(tabs)) => vec![entry(INBOX_TABS, &tabs.names())],
            Preference::Choice(Choice::ConversationView(view)) => vec![entry(CONVERSATION_VIEW, view.name())],
            Preference::Choice(Choice::ChatOrder(order)) => vec![entry(CHAT_NEWEST_FIRST, &order.is_newest_first())],
            Preference::Choice(Choice::NewerMail(reveal)) => vec![entry(NEWER_MAIL, reveal.name())],
            Preference::Choice(Choice::UndoSend(hold)) => vec![entry(UNDO_SEND_SECONDS, &hold.as_secs())],
            Preference::Choice(Choice::UnreadBadge(on)) => vec![entry(UNREAD_BADGE, &on)],
            Preference::Choice(Choice::NotifyNewMail(notify)) => vec![entry(NOTIFY_NEW_MAIL, notify.name())],
            Preference::Choice(Choice::EventAlerts(on)) => vec![entry(EVENT_ALERTS, &on)],
            Preference::Choice(Choice::SingleKeys(on)) => vec![entry(SINGLE_KEYS, &on)],
            Preference::Keymap(keymap) => vec![entry(KEYMAP, &keymap.written())],
            Preference::TextScale(scale) => vec![entry(TEXT_SCALE, &scale.percent())],
            Preference::CalendarView(kind) => vec![entry(CALENDAR_VIEW, kind.name())],
            Preference::Calendar(CalendarChoice::WeekStart(start)) => vec![entry(WEEK_START, start.name())],
            Preference::Calendar(CalendarChoice::Weekends(on)) => vec![entry(WEEKENDS, &on)],
            Preference::Calendar(CalendarChoice::BusyYear(on)) => vec![entry(BUSY_YEAR, &on)],
            Preference::Calendar(CalendarChoice::WeekNumbers(on)) => vec![entry(WEEK_NUMBERS, &on)],
            Preference::Calendar(CalendarChoice::WorkingHours(hours)) => {
                vec![entry(DAY_START_HOUR, &hours.start()), entry(DAY_END_HOUR, &hours.end())]
            }
            Preference::Calendar(CalendarChoice::SecondZone(zone)) => {
                vec![entry(SECOND_ZONE, zone.as_deref().unwrap_or_default())]
            }
            Preference::Calendar(CalendarChoice::Declined(on)) => vec![entry(SHOW_DECLINED, &on)],
            Preference::Calendar(CalendarChoice::DimPast(on)) => vec![entry(DIM_PAST, &on)],
            Preference::Calendar(CalendarChoice::HourHeight(height)) => vec![entry(HOUR_HEIGHT, &height.whole())],
            Preference::Layout(layout) => {
                let frame = layout.frame.map(|frame| entry(WINDOW_FRAME, &frame));
                let sidebar =
                    [entry(SIDEBAR_WIDTH, &layout.sidebar_width), entry(SIDEBAR_SHOWN, &layout.sidebar_shown)];
                frame.into_iter().chain(sidebar).collect()
            }
            Preference::Workspace(tabs) => vec![entry(TABS, &tabs)],
            Preference::Alerts(alerts) => vec![entry(ALERTS, &alerts)],
            Preference::Ai(Change::Provider(provider)) => vec![entry(AI_PROVIDER, provider.map_or("", Provider::name))],
            Preference::Ai(Change::Model(provider, model)) => vec![entry(&ai_model(provider), &model)],
            Preference::Ai(Change::Key(provider, kept)) => vec![entry(&ai_key(provider), &kept)],
            Preference::Ai(Change::Endpoint(endpoint)) => vec![entry(AI_ENDPOINT, &endpoint)],
            Preference::Ai(Change::KeyServer(server)) => vec![entry(AI_KEY_SERVER, &server)],
            Preference::Ai(Change::Language(language)) => vec![entry(AI_LANGUAGE, language.map_or("", Language::code))],
            Preference::Ai(style @ Change::Style { .. }) => {
                // The guides are kept together, so those kept so far take the change in as the
                // setup itself does, beside what was none.
                let mut kept: BTreeMap<String, Value> = self.kept(AI_STYLES).unwrap_or_default();
                let mut setup = Setup::default();
                read_styles(&mut setup, &kept);
                setup.apply(style);
                kept.retain(|_, guide| guide.as_str().is_none());
                let guides = setup.styles().iter().map(|(address, guide)| (address.clone(), guide.as_str().into()));
                kept.extend(guides);
                vec![entry(AI_STYLES, &kept)]
            }
        };
        entries.into_iter().collect()
    }
}

fn entry(key: &str, value: &(impl ToPrefsValue + ?Sized)) -> Result<(String, Value), String> {
    Ok((key.to_owned(), value.to_prefs_value()?))
}

pub(crate) mod record;

#[cfg(test)]
mod tests;
