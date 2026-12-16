//! The person's preferences, kept between launches by `rune::prefs`: `prefs.json` in Ore's config
//! folder. They are read once, as Ore starts and before its first frame, which shows them; the
//! file holds a few lines. Each change is written on a worker of its own, in the order made, so a
//! slow disk never holds up a frame, and quitting waits for the last of them, as for the mail.

use std::collections::BTreeMap;
use std::ops::ControlFlow;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use ore_ai::{Change, Language, Provider, Setup};
use ore_core::chat::{ChatOrder, ConversationView};
use ore_core::document::RemoteContent;
use ore_core::new_mail::Notify;
use ore_core::{AccountId, Tabs};
use ore_feature_calendar::{CalendarChoice, CalendarChoices, CustomDays, HourHeight, Kind, WeekStart, WorkingHours};
use ore_feature_settings::{Appearance, Choice, Choices, UNDO_SEND_CHOICES};
use ore_feature_sidebar::{Arrangement, Mailboxes, Space};
use ore_ui::prose::TextScale;
use rune::prefs::{Prefs, PrefsError};

use super::layout::Layout;
use super::recents::Recents;
use super::wake::Wake;
use super::workspace::KeptWorkspace;

/// The longest quitting waits for the preferences still to be written.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

/// Where each preference is kept in the file. Never changed: a file an earlier Ore wrote reads by
/// them.
const SIDEBAR_ORDER: &str = "sidebar.order";
/// The accounts whose mailboxes the person closed in the sidebar, and those they opened.
const CLOSED_ACCOUNTS: &str = "sidebar.closed-accounts";
const OPEN_ACCOUNTS: &str = "sidebar.open-accounts";
/// The account whose mail alone the sidebar lists; nothing while it lists every one's.
const SIDEBAR_SPACE: &str = "sidebar.space";
/// The conversations read last, by a message of each.
const RECENTS: &str = "sidebar.recents";
const APPEARANCE: &str = "appearance";
const LOAD_REMOTE_CONTENT: &str = "reading.load-remote-content";
const TEXT_SCALE: &str = "reading.text-scale-percent";
const SENDER_LOGOS: &str = "reading.sender-logos";
const GROUP_CONVERSATIONS: &str = "reading.group-conversations";
/// "thread" or "chat".
const CONVERSATION_VIEW: &str = "reading.conversation-view";
const CHAT_NEWEST_FIRST: &str = "reading.chat-newest-first";
/// The categories with tabs over the Inbox beside Primary, by their names.
const INBOX_TABS: &str = "inbox.tabs";
const UNDO_SEND_SECONDS: &str = "sending.undo-send-seconds";
const UNREAD_BADGE: &str = "app-icon.unread-count";
/// "off", "primary" or "all"; an earlier Ore kept whether it told of new mail at all.
const NOTIFY_NEW_MAIL: &str = "notifications.new-mail";
const EVENT_ALERTS: &str = "notifications.event-alerts";
const SINGLE_KEYS: &str = "shortcuts.single-keys";
/// The window's tabs and their panes, as `workspace::KeptWorkspace` writes them.
const TABS: &str = "window.tabs";
const CALENDAR_VIEW: &str = "calendar.view";
const WEEK_START: &str = "calendar.week-start";
const WEEKENDS: &str = "calendar.weekends";
const CUSTOM_DAYS: &str = "calendar.custom-days";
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
    Sidebar(Vec<&'static str>, Vec<(AccountId, Mailboxes)>, Space),
    /// The conversations they read last, as the window closed.
    Recents(Recents),
    /// One of their choices in Settings.
    Choice(Choice),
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
    /// How they set up the assistant.
    Ai(Change),
}

impl Preference {
    pub(crate) fn sidebar(arrangement: &Arrangement) -> Self {
        Self::Sidebar(arrangement.order(), arrangement.turned().collect(), arrangement.space())
    }
}

/// What the preferences held as Ore started.
pub(crate) struct Kept {
    pub(crate) arrangement: Arrangement,
    pub(crate) recents: Recents,
    pub(crate) choices: Choices,
    pub(crate) text_scale: TextScale,
    pub(crate) workspace: KeptWorkspace,
    pub(crate) calendar_view: Kind,
    pub(crate) calendar_choices: CalendarChoices,
    pub(crate) layout: Layout,
    pub(crate) ai: Setup,
}

impl Kept {
    /// What `prefs` holds, each preference it lacks or can't read at its default.
    fn read(prefs: &Prefs) -> Self {
        let order: Vec<String> = prefs.get(SIDEBAR_ORDER).unwrap_or_default();
        let turned = [(CLOSED_ACCOUNTS, Mailboxes::Closed), (OPEN_ACCOUNTS, Mailboxes::Open)];
        let turned = turned.into_iter().flat_map(|(key, stand)| {
            let accounts: Vec<u64> = prefs.get(key).unwrap_or_default();
            accounts.into_iter().map(move |account| (AccountId(account), stand))
        });
        let space = prefs.get::<u64>(SIDEBAR_SPACE).map_or(Space::All, |account| Space::Account(AccountId(account)));
        let defaults = Choices::DEFAULT;
        let appearance = prefs.get::<String>(APPEARANCE).and_then(|name| Appearance::named(&name));
        let remote_content = prefs
            .get::<bool>(LOAD_REMOTE_CONTENT)
            .map(|load| if load { RemoteContent::Load } else { RemoteContent::Ask });
        let conversation_view = prefs.get::<String>(CONVERSATION_VIEW).and_then(|name| ConversationView::named(&name));
        let chat_order = prefs.get::<bool>(CHAT_NEWEST_FIRST).map(ChatOrder::newest_first);
        let undo_send = prefs
            .get::<u64>(UNDO_SEND_SECONDS)
            .map(Duration::from_secs)
            .filter(|hold| UNDO_SEND_CHOICES.contains(hold));
        Self {
            arrangement: Arrangement::restore(&order, turned, space),
            recents: Recents::kept(prefs.get(RECENTS).unwrap_or_default()),
            choices: Choices {
                appearance: appearance.unwrap_or(defaults.appearance),
                remote_content: remote_content.unwrap_or(defaults.remote_content),
                sender_logos: prefs.get(SENDER_LOGOS).unwrap_or(defaults.sender_logos),
                group_conversations: prefs.get(GROUP_CONVERSATIONS).unwrap_or(defaults.group_conversations),
                inbox_tabs: prefs
                    .get::<Vec<String>>(INBOX_TABS)
                    .map_or(defaults.inbox_tabs, |names| Tabs::named(&names)),
                conversation_view: conversation_view.unwrap_or(defaults.conversation_view),
                chat_order: chat_order.unwrap_or(defaults.chat_order),
                undo_send: undo_send.unwrap_or(defaults.undo_send),
                unread_badge: prefs.get(UNREAD_BADGE).unwrap_or(defaults.unread_badge),
                notify_new_mail: notify_new_mail(prefs).unwrap_or(defaults.notify_new_mail),
                event_alerts: prefs.get(EVENT_ALERTS).unwrap_or(defaults.event_alerts),
                single_keys: prefs.get(SINGLE_KEYS).unwrap_or(defaults.single_keys),
            },
            text_scale: prefs.get(TEXT_SCALE).map(TextScale::nearest).unwrap_or_default(),
            workspace: prefs.get(TABS).unwrap_or_default(),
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
    for provider in Provider::ALL {
        if let Some(model) = prefs.get::<String>(&ai_model(provider)) {
            setup.apply(Change::Model(provider, model));
        }
        setup.apply(Change::Key(provider, prefs.get(&ai_key(provider)).unwrap_or(false)));
    }
    if let Some(endpoint) = prefs.get::<String>(AI_ENDPOINT) {
        setup.apply(Change::Endpoint(endpoint));
    }
    setup.apply(Change::Language(prefs.get::<String>(AI_LANGUAGE).and_then(|code| Language::coded(&code))));
    for (address, guide) in prefs.get::<BTreeMap<String, String>>(AI_STYLES).unwrap_or_default() {
        setup.apply(Change::Style { address, guide });
    }
    setup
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
        custom_days: prefs
            .get::<String>(CUSTOM_DAYS)
            .and_then(|name| CustomDays::named(&name))
            .unwrap_or(defaults.custom_days),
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
    /// Why writing started failing, each time it starts.
    failures: Receiver<String>,
    /// Why no worker started, until it is told.
    unstarted: Option<String>,
}

impl Preferences {
    /// Reads `prefs`, then hands it to a worker that writes each change made from now on, waking
    /// the window through `wake` when one can't be.
    pub(crate) fn start(prefs: Prefs, wake: Wake) -> (Self, Kept) {
        let kept = Kept::read(&prefs);
        let (jobs, inbox) = mpsc::channel();
        let (failed, failures) = mpsc::channel();
        let mut writer = Writer { prefs, failing: false, failed, wake };
        let (jobs, unstarted) = match rune::task::serve("ore-prefs", inbox, move |job| writer.run(job)) {
            Ok(()) => (Some(jobs), None),
            Err(err) => (None, Some(format!("Ore couldn’t start keeping your preferences: {err}."))),
        };
        (Self { jobs, failures, unstarted }, kept)
    }

    /// Writes `preference`, after those changed before it.
    pub(crate) fn keep(&mut self, preference: Preference) {
        if let Some(jobs) = &self.jobs {
            // Sending fails only once the worker has gone, which `failure` has said.
            jobs.send(Job::Keep(preference)).ok();
        }
    }

    /// Why keeping the preferences started failing since the last look, if it did.
    pub(crate) fn failure(&mut self) -> Option<String> {
        self.unstarted.take().or_else(|| self.failures.try_iter().last())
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

/// The worker's side: the preferences, written to as changes come.
struct Writer {
    prefs: Prefs,
    /// Whether the last write failed, so a run of failures is told once.
    failing: bool,
    failed: Sender<String>,
    wake: Wake,
}

impl Writer {
    fn run(&mut self, job: Job) -> ControlFlow<()> {
        match job {
            Job::Keep(preference) => {
                match self.write(preference) {
                    Ok(()) => self.failing = false,
                    Err(err) if !self.failing => {
                        self.failing = true;
                        // Sending fails only once the window has gone, and with it anyone to tell.
                        if self.failed.send(format!("Ore couldn’t keep your preferences: {err}.")).is_ok() {
                            self.wake.wake();
                        }
                    }
                    Err(_) => {}
                }
                ControlFlow::Continue(())
            }
            Job::Close(done) => {
                done.send(()).ok();
                ControlFlow::Break(())
            }
        }
    }

    /// Writes `preference` under its keys, each in a shape that reads back without Ore's types.
    fn write(&mut self, preference: Preference) -> Result<(), PrefsError> {
        let prefs = &mut self.prefs;
        match preference {
            Preference::Sidebar(order, turned, space) => {
                let stands = |as_: Mailboxes| -> Vec<u64> {
                    turned.iter().filter(|(_, stand)| *stand == as_).map(|(account, _)| account.0).collect()
                };
                let account = match space {
                    Space::All => None,
                    Space::Account(account) => Some(account.0),
                };
                prefs
                    .set(SIDEBAR_ORDER, &order)
                    .and_then(|()| prefs.set(CLOSED_ACCOUNTS, &stands(Mailboxes::Closed)))
                    .and_then(|()| prefs.set(OPEN_ACCOUNTS, &stands(Mailboxes::Open)))
                    .and_then(|()| prefs.set(SIDEBAR_SPACE, &account))
            }
            Preference::Recents(recents) => prefs.set(RECENTS, &recents.to_keep()),
            Preference::Choice(Choice::Appearance(appearance)) => prefs.set(APPEARANCE, appearance.name()),
            Preference::Choice(Choice::RemoteContent(remote_content)) => {
                prefs.set(LOAD_REMOTE_CONTENT, &(remote_content == RemoteContent::Load))
            }
            Preference::Choice(Choice::SenderLogos(on)) => prefs.set(SENDER_LOGOS, &on),
            Preference::Choice(Choice::GroupConversations(on)) => prefs.set(GROUP_CONVERSATIONS, &on),
            Preference::Choice(Choice::InboxTabs(tabs)) => prefs.set(INBOX_TABS, &tabs.names()),
            Preference::Choice(Choice::ConversationView(view)) => prefs.set(CONVERSATION_VIEW, view.name()),
            Preference::Choice(Choice::ChatOrder(order)) => prefs.set(CHAT_NEWEST_FIRST, &order.is_newest_first()),
            Preference::Choice(Choice::UndoSend(hold)) => prefs.set(UNDO_SEND_SECONDS, &hold.as_secs()),
            Preference::Choice(Choice::UnreadBadge(on)) => prefs.set(UNREAD_BADGE, &on),
            Preference::Choice(Choice::NotifyNewMail(notify)) => prefs.set(NOTIFY_NEW_MAIL, notify.name()),
            Preference::Choice(Choice::EventAlerts(on)) => prefs.set(EVENT_ALERTS, &on),
            Preference::Choice(Choice::SingleKeys(on)) => prefs.set(SINGLE_KEYS, &on),
            Preference::TextScale(scale) => prefs.set(TEXT_SCALE, &scale.percent()),
            Preference::CalendarView(kind) => prefs.set(CALENDAR_VIEW, kind.name()),
            Preference::Calendar(CalendarChoice::WeekStart(start)) => prefs.set(WEEK_START, start.name()),
            Preference::Calendar(CalendarChoice::Weekends(on)) => prefs.set(WEEKENDS, &on),
            Preference::Calendar(CalendarChoice::CustomDays(days)) => prefs.set(CUSTOM_DAYS, days.name()),
            Preference::Calendar(CalendarChoice::BusyYear(on)) => prefs.set(BUSY_YEAR, &on),
            Preference::Calendar(CalendarChoice::WeekNumbers(on)) => prefs.set(WEEK_NUMBERS, &on),
            Preference::Calendar(CalendarChoice::WorkingHours(hours)) => {
                prefs.set(DAY_START_HOUR, &hours.start()).and_then(|()| prefs.set(DAY_END_HOUR, &hours.end()))
            }
            Preference::Calendar(CalendarChoice::SecondZone(zone)) => {
                prefs.set(SECOND_ZONE, zone.as_deref().unwrap_or_default())
            }
            Preference::Calendar(CalendarChoice::Declined(on)) => prefs.set(SHOW_DECLINED, &on),
            Preference::Calendar(CalendarChoice::DimPast(on)) => prefs.set(DIM_PAST, &on),
            Preference::Calendar(CalendarChoice::HourHeight(height)) => prefs.set(HOUR_HEIGHT, &height.whole()),
            Preference::Layout(layout) => layout
                .frame
                .map_or(Ok(()), |frame| prefs.set(WINDOW_FRAME, &frame))
                .and_then(|()| prefs.set(SIDEBAR_WIDTH, &layout.sidebar_width))
                .and_then(|()| prefs.set(SIDEBAR_SHOWN, &layout.sidebar_shown)),
            Preference::Workspace(tabs) => prefs.set(TABS, &tabs),
            Preference::Ai(Change::Provider(provider)) => prefs.set(AI_PROVIDER, provider.map_or("", Provider::name)),
            Preference::Ai(Change::Model(provider, model)) => prefs.set(&ai_model(provider), &model),
            Preference::Ai(Change::Key(provider, kept)) => prefs.set(&ai_key(provider), &kept),
            Preference::Ai(Change::Endpoint(endpoint)) => prefs.set(AI_ENDPOINT, &endpoint),
            Preference::Ai(Change::Language(language)) => prefs.set(AI_LANGUAGE, language.map_or("", Language::code)),
            Preference::Ai(style @ Change::Style { .. }) => {
                // The guides are kept together, so those kept so far take the change in as the
                // setup itself does.
                let mut kept = Setup::default();
                for (address, guide) in prefs.get::<BTreeMap<String, String>>(AI_STYLES).unwrap_or_default() {
                    kept.apply(Change::Style { address, guide });
                }
                kept.apply(style);
                prefs.set(AI_STYLES, kept.styles())
            }
        }
    }
}

#[cfg(test)]
mod tests;
