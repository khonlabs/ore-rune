//! The person's preferences, kept between launches by `rune::prefs`: `prefs.json` in Ore's config
//! folder. They are read once, as Ore starts and before its first frame, which shows them; the
//! file holds a few lines. Each change is written on a worker of its own, in the order made, so a
//! slow disk never holds up a frame, and quitting waits for the last of them, as for the mail.

use std::ops::ControlFlow;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use ore_core::AccountId;
use ore_core::document::RemoteContent;
use ore_feature_settings::{Appearance, Choice, Choices, UNDO_SEND_CHOICES};
use ore_feature_sidebar::Arrangement;
use ore_ui::prose::TextScale;
use rune::prefs::{Prefs, PrefsError};

use super::wake::Wake;

/// The longest quitting waits for the preferences still to be written.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

/// Where each preference is kept in the file. Never changed: a file an earlier Ore wrote reads by
/// them.
const SIDEBAR_ORDER: &str = "sidebar.order";
const CLOSED_ACCOUNTS: &str = "sidebar.closed-accounts";
const APPEARANCE: &str = "appearance";
const LOAD_REMOTE_CONTENT: &str = "reading.load-remote-content";
const TEXT_SCALE: &str = "reading.text-scale-percent";
const SENDER_LOGOS: &str = "reading.sender-logos";
const UNDO_SEND_SECONDS: &str = "sending.undo-send-seconds";
const UNREAD_BADGE: &str = "app-icon.unread-count";
const NOTIFY_NEW_MAIL: &str = "notifications.new-mail";
const SINGLE_KEYS: &str = "shortcuts.single-keys";

/// A preference the person changed.
pub(crate) enum Preference {
    /// How they arranged the sidebar.
    Sidebar(Vec<&'static str>, Vec<AccountId>),
    /// One of their choices in Settings.
    Choice(Choice),
    /// How large they read what messages say.
    TextScale(TextScale),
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
    pub(crate) text_scale: TextScale,
}

impl Kept {
    /// What `prefs` holds, each preference it lacks or can't read at its default.
    fn read(prefs: &Prefs) -> Self {
        let order: Vec<String> = prefs.get(SIDEBAR_ORDER).unwrap_or_default();
        let closed: Vec<u64> = prefs.get(CLOSED_ACCOUNTS).unwrap_or_default();
        let defaults = Choices::DEFAULT;
        let appearance = prefs.get::<String>(APPEARANCE).and_then(|name| Appearance::named(&name));
        let remote_content = prefs
            .get::<bool>(LOAD_REMOTE_CONTENT)
            .map(|load| if load { RemoteContent::Load } else { RemoteContent::Ask });
        let undo_send = prefs
            .get::<u64>(UNDO_SEND_SECONDS)
            .map(Duration::from_secs)
            .filter(|hold| UNDO_SEND_CHOICES.contains(hold));
        Self {
            arrangement: Arrangement::restore(&order, closed.into_iter().map(AccountId)),
            choices: Choices {
                appearance: appearance.unwrap_or(defaults.appearance),
                remote_content: remote_content.unwrap_or(defaults.remote_content),
                sender_logos: prefs.get(SENDER_LOGOS).unwrap_or(defaults.sender_logos),
                undo_send: undo_send.unwrap_or(defaults.undo_send),
                unread_badge: prefs.get(UNREAD_BADGE).unwrap_or(defaults.unread_badge),
                notify_new_mail: prefs.get(NOTIFY_NEW_MAIL).unwrap_or(defaults.notify_new_mail),
                single_keys: prefs.get(SINGLE_KEYS).unwrap_or(defaults.single_keys),
            },
            text_scale: prefs.get(TEXT_SCALE).map(TextScale::nearest).unwrap_or_default(),
        }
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
            Preference::Sidebar(order, closed) => {
                let closed: Vec<u64> = closed.into_iter().map(|account| account.0).collect();
                prefs.set(SIDEBAR_ORDER, &order).and_then(|()| prefs.set(CLOSED_ACCOUNTS, &closed))
            }
            Preference::Choice(Choice::Appearance(appearance)) => prefs.set(APPEARANCE, appearance.name()),
            Preference::Choice(Choice::RemoteContent(remote_content)) => {
                prefs.set(LOAD_REMOTE_CONTENT, &(remote_content == RemoteContent::Load))
            }
            Preference::Choice(Choice::SenderLogos(on)) => prefs.set(SENDER_LOGOS, &on),
            Preference::Choice(Choice::UndoSend(hold)) => prefs.set(UNDO_SEND_SECONDS, &hold.as_secs()),
            Preference::Choice(Choice::UnreadBadge(on)) => prefs.set(UNREAD_BADGE, &on),
            Preference::Choice(Choice::NotifyNewMail(on)) => prefs.set(NOTIFY_NEW_MAIL, &on),
            Preference::Choice(Choice::SingleKeys(on)) => prefs.set(SINGLE_KEYS, &on),
            Preference::TextScale(scale) => prefs.set(TEXT_SCALE, &scale.percent()),
        }
    }
}

#[cfg(test)]
mod tests;
