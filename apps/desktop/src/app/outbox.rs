//! Sending mail. A message sent waits in the store's outbox, held a moment for the person to take
//! it back ([`App::send`]), or until the time the person scheduled it for ([`App::schedule`]);
//! once due, its account's server is asked for what it takes, a step at a time, through the account's
//! transport on the account's worker, one message at a time, in the order they were sent ([`Mailer`],
//! [`Errand`]). Before each step the disk has the message as it is asked for. What the server
//! answered moves it on in the outbox: gone and filed in Sent, on to its next step, asked after or
//! tried again later or once the server is reached again, or waiting for the person, who sends it
//! again, changes it or throws it away from the Outbox. Once one went, its account's server is asked
//! what changed: the copy it keeps in Sent takes the place of the stand-in filed here.
//!
//! The same worker does what messages leave to be done once they are out of the outbox. A server
//! that keeps no copy of what it sends, as SMTP keeps none, has the copy filed in its Sent, tried
//! again later while what stops it passes, and given up, with a word to the person, when the server
//! won't take it. One that sends the drafts it keeps has those that aren't to go taken away.

use std::collections::HashMap;
use std::panic::{self, AssertUnwindSafe};

use ore_core::selection::Cause;
use ore_core::{AccountId, Draft, MailboxRole, OutboxId, Phase, Scope, ServerError, Stage, Timestamp, display_subject};
use ore_feature_composer as composer;
use ore_sync::{Errand, Report, Transport, Upshot};
use ore_ui::format;
use rune::time::Instant;
use rune::{Tx, WakeKey};

use super::history::{Change, ChangeId};
use super::wake::Wake;
use super::workers::Workers;
use super::{Notice, stamp};
use crate::App;

/// The wake that starts a message on its way once its hold ends or its next try is due.
const OUTBOX_DUE: WakeKey = WakeKey::new(3);

/// What a server is to be asked, through `transport`, its account's.
struct Job {
    errand: Errand,
    transport: Box<dyn Transport>,
}

/// Asks servers for what messages on their way out need, on a worker for each account: one errand at
/// a time for the account, in the order they came. A server slow to answer, or one that never
/// finishes answering until the connection gives up, holds back its own account's mail alone.
pub(crate) struct Mailer {
    /// Each account's worker, made when the account first sends.
    accounts: HashMap<AccountId, Workers<Job, Report>>,
    /// What came of the errands no worker could start for: they failed for now.
    unstarted: Vec<Report>,
    /// How many of the errands given to it for each account have yet to come back, run or not.
    out: HashMap<AccountId, usize>,
    wake: Wake,
}

impl Mailer {
    pub(crate) fn new(wake: Wake) -> Self {
        Self { accounts: HashMap::new(), unstarted: Vec::new(), out: HashMap::new(), wake }
    }

    /// Runs `job` on its account's worker, once those before it for the account have been. When no
    /// worker can start, what came of it comes with the next look, at once: it failed for now.
    fn run(&mut self, job: Job) {
        let account = job.errand.account;
        *self.out.entry(account).or_default() += 1;
        let wake = &self.wake;
        let worker = self.accounts.entry(account).or_insert_with(|| Workers::new("ore-send", 1, wake.clone(), run));
        if let Err(job) = worker.ask(job) {
            let why = ServerError::Unavailable("Ore couldn’t start sending.".to_owned());
            self.unstarted.push(job.errand.failed(why));
            self.wake.wake();
        }
    }

    /// What came of the errands run since the last look.
    fn reports(&mut self) -> Vec<Report> {
        let mut reports = std::mem::take(&mut self.unstarted);
        for worker in self.accounts.values() {
            reports.extend(worker.finished());
        }
        self.came_back(&reports);
        reports
    }

    /// What came of every errand given to it, waiting until `deadline` for those still out: the
    /// window is closing, with no later look. The messages of those that haven't come back by then are
    /// left on their way.
    fn finish(&mut self, deadline: Instant) -> Vec<Report> {
        let mut reports = self.reports();
        let mut waited = Vec::new();
        for (account, worker) in &self.accounts {
            let out = self.out.get(account).copied().unwrap_or_default();
            waited.extend((0..out).map_while(|_| worker.wait(deadline)));
        }
        self.came_back(&waited);
        reports.append(&mut waited);
        reports
    }

    /// Counts `reports` back in.
    fn came_back(&mut self, reports: &[Report]) {
        for report in reports {
            if let Some(out) = self.out.get_mut(&report.account) {
                *out -= 1;
            }
        }
    }

    /// Whether every errand given to it has come back, what came of it taken in.
    pub(crate) fn is_idle(&self) -> bool {
        self.out.values().all(|&out| out == 0)
    }
}

/// Runs `job` on its account's worker. A problem of Ore's with one message is what came of that one:
/// the worker goes on with those after it.
fn run(Job { errand, mut transport }: Job) -> Report {
    let report = panic::catch_unwind(AssertUnwindSafe(|| errand.run(transport.as_mut())));
    report.unwrap_or_else(|_| errand.lost())
}

impl App {
    /// Sends `draft`: it leaves Drafts for the outbox, held for the person to take back with the
    /// notice's Undo or ⌘Z, then goes. Refused, it opens again.
    pub(crate) fn send(&mut self, draft: Draft) {
        let now = format::now();
        let stamp = stamp(now);
        let stood = self.stood();
        let hold = self.choices.undo_send;
        match self.store.queue(draft.clone(), stamp, now + hold) {
            Ok(id) if !hold.is_zero() => {
                let change = self.history.record(Change::Send(id));
                self.notices.say(Notice::Sending { change });
            }
            Ok(_) => {}
            Err(err) => {
                self.tell(format!("Couldn’t send your message: {err}."));
                composer::go_on(self, draft);
            }
        }
        self.follow_change(stood, Cause::Elsewhere);
    }

    /// Schedules `draft` to be sent at `at`: it leaves Drafts for the outbox, where the Outbox lists
    /// it until then, and a notice says when it goes, its Undo or ⌘Z putting it back in Drafts.
    /// Refused, it opens again.
    pub(crate) fn schedule(&mut self, draft: Draft, at: Timestamp) {
        let now = format::now();
        let stood = self.stood();
        match self.store.schedule(draft.clone(), stamp(now), at) {
            Ok(id) => {
                let change = self.history.record(Change::Send(id));
                let what = format!("Scheduled for {}", format::coming(at, now));
                self.notices.say(Notice::Changed { what, change });
            }
            Err(err) => {
                self.tell(format!("Couldn’t schedule your message: {err}."));
                composer::go_on(self, draft);
            }
        }
        self.follow_change(stood, Cause::Elsewhere);
    }

    /// Takes back message `id`, sent as `change`, while it is held or scheduled: the notice closes,
    /// and the message goes back to Drafts and opens again for the person to go on with.
    pub(crate) fn unsend(&mut self, id: OutboxId, change: ChangeId, now: f64) {
        self.notices.withdraw(change, now);
        match self.store.take_back(id) {
            Some(draft) => composer::go_on(self, draft),
            None => self.tell("Your message was already on its way, so it couldn’t be taken back.".to_owned()),
        }
    }

    /// Has what is held for the person to take back go now: Ore is quitting, and no one is left to.
    pub(super) fn send_held(&mut self) {
        let held = self.store.send_held();
        self.start_on_their_way(held);
    }

    /// Ore is closing: gives what is on its way until `deadline`, so what came of it is kept: a
    /// message the server took is in Sent when Ore opens again, not said to have maybe been sent, and
    /// in Sent on its server, where Ore files the copy. What hasn't come back by then goes on when Ore
    /// opens again, as for what Ore was cut off in the middle of: a message that may have gone is asked
    /// after, or waits for the person where no one can tell.
    pub(super) fn finish_sending_by(&mut self, deadline: Instant, tx: &mut Tx) {
        loop {
            while self.disk.is_noting()
                && let Some(done) = self.disk.finished_by(deadline)
            {
                self.take_done(done, tx);
            }
            self.take_in_by(deadline);
            // A step done, the message's next waits for the disk.
            if !self.disk.is_noting() || rune::time::now() >= deadline {
                break;
            }
        }
        self.tidy_up(format::now());
        self.take_in_by(deadline);
    }

    /// Takes in what comes of every errand under way until `deadline`. Their servers are asked what
    /// changed when Ore opens again.
    fn take_in_by(&mut self, deadline: Instant) {
        for report in self.mailer.finish(deadline) {
            self.take_in(report, format::now());
        }
    }

    /// Has servers asked for what messages out of the outbox left to be done, as far as it is due at
    /// `at`: copies filed in Sent, and drafts that aren't to go taken away.
    fn tidy_up(&mut self, at: Timestamp) {
        let mut due = self.store.file_due(at);
        due.extend(self.store.clear_due(at));
        for id in due {
            self.ask_for(id, at);
        }
    }

    /// Takes in what came of the errands run. True when something did.
    pub(crate) fn take_reports(&mut self) -> bool {
        let at = format::now();
        let reports = self.mailer.reports();
        let came = !reports.is_empty();
        for report in reports {
            if let Some(account) = self.take_in(report, at) {
                self.refresh_account(account);
            }
        }
        came
    }

    /// Starts the messages due on their way, asks after those that may have gone, and does what others
    /// left to be done: once syncing has moved on, which makes what waited for a server due as it is
    /// reached again. `now` is the window's clock. True when a message started.
    pub(crate) fn start_due(&mut self, now: f64) -> bool {
        let at = format::now();
        let due = self.store.send_due(at);
        let started = !due.is_empty();
        self.start_on_their_way(due);
        self.forget_sent(now);
        self.tidy_up(at);
        started
    }

    /// Wakes the window when the outbox next has something due, once all that moves it on this
    /// poll has: a server reached again as its account syncs makes what waited for it due at once.
    /// `now` is the window's clock.
    pub(crate) fn wake_for_outbox(&self, now: f64, tx: &mut Tx) {
        match self.store.outbox_due() {
            Some(due) => tx.wake_at_key(OUTBOX_DUE, now + format::now().duration_until(due).as_secs_f64().max(0.0)),
            None => tx.cancel_wake(OUTBOX_DUE),
        }
    }

    /// Lets go of the sending of each message past taking back, its notice closing: on its way, by
    /// the clock or sent now, or out of the outbox. `now` is the window's clock.
    fn forget_sent(&mut self, now: f64) {
        let store = &self.store;
        let past = self.history.forget(|change| match change {
            Change::Send(id) => !store.queued(*id).is_some_and(|queued| queued.phase.can_take_back()),
            Change::Mail(_) | Change::Calendar(_) => false,
        });
        for change in past {
            self.notices.withdraw(change, now);
        }
    }

    /// Keeps `report`, which came at `at`, in the outbox, and does what is left to do. Gives its
    /// account when the account's server is to be asked what changed.
    fn take_in(&mut self, report: Report, at: Timestamp) -> Option<AccountId> {
        let (id, account, is_news) = (report.id, report.account, report.is_news());
        match report.keep(&mut self.store, at) {
            Upshot::Settled => {}
            Upshot::Goes => self.start_on_their_way(vec![id]),
            Upshot::Waits => self.tell_if_unsent(id),
            Upshot::Uncopied(subject) => {
                self.tell(format!("“{subject}” was sent. Its account has no Sent mailbox, so no copy of it was kept."))
            }
            Upshot::Unfiled(subject, error) => {
                self.tell(format!("“{subject}” was sent, but its copy couldn’t be kept in Sent on the server. {error}"))
            }
        }
        is_news.then_some(account)
    }

    /// Sends message `id` now: the Outbox's Send Again or Try Now, its tries having failed, or Send
    /// Now, scheduled for later.
    pub(crate) fn send_now(&mut self, id: OutboxId) {
        let now = format::now();
        if self.store.send_now(id, now) {
            self.start_on_their_way(vec![id]);
        }
    }

    /// Takes message `id` out of the Outbox, scheduled or its tries having failed, back to Drafts,
    /// and opens it for the person to change.
    pub(crate) fn edit_unsent(&mut self, id: OutboxId) {
        if let Some(draft) = self.store.withdraw(id) {
            composer::go_on(self, draft);
        }
    }

    /// Throws message `id` away, scheduled or its tries having failed: the Outbox's Discard.
    pub(crate) fn discard_unsent(&mut self, id: OutboxId) {
        self.store.withdraw(id);
    }

    /// Files message `id`, which its server never said it took, in Sent as one that went: the Outbox's
    /// Mark as Sent.
    pub(crate) fn mark_sent(&mut self, id: OutboxId) {
        self.store.arrived(id);
    }

    /// Shows `account`'s Sent, where a message that may have gone would be.
    pub(crate) fn show_sent(&mut self, account: AccountId) {
        match self.store.mailbox_with_role(account, MailboxRole::Sent) {
            Some(sent) => self.show_scope(Scope::Mailbox(sent.id)),
            None => self.show_scope(Scope::AllSent),
        }
    }

    /// Has the servers of messages `ids` asked for the step each is at: once the disk has them so
    /// ([`hand_over`](Self::hand_over)). Should Ore be cut off before they answer, it knows as it
    /// opens again what may have become of each: one that hadn't gone goes on, one that may have is
    /// asked after by its name, or waits for the person, and none goes twice as if it hadn't left.
    fn start_on_their_way(&mut self, ids: Vec<OutboxId>) {
        if ids.is_empty() {
            return;
        }
        self.save_changes();
        if !self.disk.note(ids.clone()) {
            self.hand_over(ids);
        }
    }

    /// Has the servers of messages `ids` asked for the step each is at.
    pub(super) fn hand_over(&mut self, ids: Vec<OutboxId>) {
        for id in ids {
            self.ask_for(id, format::now());
        }
    }

    /// Has the mailer ask the server of message `id`, in the outbox or out of it, for what is next for
    /// it at `at`. When it can't be asked (the message can't go as it reads, or nothing would send it
    /// now), what comes of that is taken in at once.
    fn ask_for(&mut self, id: OutboxId, at: Timestamp) {
        let Some(errand) = Errand::of(&self.store, id) else { return };
        let report = match errand {
            Ok(errand) => {
                // Never missing: an account removed takes its outbox with it.
                let Some(account) = self.store.account(errand.account) else { return };
                match self.syncs.transport(account) {
                    Ok(transport) => return self.mailer.run(Job { errand, transport }),
                    Err(why) => errand.failed(why),
                }
            }
            Err(report) => report,
        };
        self.take_in(report, at);
    }

    /// Tells the person that message `id`, a try of which came to nothing, waits for them, when it
    /// does.
    fn tell_if_unsent(&mut self, id: OutboxId) {
        let Some(queued) = self.store.queued(id) else { return };
        let subject = display_subject(&queued.draft.subject);
        match queued.phase {
            Phase::Unsent { maybe_sent: true, .. } => {
                self.tell(format!("“{subject}” may not have been sent. It waits in the Outbox."))
            }
            Phase::Unsent { .. } => self.tell(format!("Couldn’t send “{subject}”. It waits in the Outbox.")),
            // Quitting waited for it, and would go on as if it had gone. One tried before was in the
            // Outbox as the person quit.
            Phase::Retrying { tries: 1, ref error, .. } if self.quitting.is_waiting() => {
                self.tell(format!("“{subject}” hasn’t been sent yet. {error} Ore tries again while it’s open."));
            }
            // As much a thing to know before leaving: no one finds out while Ore is closed.
            Phase::Settling { tries: 1, looks: 0, stage: Stage::Due { tries: 0, .. }, ref error, .. }
                if self.quitting.is_waiting() =>
            {
                self.tell(format!("“{subject}” may not have been sent yet. {error} Ore finds out while it’s open."));
            }
            // Tried again, or asked after, on its own; the Outbox shows it waiting.
            _ => {}
        }
    }
}

#[cfg(test)]
pub(super) use tests::{OneQuiet, Server, note_from};

#[cfg(test)]
mod tests;
