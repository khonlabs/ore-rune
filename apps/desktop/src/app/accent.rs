//! Whether the person chose an accent for their computer, which then takes the place of Ore's
//! vermilion, as it did in the original: AppKit gives an app's own accent way to one picked in
//! System Settings › Appearance, and keeps it under Multicolor.
//!
//! Rune keeps the accent's colours current (`rune::system_accent`, drawing the window again when
//! they change) but not whether the person chose it: under Multicolor it reports macOS's blue, as
//! it does when they pick blue. The system is asked that on a worker, since its answer may take a
//! moment: as Ore starts, so the answer is in before the window first shows, and each time Ore
//! comes back to the front, since the choice is made in another app. The system's side is
//! [`AccentSetting`]: the defaults on a Mac ([`system`]). Nowhere else is asked, and vermilion
//! stays: Windows always has an accent, never one left to each app, and Rune reports none on
//! Linux. Neither is a run that leaves the person's own alone (the demo, the scenes, tests).

#[cfg(target_os = "macos")]
mod macos;

use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use ore_ui::{Accent, Theme};

use super::App;
use super::wake::Wake;

/// The system's record of the accent the person chose.
pub(crate) trait AccentSetting: Send + Sync + 'static {
    /// Whether they chose one rather than leaving each app its own. It may wait on the system:
    /// it is asked off the UI thread.
    fn chosen(&self) -> bool;
}

/// The system's record of the accent the person chose, where Ore asks it.
pub(crate) fn system() -> Option<Arc<dyn AccentSetting>> {
    #[cfg(target_os = "macos")]
    return Some(Arc::new(macos::Defaults));
    #[cfg(not(target_os = "macos"))]
    None
}

/// A record that says an accent was chosen, for the scenes that show Ore in one: in the colours a
/// run with no window has, macOS's blue.
pub(super) struct AlwaysChosen;

impl AccentSetting for AlwaysChosen {
    fn chosen(&self) -> bool {
        true
    }
}

/// Whether the person chose an accent, kept up to date with the system.
pub(crate) struct ChosenAccent {
    /// Where questions go, to the worker.
    asks: Sender<()>,
    /// Its answers.
    answers: Receiver<bool>,
    /// How many questions it has yet to answer.
    asking: usize,
    /// The latest answer; none chosen until the first comes.
    chosen: bool,
}

impl ChosenAccent {
    /// Asks `setting` now and from then on, on a worker of its own; `None` when the worker can't
    /// start, and Ore keeps its own accent.
    fn start(setting: Arc<dyn AccentSetting>, wake: Wake) -> Option<Self> {
        let (asks, inbox) = mpsc::channel();
        let (answer, answers) = mpsc::channel();
        rune::task::serve("ore-accent", inbox, move |()| {
            // Sending fails only once the window has gone, and with it anyone to tell.
            match answer.send(setting.chosen()) {
                Ok(()) => {
                    wake.wake();
                    ControlFlow::Continue(())
                }
                Err(_) => ControlFlow::Break(()),
            }
        })
        .ok()?;
        let mut accent = Self { asks, answers, asking: 0, chosen: false };
        accent.ask();
        Some(accent)
    }

    /// Asks the system again.
    fn ask(&mut self) {
        // The worker goes only with the window.
        if self.asks.send(()).is_ok() {
            self.asking += 1;
        }
    }

    /// Takes in the answers come since the last look: whether the person chose an accent, by
    /// the latest.
    fn take(&mut self) -> bool {
        for chosen in self.answers.try_iter() {
            self.asking -= 1;
            self.chosen = chosen;
        }
        self.chosen
    }
}

impl App {
    /// Follows the accent chosen in `setting` from now on, in place of the system's record.
    pub(super) fn follow_accent(&mut self, setting: Arc<dyn AccentSetting>) {
        self.accent = ChosenAccent::start(setting, self.wake.clone());
    }

    /// Asks again whether the person chose an accent, as Ore comes back to the front.
    pub(super) fn ask_accent(&mut self) {
        if let Some(accent) = &mut self.accent {
            accent.ask();
        }
    }

    /// Whether the system has answered every question about the accent.
    pub(super) fn accent_is_settled(&self) -> bool {
        self.accent.as_ref().is_none_or(|accent| accent.asking == 0)
    }

    /// Has the theme take the accent the person chose, in the colours the system now has for it,
    /// or Ore's own when they chose none. True when it changed.
    pub(super) fn take_accent(&mut self) -> bool {
        let chosen = self.accent.as_mut().is_some_and(ChosenAccent::take);
        let accent = if chosen { Accent::Chosen(rune::system_accent()) } else { Accent::Ore };
        if accent == self.theme.accent() {
            return false;
        }
        self.theme = Theme::new(accent);
        true
    }
}

#[cfg(test)]
mod tests;
