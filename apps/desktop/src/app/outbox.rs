//! Sending mail. A message sent waits in the store's outbox, held a moment for the person to take
//! it back ([`App::send`]), or until the time the person scheduled it for ([`App::schedule`]);
//! once due, its account's server is asked for what it takes, a step at a time, through the account's
//! transport, the account's messages one at a time, in the order they were sent ([`Mailer`],
//! [`Errand`]). Before each step the disk has the message as it is asked for. What the server
//! answered moves it on in the outbox: gone and filed in Sent, on to its next step, asked after or
//! tried again later or once the server is reached again, or waiting for the person, who sends it
//! again, changes it or throws it away from the Outbox. Once one went, its account's server is asked
//! what changed: the copy it keeps in Sent takes the place of the stand-in filed here.
//!
//! What messages leave to be done once they are out of the outbox is asked for the same way. A server
//! that keeps no copy of what it sends, as SMTP keeps none, has the copy filed in its Sent, tried
//! again later while what stops it passes, and given up, with a word to the person, when the server
//! won't take it. One that sends the drafts it keeps has those that aren't to go taken away.

use std::panic::{self, AssertUnwindSafe};

use ore_core::selection::Cause;
use ore_core::{AccountId, Draft, MailboxRole, OutboxId, Phase, Scope, ServerError, Stage, Timestamp, display_subject};
use ore_feature_composer as composer;
use ore_sync::{Errand, Report, Transport, Upshot};
use ore_ui::format;
use rune::Tx;
use rune::time::Instant;

use super::history::{Change, ChangeId};
use super::wake::Wake;
use super::workers::Workers;
use super::{Notice, stamp};
use crate::App;

/// What a server is to be asked, through `transport`, its account's.
struct Job {
    errand: Errand,
    transport: Box<dyn Transport>,
}

/// Asks servers for what messages on their way out need, each on a worker of its own: a server slow to
/// answer, or one that never finishes answering until the connection gives up, holds back its own
/// account's mail alone, as the store asks each account's for one thing at a time
/// ([`MailStore::ask_due`](ore_core::MailStore::ask_due)).
pub(crate) struct Mailer(Workers<Job, Report>);

impl Mailer {
    pub(crate) fn new(wake: Wake) -> Self {
        Self(Workers::new("ore-send", usize::MAX, wake, run))
    }

    /// Runs `job`. When no worker can start, what came of it comes with the next look, at once: it failed
    /// for now.
    fn run(&self, job: Job) {
        if let Err(job) = self.0.ask(job) {
            let why = ServerError::Unavailable("Ore couldn’t start sending.".to_owned());
            self.0.answer(job.errand.failed(why));
        }
    }

    /// Whether every errand given to it has come back, what came of it taken in.
    pub(crate) fn is_idle(&self) -> bool {
        self.0.is_idle()
    }
}

/// Runs `job`. A problem of Ore's with one message is what came of that one.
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
                composer::go_on(self, draft, None);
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
                composer::go_on(self, draft, Some(at));
            }
        }
        self.follow_change(stood, Cause::Elsewhere);
    }

    /// Takes back message `id`, sent as `change`, while it is held or scheduled: the notice closes,
    /// and the message goes back to Drafts and opens again for the person to go on with.
    pub(crate) fn unsend(&mut self, id: OutboxId, change: ChangeId, now: f64) {
        self.notices.withdraw(change, now);
        let was_for = self.scheduled_for(id);
        match self.store.take_back(id) {
            Some(draft) => composer::go_on(self, draft, was_for),
            None => self.tell("Your message was already on its way, so it couldn’t be taken back.".to_owned()),
        }
    }

    /// Has what is held go now: Ore is quitting, and no one is left to take a message back.
    pub(super) fn send_held(&mut self) {
        self.store.end_holds(format::now());
        self.ask_due();
    }

    /// Ore is closing: gives what is to go until `deadline`, one message after another, so what came of it
    /// is kept: a message the server took is in Sent when Ore opens again, not said to have maybe been
    /// sent, and in Sent on its server, where Ore files the copy. What hasn't come back by then goes on
    /// when Ore opens again, as for what Ore was cut off in the middle of: a message that may have gone is
    /// asked after, or waits for the person where no one can tell.
    pub(super) fn finish_sending_by(&mut self, deadline: Instant, tx: &mut Tx) {
        loop {
            // What the last step made way for: the account's next message, or the copy of the one that went.
            self.send_held();
            if self.disk.is_noting() {
                let Some(done) = self.disk.finished_by(deadline) else { return };
                self.take_done(done, tx);
            } else {
                // Its server is asked what changed when Ore opens again.
                let Some(report) = self.mailer.0.wait(deadline) else { return };
                self.take_in(report, format::now());
            }
        }
    }

    /// Takes in what came of the errands run. True when something did.
    pub(crate) fn take_reports(&mut self) -> bool {
        let at = format::now();
        let reports: Vec<Report> = self.mailer.0.finished().collect();
        let came = !reports.is_empty();
        for report in reports {
            if let Some(account) = self.take_in(report, at) {
                self.refresh_account(account);
            }
        }
        came
    }

    /// Starts what is due on its way ([`ask_due`](Self::ask_due)): once syncing has moved on, which makes
    /// what waited for a server due as it is reached again. `now` is the window's clock. True when a
    /// message started.
    pub(crate) fn start_due(&mut self, now: f64) -> bool {
        let started = self.ask_due();
        self.forget_sent(now);
        started
    }

    /// Has servers asked for what is due now: for messages to go, after those that may have gone, and for
    /// what others left to be done. True when a message is on its way by it.
    fn ask_due(&mut self) -> bool {
        let due = self.store.ask_due(format::now());
        let started = due.iter().any(|id| self.store.queued(*id).is_some());
        self.start_on_their_way(due);
        started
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

    /// Sends message `id` now, or as soon as its account's server has answered for the one before it: the
    /// Outbox's Send Again or Try Now, its tries having failed, or Send Now, scheduled for later.
    pub(crate) fn send_now(&mut self, id: OutboxId) {
        if self.store.send_now(id, format::now()) {
            self.ask_due();
        }
    }

    /// Takes message `id` out of the Outbox, scheduled or its tries having failed, back to Drafts,
    /// and opens it for the person to change.
    pub(crate) fn edit_unsent(&mut self, id: OutboxId) {
        let was_for = self.scheduled_for(id);
        if let Some(draft) = self.store.withdraw(id) {
            composer::go_on(self, draft, was_for);
        }
    }

    /// The time message `id` waits for, scheduled.
    fn scheduled_for(&self, id: OutboxId) -> Option<Timestamp> {
        self.store.queued(id)?.phase.scheduled_for()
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
