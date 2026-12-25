//! Keeping this copy of Ore current, for Settings › General › Updates, the button at the foot of
//! the sidebar and Ore's menu: Rune's own updater ([`ore_update`]), which reads Khon Labs' signed
//! feed, downloads and checks a newer Ore on its worker and puts it in place, as opencode keeps
//! itself current. Ore looks on its own a little after it opens and hourly after that, downloads
//! a newer Ore unasked, and puts it in place as it quits, or at once with Restart to Update, after
//! which it opens. A copy that can't replace itself offers the download instead.
//!
//! The updater's lifecycle is its own state machine; Ore only draws where it stands
//! ([`phase`]), says what the person asked for, and does what the updater leaves the window:
//! quit for the update, and say why one that won't go in didn't.

use std::sync::Arc;

use ore_feature_settings::{Last, Page, Updates, UpdatesOffer, UpdatesPhase as Phase};
use ore_update::{
    Answer, Copy, Platform, QuitDecision, QuitRequester, Report, Snapshot, StageStep, Target, Ticket, UpdaterService,
    View, Waker,
};
use rune::{AppHandle, QuitReason, Tx};

use super::App;

/// This copy's version, as its app says it: the workspace's.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How often a download's progress redraws while the row is in front of the person, in seconds: the
/// updater wakes the window for each step only while the person's own look is on its way.
const PROGRESS_STEP: f64 = 0.25;

/// This copy, as the updater knows it: Ore's version, downloading into Ore's cache. None without a cache folder, and the row is left out.
pub(crate) fn this_copy() -> Option<Copy> {
    let updates = rune::dirs::AppDirs::new(super::APP_ID)?.cache().join("Updates");
    Some(Copy { version: VERSION.to_owned(), updates })
}

/// Takes over this process when the updater started it out of a download, before it puts it in place:
/// says which Ore it is and readies the system's fonts and graphics for its first launch, a few
/// seconds at most, then exits. Returns at once otherwise.
pub(crate) fn warm_if_asked(copy: &Copy) {
    let banner = copy.banner();
    rune::handoff::stage_warm_macos_if_asked(Some(&banner));
    rune::handoff::stage_warm_linux_on_version_if_asked(&banner);
}

/// Where Ore keeps the person's data, which an uninstall the person asked to purge removes.
pub(crate) fn data_dir() -> Option<std::path::PathBuf> {
    Some(rune::dirs::AppDirs::new(super::APP_ID)?.data().to_path_buf())
}

/// Asks Ore to quit for Restart to Update through `handle`, as quitting from the menu does, and
/// tells the updater whether it may.
pub(crate) fn quit_for_update(handle: AppHandle<App>) -> QuitRequester {
    Arc::new(move |_, reply| {
        handle.request_quit_then(QuitReason::Update, move |approved| {
            reply(if approved { QuitDecision::Approved } else { QuitDecision::Cancelled });
        });
    })
}

/// Where keeping this copy current stands, as the row draws it, from the updater's `snapshot`
/// and what the last look the person may hear of found (`last`); none while the updater is still
/// inspecting the copy, or where it doesn't keep itself current.
fn phase(snapshot: &Snapshot, last: &Last) -> Option<Phase> {
    Some(match &snapshot.state {
        View::Starting | View::Disabled => return None,
        // A look the person didn't ask for that failed (offline, say) leaves what they last heard.
        View::Idle | View::Error(_) => Phase::Idle(last.clone()),
        View::UpToDate => Phase::Idle(Last::Latest),
        View::Checking => Phase::Checking,
        View::Downloading(version) => Phase::Downloading {
            version: version.clone(),
            done: snapshot.progress.and_then(|progress| progress.fraction()).map(|done| done as f32),
        },
        View::Ready(version) => Phase::Ready(version.clone()),
        View::Installing(version) => Phase::Installing(version.clone()),
        View::Installed(version) => Phase::Installed(version.clone()),
        View::DownloadRequired(version) => Phase::Download(version.clone()),
    })
}

/// What the person reads when keeping Ore current failed, `why`.
fn failure(why: &str) -> String {
    format!("Couldn’t update Ore: {why}")
}

/// What a look at the updates found.
struct Moved {
    /// Whether where they stand changed, as Settings, the sidebar and Ore's menu show it.
    shows: bool,
    /// Why the update the person took won't go in, as they are to read it: Ore stays.
    refused: Option<String>,
}

/// This copy's updates, kept moving by Rune's updater, and the record Settings draws of them.
pub(crate) struct Updating {
    service: UpdaterService,
    /// Where they stand, as Settings draws them; none while the row is left out.
    record: Option<Updates>,
    /// The look the person asked for, until it answers: its failure is theirs to hear.
    asked: Option<Ticket>,
    /// The update the person asked to take, until it answers: one that won't go in is told.
    taking: Option<Ticket>,
    /// What the last look the person may hear of found.
    last: Last,
}

impl Updating {
    pub(crate) fn new(service: UpdaterService) -> Self {
        let mut updating = Self { service, record: None, asked: None, taking: None, last: Last::Unknown };
        updating.record = updating.project();
        updating
    }

    pub(crate) fn record(&self) -> Option<&Updates> {
        self.record.as_ref()
    }

    /// Whether nothing the person asked for is on its way, nor any download.
    pub(crate) fn is_settled(&self) -> bool {
        self.asked.is_none()
            && self.taking.is_none()
            && !matches!(self.service.snapshot().state, View::Starting | View::Checking | View::Downloading(_))
    }

    fn project(&self) -> Option<Updates> {
        phase(self.service.snapshot(), &self.last).map(|phase| Updates::new(VERSION, phase))
    }

    /// Looks for a newer Ore now, for the person, who hears how it went.
    fn check(&mut self) {
        if let Some(earlier) = self.asked.replace(self.service.check()) {
            self.service.forget(earlier);
        }
    }

    /// Takes the newer Ore on offer: puts the one downloaded in place and quits into it, or opens
    /// its download.
    fn take(&mut self) {
        if let Some(earlier) = self.taking.replace(self.service.install()) {
            self.service.forget(earlier);
        }
    }

    /// Takes in what the updater did: the answers to what the person asked, and Restart to Update's quit.
    fn poll(&mut self, tx: &mut Tx) -> Moved {
        self.service.poll();
        if let Some(asked) = self.asked
            && let Some(answer) = self.service.take_answer(asked)
        {
            self.asked = None;
            match answer {
                Answer::Checked(View::Error(why)) => self.last = Last::Failed(why),
                Answer::Checked(View::UpToDate) => self.last = Last::Latest,
                Answer::Checked(_) | Answer::Installed(_) => {}
            }
        }
        let mut refused = None;
        if let Some(taking) = self.taking
            && let Some(answer) = self.service.take_answer(taking)
        {
            self.taking = None;
            if let Answer::Installed(Err(why)) = answer {
                refused = Some(failure(&why));
                self.last = Last::Failed(why);
            }
        }
        if self.service.take_handoff_quit() {
            // The window stays on screen while the update takes over, not a blank desktop.
            rune::fast_exit_hide_after_last(true);
            if self.service.relaunches() { tx.relaunch() } else { tx.quit() }
        }
        if let View::UpToDate = self.service.snapshot().state {
            self.last = Last::Latest;
        }
        let record = self.project();
        let shows = record != self.record;
        self.record = record;
        Moved { shows, refused }
    }

    /// The person has Ore stay, which was to quit for the update they took: that it doesn't go in is theirs
    /// to know, not a problem to tell them of. It is still there to take.
    fn leave(&mut self) {
        if let Some(taking) = self.taking.take() {
            self.service.forget(taking);
        }
    }

    /// Ore is quitting: a newer Ore downloaded goes in now, and Ore waits for it, so the next
    /// launch opens it.
    fn quit(&mut self) {
        if self.service.quitting() {
            self.service.finish_quit();
        }
    }
}

impl App {
    /// Offers the row in Settings › General, keeping this copy current through the updater `start`
    /// makes, which wakes the window with the waker it is given.
    pub(crate) fn offer_updates(&mut self, start: impl FnOnce(Waker) -> UpdaterService) {
        self.updating = Some(Updating::new(start(self.wake.waker())));
    }

    /// Looks for a newer Ore now, as the row's Check Now does.
    pub(crate) fn check_for_updates(&mut self) {
        if let Some(updating) = &mut self.updating {
            updating.check();
        }
    }

    /// Opens Settings on General, where the row tells how the look goes, and looks for a newer Ore
    /// now: Check for Updates… in Ore's menu.
    pub(crate) fn check_for_updates_in_settings(&mut self) {
        self.settings.open();
        self.settings.show(Page::General);
        self.check_for_updates();
    }

    /// Takes the newer Ore on offer, as Restart to Update and Download do in the row, at the foot
    /// of the sidebar and in Ore's menu: Ore quits and opens it, or opens its download.
    pub(crate) fn install_update(&mut self) {
        if let Some(updating) = &mut self.updating {
            updating.take();
        }
    }

    /// What the person can do about updates now; none where this copy doesn't keep itself current.
    pub(crate) fn updates_offer(&self) -> Option<UpdatesOffer<'_>> {
        self.updating.as_ref()?.record().map(Updates::offer)
    }

    /// Takes in what the updater did, by `now` on the window's clock. True when where the updates
    /// stand changed: what the row, the sidebar's button and Ore's menu show.
    pub(crate) fn poll_updates(&mut self, tx: &mut Tx) -> bool {
        let Some(updating) = &mut self.updating else { return false };
        let Moved { shows, refused } = updating.poll(tx);
        if let Some(why) = refused {
            self.stay(tx);
            self.tell(why);
        }
        shows
    }

    /// Ore stays: it doesn't quit for the update the person took, if they did. They know why, and it is
    /// still there to take.
    pub(super) fn leave_update(&mut self) {
        if let Some(updating) = &mut self.updating {
            updating.leave();
        }
    }

    /// When to look again for a download's progress to move on in the row, by the window's clock at
    /// `now`: `None` but while one goes on with the row in front of the person.
    pub(super) fn progress_due(&self, now: f64) -> Option<f64> {
        let record = self.updating.as_ref()?.record()?;
        let watched = self.settings.page() == Some(Page::General);
        (watched && matches!(record.phase(), Phase::Downloading { .. })).then_some(now + PROGRESS_STEP)
    }

    /// Puts an update downloaded in place as Ore quits.
    pub(super) fn install_on_quit(&mut self) {
        if let Some(updating) = &mut self.updating {
            updating.quit();
        }
    }
}

/// A newer Ore for the scenes and tests: the version after this one in its minor part, which
/// downloads in a few steps and goes in.
pub(crate) struct Demo;

impl Demo {
    /// The demo's updater, quitting for Restart to Update unasked.
    pub(crate) fn start(waker: Waker) -> UpdaterService {
        let copy = Copy { version: VERSION.to_owned(), updates: std::env::temp_dir().join("ore-demo-updates") };
        let approve: QuitRequester = Arc::new(|_, reply| reply(QuitDecision::Approved));
        ore_update::start_with(&copy, Box::new(|| Some(Arc::new(Demo) as Arc<dyn Platform>)), approve, waker)
    }
}

impl Platform for Demo {
    fn version(&self) -> &str {
        VERSION
    }

    fn check(&self) -> Result<Option<Target>, String> {
        Ok(Some(Target::Restart(next_minor(VERSION))))
    }

    fn stage(&self, report: Report<'_>) -> Result<(), String> {
        const SIZE: u64 = 48 * 1024 * 1024;
        for step in 0..=4 {
            report(StageStep::Downloading { delta: false }, SIZE / 4 * step, SIZE);
        }
        report(StageStep::Verifying, SIZE, SIZE);
        Ok(())
    }

    fn install(&self) -> Result<(), String> {
        Ok(())
    }

    fn relaunches(&self) -> bool {
        true
    }
}

/// The version after `version` in its minor part, as the demo's newer Ore: `0.2.0` after `0.1.3`.
fn next_minor(version: &str) -> String {
    let mut parts = version.split('.').map(|part| part.parse::<u32>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    format!("{major}.{}.0", minor + 1)
}

#[cfg(test)]
mod tests;
