//! Keeping this copy of Ore current, for Settings › General › Updates, the button at the foot of
//! the sidebar and Ore's menu. Asking the release feed, downloading the newer Ore and putting it in
//! place each take a while, so they happen on a worker of their own ([`Software`]): Khon Labs'
//! updater ([`ore_update::Updater`]) on a Mac running Ore's app, a PC running the Ore its installer
//! put in place or Linux running Ore's AppImage; nowhere else, where the row, the button and the
//! menu item are left out.
//! Ore looks on its own a while after its window first polls, then hourly, and sooner while the
//! person has the row in front of them ([`Schedule`]); it downloads a newer Ore unasked, and puts it
//! in place as it quits, or at once with Restart to Update, after which it opens
//! ([`Software::reopen`]); one that won't go in then is told over the window.

use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use ore_core::document::Href;
use ore_feature_settings::{Newer, Page, Updates, UpdatesEffect, UpdatesEvent, UpdatesOffer};
use ore_ui::format;
use rune::{Tx, WakeKey};

use super::wake::Wake;
use super::{App, Notice, Notices};

/// This copy's version, as its app says it: the workspace's.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How long after the window first polls Ore first looks: never in the way of the first frames.
const FIRST_LOOK: SignedDuration = SignedDuration::from_secs(10);

/// How long Ore waits between looks after that: a release reaches a copy left open within the hour.
const INTERVAL: SignedDuration = SignedDuration::from_hours(1);

/// The oldest look the row in Settings goes on showing: opened on a look older than this, it looks
/// again, so the person who comes to see whether a newer Ore is out isn't told of an old answer.
const FRESH: SignedDuration = SignedDuration::from_mins(5);

/// The wake for the next look.
const UPDATE_DUE: WakeKey = WakeKey::new(9);

/// The longest quitting waits for a downloaded update to go in.
const INSTALL_WAIT: Duration = Duration::from_secs(20);

/// What looks for, downloads and puts in place a newer Ore. Each blocks: it runs on a worker.
pub(crate) trait Software: Send + Sync + 'static {
    /// The newer Ore the feed offers; none when this copy is the latest.
    fn latest(&self) -> Result<Option<Newer>, String>;
    /// Downloads Ore `version`, as last offered, and checks it.
    fn stage(&self, version: &str) -> Result<(), String>;
    /// Puts the update downloaded in this copy's place.
    fn install(&self) -> Result<(), String>;
    /// Opens the update put in place once Ore has quit, as `tx` is told to: Rune starts Ore again
    /// ([`rune::Tx::relaunch`]), unless Ore runs from where Rune can't start it again itself.
    fn reopen(&self, tx: &mut Tx) -> Result<(), String> {
        tx.relaunch();
        Ok(())
    }
}

/// A release feed for the scenes and tests: a newer Ore is out, downloads and goes in.
pub(crate) struct DemoSoftware;

impl Software for DemoSoftware {
    fn latest(&self) -> Result<Option<Newer>, String> {
        let page = Href::parse("https://updates.khonlabs.com/ore/").ok_or("no page")?;
        Ok(Some(Newer { version: next_minor(VERSION), page, held: None }))
    }

    fn stage(&self, _: &str) -> Result<(), String> {
        Ok(())
    }

    fn install(&self) -> Result<(), String> {
        Ok(())
    }
}

/// The version after `version` in its minor part, as the demo's newer Ore: `0.2.0` after `0.1.3`.
fn next_minor(version: &str) -> String {
    let mut parts = version.split('.').map(|part| part.parse::<u32>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    format!("{major}.{}.0", minor + 1)
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
impl Software for ore_update::Updater {
    fn latest(&self) -> Result<Option<Newer>, String> {
        let Some(newer) = ore_update::Updater::latest(self)? else { return Ok(None) };
        let page = Href::parse(&newer.page).ok_or("the release feed’s download page isn’t a link Ore opens")?;
        Ok(Some(Newer { version: newer.version, page, held: newer.held }))
    }

    fn stage(&self, version: &str) -> Result<(), String> {
        ore_update::Updater::stage(self, version)
    }

    fn install(&self) -> Result<(), String> {
        ore_update::Updater::install(self)
    }

    /// An AppImage runs Ore from a mount of its own, which goes with this Ore: Rune would start
    /// the old Ore's program again from there. The AppImage opens once Ore has gone instead.
    #[cfg(target_os = "linux")]
    fn reopen(&self, tx: &mut Tx) -> Result<(), String> {
        ore_update::Updater::reopen(self)?;
        tx.quit();
        Ok(())
    }
}

/// Khon Labs' updater for this copy; `None` when it doesn't run from Ore's app (on Windows, the
/// program Ore's installer put in place; on Linux, Ore's AppImage), or has no folder to download
/// into.
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub(crate) fn khon_labs() -> Option<Arc<dyn Software>> {
    /// The release feed every copy of Ore reads.
    const FEED: &str = "https://updates.khonlabs.com/ore/release.json";
    /// Khon Labs' Apple Developer team, whose Developer ID signs every release for a Mac.
    const TEAM: &str = "67MBMKNV87";
    let staging = rune::dirs::AppDirs::new(super::APP_ID)?.cache().join("Updates");
    let source =
        ore_update::Source { feed: FEED.to_owned(), bundle_id: super::APP_ID.to_owned(), team: TEAM.to_owned() };
    let updater = ore_update::Updater::for_this_copy(Arc::new(ore_net::Web::new()), source, VERSION, staging)?;
    Some(Arc::new(updater))
}

/// When Ore next looks at the release feed on its own: [`FIRST_LOOK`] after its window first polls,
/// then [`INTERVAL`] after the last look, or [`FRESH`] after it while the person has the row in
/// Settings in front of them. Kept by the wall clock, not the window's, which stops while the
/// computer sleeps: by the window's, a Mac asleep overnight would put each look off by the night;
/// by the wall clock, a look that came due meanwhile goes out at the first poll once the computer
/// wakes or the person comes back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Schedule {
    /// The window hasn't polled yet.
    #[default]
    Unstarted,
    /// Waiting for `wait`, since then.
    Waiting(Wait, Timestamp),
}

/// Which wait Ore is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    /// For the first look, since the window first polled.
    First,
    /// For the next, since Ore last looked or a look last came due.
    Next,
}

impl Schedule {
    /// When the next look is due, at `at`, with the row in front of the person or not (`watched`).
    /// The first time it is asked, the wait for the first look starts.
    fn due(&mut self, at: Timestamp, watched: bool) -> Timestamp {
        let (wait, since) = match *self {
            Self::Unstarted => (Wait::First, at),
            // A clock set back waits from where it reads now, not for the time it read before.
            Self::Waiting(wait, since) => (wait, since.min(at)),
        };
        *self = Self::Waiting(wait, since);
        since
            + match wait {
                Wait::First => FIRST_LOOK,
                Wait::Next if watched => FRESH,
                Wait::Next => INTERVAL,
            }
    }

    /// A look went out at `at`, or came due with one on its way or a newer Ore already downloaded:
    /// the next waits from then.
    fn restart(&mut self, at: Timestamp) {
        *self = Self::Waiting(Wait::Next, at);
    }
}

/// Work for the worker.
enum Job {
    Look,
    Stage(String),
    Install,
}

/// What it did.
enum Answer {
    Found(Result<Option<Newer>, String>),
    Staged(Result<(), String>),
    Installed(Result<(), String>),
}

impl Answer {
    fn event(self) -> UpdatesEvent {
        match self {
            Self::Found(found) => UpdatesEvent::Found(found),
            Self::Staged(staged) => UpdatesEvent::Staged(staged),
            Self::Installed(installed) => UpdatesEvent::Installed(installed),
        }
    }
}

/// What a step leaves the window to do, once the worker has its job.
enum Left {
    Nothing,
    /// Quit and open the update put in place.
    Relaunch,
    /// Tell the person this, over the window.
    Tell(String),
}

/// This copy's updates, kept moving: the record Settings shows, the worker that does the work,
/// and when to look next.
pub(crate) struct Updating {
    record: Updates,
    /// What does the work, for what is left to the window: opening the update put in place.
    software: Arc<dyn Software>,
    jobs: Sender<Job>,
    answers: Receiver<Answer>,
    /// How many jobs the worker has yet to answer.
    working: usize,
    /// When to look next.
    schedule: Schedule,
}

impl Updating {
    /// Keeps this copy current through `software`, on a worker of its own; `None` when that can't
    /// start, and the row is left out.
    pub(crate) fn start(software: Arc<dyn Software>, wake: Wake) -> Option<Self> {
        let (jobs, inbox) = mpsc::channel();
        let (answering, answers) = mpsc::channel();
        let worker = Arc::clone(&software);
        rune::task::serve("ore-updates", inbox, move |job| {
            let answer = match job {
                Job::Look => Answer::Found(worker.latest()),
                Job::Stage(version) => Answer::Staged(worker.stage(&version)),
                Job::Install => Answer::Installed(worker.install()),
            };
            // Sending fails only once the window has gone, and with it anyone to tell.
            match answering.send(answer) {
                Ok(()) => {
                    wake.wake();
                    ControlFlow::Continue(())
                }
                Err(_) => ControlFlow::Break(()),
            }
        })
        .ok()?;
        Some(Self { record: Updates::new(VERSION), software, jobs, answers, working: 0, schedule: Schedule::default() })
    }

    pub(crate) fn record(&self) -> &Updates {
        &self.record
    }

    /// Whether every job asked of the worker has been answered.
    pub(crate) fn is_settled(&self) -> bool {
        self.working == 0
    }

    /// Takes in `event` and sets the worker to what it calls for, giving back what is left for the
    /// window.
    fn step(&mut self, event: UpdatesEvent) -> Left {
        let job = match self.record.step(event) {
            // Waiting is quitting's alone ([`quit`](Self::quit)).
            UpdatesEffect::None | UpdatesEffect::AwaitInstall => return Left::Nothing,
            UpdatesEffect::Relaunch => return Left::Relaunch,
            UpdatesEffect::Tell(words) => return Left::Tell(words),
            UpdatesEffect::Look => Job::Look,
            UpdatesEffect::Download(version) => Job::Stage(version),
            UpdatesEffect::Install { .. } => Job::Install,
        };
        // The worker goes only with the window.
        if self.jobs.send(job).is_ok() {
            self.working += 1;
        }
        Left::Nothing
    }

    /// Looks for a newer Ore at `at`, for `event`: the person's Check Now, or the time come to look.
    /// Either way the next look Ore makes on its own waits from `at`. True when where the updates
    /// stand changed.
    fn look(&mut self, event: UpdatesEvent, at: Timestamp) -> bool {
        self.schedule.restart(at);
        let before = self.record.clone();
        // A look leaves the window nothing to do: only an install does.
        self.step(event);
        self.record != before
    }

    /// Takes in what the worker answered and looks when it is time, at `at` on the wall clock and
    /// `now` on the window's, sooner while the person has the row in front of them (`watched`); an
    /// update put in place on Restart quits Ore and opens it, and one that wouldn't go in is told
    /// in `notices`. True when where the updates stand changed.
    fn poll(&mut self, now: f64, at: Timestamp, watched: bool, tx: &mut Tx, notices: &mut Notices) -> bool {
        let mut changed = false;
        while let Ok(answer) = self.answers.try_recv() {
            self.working -= 1;
            match self.step(answer.event()) {
                Left::Nothing => {}
                Left::Relaunch => {
                    if let Err(why) = self.software.reopen(tx) {
                        notices.say(Notice::Problem(why));
                    }
                }
                Left::Tell(words) => notices.say(Notice::Problem(words)),
            }
            changed = true;
        }
        let mut due = self.schedule.due(at, watched);
        if at >= due {
            changed |= self.look(UpdatesEvent::Due, at);
            due = self.schedule.due(at, watched);
        }
        tx.wake_at_key(UPDATE_DUE, now + at.duration_until(due).as_secs_f64().max(0.0));
        changed
    }

    /// Ore is quitting: an update downloaded goes in now, or the one Restart to Update is putting
    /// in place finishes, and Ore waits for it, up to [`INSTALL_WAIT`], so the next launch opens it.
    fn quit(&mut self) {
        match self.record.step(UpdatesEvent::Quit) {
            UpdatesEffect::Install { relaunch: false } => {
                if self.jobs.send(Job::Install).is_err() {
                    return;
                }
                self.working += 1;
            }
            UpdatesEffect::AwaitInstall => {}
            // Only one ready goes in; a look or a download on its way is left behind.
            _ => return,
        }
        loop {
            match self.answers.recv_timeout(INSTALL_WAIT) {
                // Ore is going: there is no one left to tell, nor anything to open.
                Ok(Answer::Installed(installed)) => {
                    self.working -= 1;
                    self.step(UpdatesEvent::Installed(installed));
                    return;
                }
                // Only an install is on its way once one is ready; anything else is past.
                Ok(_) => self.working -= 1,
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

impl App {
    /// Offers the row in Settings › General, keeping this copy current through `software`.
    pub(crate) fn offer_updates(&mut self, software: Arc<dyn Software>) {
        self.updating = Updating::start(software, self.wake.clone());
    }

    /// Looks for a newer Ore now, as the row's Check Now does.
    pub(crate) fn check_for_updates(&mut self) {
        if let Some(updating) = &mut self.updating {
            updating.look(UpdatesEvent::Check, format::now());
        }
    }

    /// Opens Settings on General, where the row tells how the look goes, and looks for a newer Ore
    /// now: Check for Updates… in Ore's menu.
    pub(crate) fn check_for_updates_in_settings(&mut self) {
        self.settings.open();
        self.settings.show(Page::General);
        self.check_for_updates();
    }

    /// Puts the newer Ore downloaded in place, as Restart to Update does in the row, at the foot of
    /// the sidebar and in Ore's menu; once it is, Ore quits and opens it.
    pub(crate) fn restart_to_update(&mut self) {
        if let Some(updating) = &mut self.updating {
            updating.step(UpdatesEvent::Restart);
        }
    }

    /// What the person can do about updates now; none where this copy doesn't keep itself current.
    pub(crate) fn updates_offer(&self) -> Option<UpdatesOffer<'_>> {
        self.updating.as_ref().map(|updating| updating.record.offer())
    }

    /// Takes in what the updates' worker answered and looks when it is time, by `now` on the
    /// window's clock. True when where they stand changed: what the row, the sidebar's button and
    /// Ore's menu show.
    pub(crate) fn poll_updates(&mut self, now: f64, tx: &mut Tx) -> bool {
        // The row shows on General, while Settings is open.
        let watched = self.settings.page() == Some(Page::General);
        let Some(updating) = &mut self.updating else { return false };
        updating.poll(now, format::now(), watched, tx, &mut self.notices)
    }

    /// Puts an update downloaded in place as Ore quits.
    pub(super) fn install_on_quit(&mut self) {
        if let Some(updating) = &mut self.updating {
            updating.quit();
        }
    }
}

#[cfg(test)]
mod tests;
