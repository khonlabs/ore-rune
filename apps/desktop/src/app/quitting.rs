//! Quitting Ore: the one place that knows what still has to finish first. What a composer would lose
//! is asked about by it; then all there is to keep goes to the disk, what is being written as it stands among
//! it, for the disk to say whether it has it; and the messages on their way, those that wait for another try
//! tried once more among them, the copies of those that went, for Sent on their servers, and the files being
//! saved are waited for, as long as they take. The window goes on as it was at first, for most are done in a
//! moment, and then says what Ore waits for, with a way to quit at once and one not to quit. A message that
//! still can't go is asked about: it would wait for Ore to be opened again, and the person may count on it
//! having gone. So is what a disk full or failing doesn't have: it would be lost.
//!
//! Logging out and shutting down wait for the disk's word alone: the system goes on without Ore soon enough,
//! and Ore gives what is under way the little time there is as it closes ([`App::finish_under_way`]). What
//! isn't done by then is as it is when Ore is cut off: a message waits in the Outbox, and a file
//! isn't saved.
//!
//! Something that goes wrong while Ore waits calls quitting off: a notice says what, and the person
//! would never read it.

use std::time::Duration;

use ore_core::{Draft, Phase, Queued, display_subject};
use ore_feature_composer::{self as composer, Quit};
use ore_ui::format;
use rune::{QuitReason, QuitResponse, Tx};

use super::App;
use super::disk::Keeps;

/// How long quitting waits before it says what for, in seconds.
const QUIET_SECS: f64 = 1.0;

/// How long the window stands still for the disk's word as the person quits, before it waits for that as for
/// the rest. The disk mostly answers well within it.
const DISK_ANSWERS: Duration = Duration::from_millis(250);

/// The same as the session ends, where nothing waits any longer.
const DISK_ANSWERS_LAST: Duration = Duration::from_secs(2);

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
    /// Messages can't go yet, and none does while Ore is closed, or what changed can't be saved: the window
    /// asks whether to quit.
    Asking,
    /// Something went wrong meanwhile, which a notice says: the system has yet to hear that Ore
    /// stays.
    Failed,
    /// All that Ore waited for is done: the quit it asks for goes on, whatever the disk is given to write
    /// meanwhile. Closing waits for that.
    Done,
    /// The person quits without waiting.
    Now,
}

/// What is left to do before Ore quits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Remains {
    Nothing,
    /// The disk is yet to say whether it has it all, and that is the last of it.
    Writing,
    /// Files being saved and copies of what went are under way, and no message is yet to go.
    Finishing,
    /// Messages are yet to go, and something is under way: one of them, or what would be [`Finishing`](Self::Finishing).
    Sending,
    /// Nothing is under way, but messages wait to be tried again later; or the disk can't be written to.
    Stuck,
}

/// What moves quitting on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Event {
    /// The person quits Ore, or it restarts into an update, at `now`, with this left to do.
    Asked(Remains, f64),
    /// The window looked again, at `now`, at what is left to do.
    Looked(Remains, f64),
    /// The person was told of a problem.
    Told,
    /// The person quits without waiting.
    QuitNow,
    /// Ore stays after all, as the person has it, or as what it was to quit for came to nothing.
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
            (Self::Now, Event::Asked(..)) => (Self::Now, Effect::GoOn),
            (_, Event::Asked(Remains::Nothing, _)) | (Self::Done, Event::Asked(Remains::Writing, _)) => {
                (Self::No, Effect::GoOn)
            }
            (Self::Waiting { .. } | Self::Saying | Self::Asking, Event::Looked(Remains::Nothing, _)) => {
                (Self::Done, Effect::GoOn)
            }
            (_, Event::Asked(Remains::Stuck, _))
            | (Self::Waiting { .. } | Self::Saying, Event::Looked(Remains::Stuck, _)) => (Self::Asking, Effect::None),
            (Self::No | Self::Failed | Self::Done, Event::Asked(_, now)) => {
                (Self::Waiting { says_at: now + QUIET_SECS }, Effect::None)
            }
            // Asked twice, the person is told at once what keeps it.
            (_, Event::Asked(..))
            // The messages it asked about went.
            | (Self::Asking, Event::Looked(Remains::Writing | Remains::Finishing, _)) => (Self::Saying, Effect::None),
            (Self::Waiting { says_at }, Event::Looked(_, now)) if now >= says_at => (Self::Saying, Effect::None),
            // More to do came before the quit it asked for.
            (Self::Done, Event::Looked(Remains::Finishing | Remains::Sending | Remains::Stuck, _)) => {
                (Self::No, Effect::None)
            }
            (Self::Waiting { .. } | Self::Saying | Self::Asking | Self::Done, Event::Told) => {
                (Self::Failed, Effect::None)
            }
            // The system waits for a word however quitting stands, and the next quit starts anew.
            (Self::Failed, Event::Looked(..)) | (_, Event::Stay) => (Self::No, Effect::CallOff),
            (Self::Waiting { .. } | Self::Saying | Self::Asking, Event::QuitNow) => (Self::Now, Effect::GoOn),
            (still, _) => (still, Effect::None),
        };
        *self = next;
        effect
    }

    /// When the window says what Ore waits for, by its clock, while it is quiet about it.
    pub(super) fn says_at(self) -> Option<f64> {
        if let Self::Waiting { says_at } = self { Some(says_at) } else { None }
    }

    /// Whether the window says what Ore waits for, or asks whether to quit: its dialog has the keys.
    pub(crate) fn has_dialog(self) -> bool {
        matches!(self, Self::Saying | Self::Asking)
    }
}

/// What quitting now would cut short, leave until Ore is opened again, or lose.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Unfinished {
    /// The subjects of the messages on their way.
    pub(crate) sending: Vec<String>,
    /// The subjects of the messages that went, whose copies are being filed in Sent on their servers.
    pub(crate) filing: Vec<String>,
    /// The names of the files being saved.
    pub(crate) saving: Vec<String>,
    /// The messages that can't go yet, or may not have gone.
    pub(crate) waiting: Vec<Waiting>,
    /// Whether the disk has what changed, these messages among it.
    pub(crate) keeps: Keeps,
}

/// A message left in the Outbox, by its subject.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Waiting {
    pub(crate) subject: String,
    pub(crate) until: Until,
}

/// What a message left in the Outbox waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Until {
    /// Its next try.
    Tried,
    /// The person to sign in to its account again.
    SignedIn,
    /// Ore to find out whether it went.
    FoundOut,
}

impl Unfinished {
    fn remains(&self) -> Remains {
        let is_finishing = !self.filing.is_empty() || !self.saving.is_empty();
        match (self.sending.is_empty(), self.waiting.is_empty()) {
            // Nothing of what is under way is worth waiting for while it is lost by quitting then.
            _ if self.keeps == Keeps::Not => Remains::Stuck,
            (false, _) => Remains::Sending,
            (true, false) if is_finishing => Remains::Sending,
            (true, false) => Remains::Stuck,
            (true, true) if is_finishing => Remains::Finishing,
            (true, true) if self.keeps == Keeps::Asked => Remains::Writing,
            (true, true) => Remains::Nothing,
        }
    }

    /// What is left as the session ends: nothing waits any longer then, but for what is lost for good.
    fn remains_at_session_end(&self) -> Remains {
        if self.keeps == Keeps::Not { Remains::Stuck } else { Remains::Nothing }
    }
}

impl App {
    /// Whether the app may quit now, asked as the person or the system quits it for `reason`: not
    /// while what is being written would lose something by it, which the composer asks about, nor while the
    /// disk doesn't have it all, nor, where there is time, while a message is on its way or a file being saved.
    /// [`App::follow_quit`] goes on from there. Settings closes: what it has written is kept too, and it
    /// doesn't cover what is asked or told.
    pub(crate) fn may_quit(&mut self, reason: QuitReason, tx: &mut Tx) -> QuitResponse {
        self.close_settings();
        if !composer::may_quit(self) {
            return QuitResponse::Defer;
        }
        let session_ends = reason == QuitReason::SessionEnd;
        if self.quitting != Quitting::Now {
            self.send_all();
            self.write_all(if session_ends { DISK_ANSWERS_LAST } else { DISK_ANSWERS }, tx);
        }
        let unfinished = self.unfinished();
        let remains = if session_ends { unfinished.remains_at_session_end() } else { unfinished.remains() };
        if self.quitting.step(Event::Asked(remains, tx.clock())) == Effect::GoOn {
            return QuitResponse::Quit;
        }
        // A window out of sight draws no frame for this, to look at what is due.
        self.wake_for_next(tx.clock(), tx);
        QuitResponse::Defer
    }

    /// Has the disk write all that changed, with what earlier saves couldn't, and say whether it has it: the
    /// window waits up to `wait` for that.
    fn write_all(&mut self, wait: Duration, tx: &mut Tx) {
        self.save_changes();
        self.disk.ask();
        let deadline = rune::time::now() + wait;
        while self.disk.keeps() == Keeps::Asked
            && let Some(done) = self.disk.finished_by(deadline)
        {
            self.take_done(done, tx);
        }
    }

    /// Goes on quitting, or calls it off, once the person answered what a composer asked, or what
    /// Ore waited for is done or went wrong, as the window's clock says `now`. A restart into an
    /// update waits for this as well. True when what the window says of it changed.
    pub(super) fn follow_quit(&mut self, now: f64, tx: &mut Tx) -> bool {
        match composer::quit_answered(self) {
            Some(Quit::GoOn) => tx.request_quit(),
            Some(Quit::Stay) => self.stay(tx),
            None => {}
        }
        if self.quitting == Quitting::No {
            return false;
        }
        let before = self.quitting;
        // The copy of a message that went meanwhile: Ore isn't there later to file it.
        self.store.end_holds(format::now());
        self.step_quitting(Event::Looked(self.unfinished().remains(), now), tx);
        self.quitting != before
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
            Effect::CallOff => {
                self.leave_update();
                tx.cancel_quit();
            }
        }
    }

    /// The person was told of a problem: quitting waits no more for what went wrong.
    pub(super) fn told_while_quitting(&mut self) {
        self.quitting.step(Event::Told);
    }

    /// What quitting now would cut short, leave until Ore is opened again, or lose.
    pub(crate) fn unfinished(&self) -> Unfinished {
        let now = format::now();
        let subject = |draft: &Draft| display_subject(&draft.subject).to_owned();
        let is_going = |queued: &&Queued| match &queued.phase {
            Phase::Held { .. } => true,
            // Its server is being asked what became of it, or is next.
            phase @ Phase::Settling { .. } => phase.due().is_none_or(|due| due <= now),
            _ => self.store.is_going(queued.id, now),
        };
        let (going, still): (Vec<&Queued>, Vec<&Queued>) = self.store.outbox().partition(is_going);
        // What waits for the person, or for a time they chose, they know of.
        let waiting =
            still.into_iter().filter(|queued| matches!(queued.phase, Phase::Retrying { .. } | Phase::Settling { .. }));
        let waiting = waiting.map(|queued| Waiting {
            subject: subject(&queued.draft),
            until: match &queued.phase {
                _ if self.departures.is_barred(queued.id) => Until::SignedIn,
                phase if phase.maybe_sent() => Until::FoundOut,
                _ => Until::Tried,
            },
        });
        // One its server wouldn't take is filed when Ore opens again: nothing is lost by it.
        let filing = self.store.sent_copies().filter(|copy| copy.stage.due().is_none_or(|due| due <= now));
        let saving = self.files.transfers().saving().chain(self.sources.saving());
        Unfinished {
            sending: going.into_iter().map(|queued| subject(&queued.draft)).collect(),
            filing: filing.map(|copy| subject(&copy.draft)).collect(),
            saving: saving.map(str::to_owned).collect(),
            waiting: waiting.collect(),
            // Without an account there is no mail to lose.
            keeps: if self.store.accounts().is_empty() { Keeps::All } else { self.disk.keeps() },
        }
    }

    /// Ore is closing: what can go does so now ([`send_all`](Self::send_all)), rather than when Ore opens
    /// again, maybe days later, and what is under way has [`CLOSE_WAIT`] to finish, unless they quit without
    /// waiting.
    pub(super) fn finish_under_way(&mut self, tx: &mut Tx) {
        let wait = if self.quitting == Quitting::Now { Duration::ZERO } else { CLOSE_WAIT };
        let deadline = rune::time::now() + wait;
        self.send_all();
        self.finish_saving_by(deadline, tx);
        self.finish_sending_by(deadline, tx);
    }
}

#[cfg(test)]
mod tests;
