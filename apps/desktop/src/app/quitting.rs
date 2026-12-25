//! Quitting Ore: the one place that knows what still has to finish first. What a composer would lose
//! is asked about by it; then the messages on their way and the files being saved are waited for,
//! as long as they take. The window goes on as it was at first, for most are done in a moment, and
//! then says what Ore waits for, with a way to quit at once and one not to quit.
//!
//! Logging out and shutting down don't wait: the system goes on without Ore soon enough, and Ore
//! gives what is under way the little time there is as it closes ([`App::finish_under_way`]). What
//! isn't done by then is as it is when Ore is cut off: a message waits in the Outbox, and a file
//! isn't saved.
//!
//! Something that goes wrong while Ore waits calls quitting off: a notice says what, and the person
//! would never read it.

use std::time::Duration;

use ore_core::{Phase, Queued, Stage, display_subject};
use ore_feature_composer::{self as composer, Quit};
use ore_ui::format;
use rune::{QuitReason, QuitResponse, Tx};

use super::App;

/// How long quitting waits before it says what for, in seconds.
const QUIET_SECS: f64 = 1.0;

/// The longest closing waits for what is under way, where nothing more waits for it.
const CLOSE_WAIT: Duration = Duration::from_secs(10);

/// Where quitting stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Quitting {
    /// No one asked to, or it was called off.
    #[default]
    No,
    /// Something isn't finished; the window says what once its clock is at `says_at`.
    Waiting { says_at: f64 },
    /// The window says what isn't finished.
    Saying,
    /// Something went wrong meanwhile, which a notice says: the system has yet to hear that Ore
    /// stays.
    Failed,
    /// The person quits without waiting.
    Now,
}

/// What moves quitting on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Event {
    /// The person quits Ore, or it restarts into an update, at `now`; whether something is
    /// `unfinished`.
    Asked { unfinished: bool, now: f64 },
    /// The window looked again at what is `unfinished`, at `now`.
    Looked { unfinished: bool, now: f64 },
    /// The person was told of a problem.
    Told,
    /// The person quits without waiting.
    QuitNow,
    /// The person doesn't quit after all.
    Stay,
}

/// What a step asks of the app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Effect {
    None,
    /// Go on quitting.
    GoOn,
    /// Call quitting off.
    CallOff,
}

impl Quitting {
    fn step(&mut self, event: Event) -> Effect {
        let (next, effect) = match (*self, event) {
            // Asked twice, the person is told at once what keeps it.
            (Self::Waiting { .. } | Self::Saying, Event::Asked { unfinished: true, .. }) => {
                (Self::Saying, Effect::None)
            }
            (Self::No | Self::Failed, Event::Asked { unfinished: true, now }) => {
                (Self::Waiting { says_at: now + QUIET_SECS }, Effect::None)
            }
            (Self::Now, Event::Asked { .. }) => (Self::Now, Effect::GoOn),
            (_, Event::Asked { unfinished: false, .. })
            | (Self::Waiting { .. } | Self::Saying, Event::Looked { unfinished: false, .. }) => {
                (Self::No, Effect::GoOn)
            }
            (Self::Waiting { says_at }, Event::Looked { now, .. }) if now >= says_at => (Self::Saying, Effect::None),
            (Self::Waiting { .. } | Self::Saying, Event::Told) => (Self::Failed, Effect::None),
            (Self::Failed, Event::Looked { .. }) | (Self::Waiting { .. } | Self::Saying, Event::Stay) => {
                (Self::No, Effect::CallOff)
            }
            (Self::Waiting { .. } | Self::Saying, Event::QuitNow) => (Self::Now, Effect::GoOn),
            (still, _) => (still, Effect::None),
        };
        *self = next;
        effect
    }

    /// Whether Ore waits to quit.
    pub(super) fn is_waiting(self) -> bool {
        matches!(self, Self::Waiting { .. } | Self::Saying)
    }

    /// When the window says what Ore waits for, by its clock, while it is quiet about it.
    pub(super) fn says_at(self) -> Option<f64> {
        if let Self::Waiting { says_at } = self { Some(says_at) } else { None }
    }

    /// Whether the window says what Ore waits for.
    pub(crate) fn is_saying(self) -> bool {
        self == Self::Saying
    }
}

/// What quitting now would cut short.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Unfinished {
    /// The subjects of the messages on their way.
    pub(crate) sending: Vec<String>,
    /// The names of the files being saved.
    pub(crate) saving: Vec<String>,
}

impl Unfinished {
    fn is_empty(&self) -> bool {
        self.sending.is_empty() && self.saving.is_empty()
    }
}

impl App {
    /// Whether the app may quit now, asked as the person or the system quits it for `reason`: not
    /// while what is being written would lose something by it, which the composer asks about, nor,
    /// where there is time, while a message is on its way or a file being saved.
    /// [`App::follow_quit`] goes on from there. Settings closes, not to cover what is asked or told.
    pub(crate) fn may_quit(&mut self, reason: QuitReason, tx: &mut Tx) -> QuitResponse {
        if !composer::may_quit(self) {
            self.close_settings();
            return QuitResponse::Defer;
        }
        if reason == QuitReason::SessionEnd {
            return QuitResponse::Quit;
        }
        // No one is left to take back what is held.
        self.send_held();
        let event = Event::Asked { unfinished: !self.unfinished().is_empty(), now: tx.clock() };
        if self.quitting.step(event) == Effect::GoOn {
            return QuitResponse::Quit;
        }
        self.close_settings();
        // A window out of sight draws no frame for this, to look at what is due.
        self.wake_for_next(tx.clock(), tx);
        QuitResponse::Defer
    }

    /// Goes on quitting, or calls it off, once the person answered what a composer asked, or what
    /// Ore waited for is done or went wrong, as the window's clock says `now`. A restart into an
    /// update waits for this as well. True when what the window says of it changed.
    pub(super) fn follow_quit(&mut self, now: f64, tx: &mut Tx) -> bool {
        match composer::quit_answered(self) {
            Some(Quit::GoOn) => tx.request_quit(),
            Some(Quit::Stay) => tx.cancel_quit(),
            None => {}
        }
        if self.quitting == Quitting::No {
            return false;
        }
        let said = self.quitting.is_saying();
        self.step_quitting(Event::Looked { unfinished: !self.unfinished().is_empty(), now }, tx);
        self.quitting.is_saying() != said
    }

    /// Quits without waiting for what isn't finished.
    pub(crate) fn quit_now(&mut self, tx: &mut Tx) {
        self.step_quitting(Event::QuitNow, tx);
    }

    /// Calls quitting off. What was on its way goes on.
    pub(crate) fn stay(&mut self, tx: &mut Tx) {
        self.step_quitting(Event::Stay, tx);
    }

    fn step_quitting(&mut self, event: Event, tx: &mut Tx) {
        match self.quitting.step(event) {
            Effect::None => {}
            Effect::GoOn => tx.request_quit(),
            Effect::CallOff => tx.cancel_quit(),
        }
    }

    /// The person was told of a problem: quitting waits no more for what went wrong.
    pub(super) fn told_while_quitting(&mut self) {
        self.quitting.step(Event::Told);
    }

    /// What quitting now would cut short.
    pub(crate) fn unfinished(&self) -> Unfinished {
        // One that may have gone is asked after as well once Ore opens again.
        let now = format::now();
        let is_going =
            |queued: &&Queued| matches!(queued.phase, Phase::Held { .. }) || self.store.is_going(queued.id, now);
        let going = self.store.outbox().filter(is_going);
        // One that went is done once its copy is in Sent on its server.
        let filing = self.store.sent_copies().filter(|copy| matches!(copy.stage, Stage::Asked { .. }));
        let sending = going.map(|queued| &queued.draft).chain(filing.map(|copy| &copy.draft));
        let saving = self.files.transfers().saving().chain(self.sources.saving());
        Unfinished {
            sending: sending.map(|draft| display_subject(&draft.subject).to_owned()).collect(),
            saving: saving.map(str::to_owned).collect(),
        }
    }

    /// Ore is closing: what is held for the person to take back goes now, rather than when Ore opens
    /// again, maybe days later, and what is under way has [`CLOSE_WAIT`] to finish, unless they quit
    /// without waiting.
    pub(super) fn finish_under_way(&mut self, tx: &mut Tx) {
        let wait = if self.quitting == Quitting::Now { Duration::ZERO } else { CLOSE_WAIT };
        let deadline = rune::time::now() + wait;
        self.send_held();
        self.finish_saving_by(deadline, tx);
        self.finish_sending_by(deadline, tx);
    }
}

#[cfg(test)]
mod tests;
