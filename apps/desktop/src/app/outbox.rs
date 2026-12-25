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

mod departures;

use std::panic::{self, AssertUnwindSafe};
use std::time::Duration;

use ore_core::selection::Cause;
use ore_core::{AccountId, Draft, MailboxRole, MessageId, OutboxId, Scope, ServerError, Timestamp};
use ore_feature_composer as composer;
use ore_feature_outbox as outbox;
use ore_sync::{Errand, Report, Transport, Upshot};
use ore_ui::format;
use rune::Tx;
use rune::time::Instant;

use super::history::{Change, ChangeId};
use super::wake::Wake;
use super::workers::Workers;
use super::{Notice, stamp};
use crate::{App, shell};
pub(crate) use departures::Departures;

/// The least time worth starting on a message in as Ore closes: cut off before its server answers, it may
/// have gone, and no one could say. One not started goes when Ore opens again.
const TIME_TO_SEND: Duration = Duration::from_secs(4);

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
            Ok(id) => {
                let undo = (!hold.is_zero()).then(|| self.history.record(Change::Send(id)));
                self.tell_sending(id, undo);
            }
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

    /// Has all that can go do so now: Ore is quitting, and no one is left to take a message back, nor is
    /// Ore there to try one again later.
    pub(super) fn send_all(&mut self) {
        self.try_all_again();
        self.store.end_holds(format::now());
    }

    /// Has all that waits for another try have it now: Ore opens or quits, and is there for it at no other
    /// time than between the two.
    fn try_all_again(&mut self) {
        let now = format::now();
        for account in self.store.accounts().iter().map(|account| account.id).collect::<Vec<_>>() {
            self.store.hurry_outbox(account, now);
        }
    }

    /// Ore is closing: gives what is to go until `deadline`, one message after another, so what came of it
    /// is kept: a message the server took is in Sent when Ore opens again, not said to have maybe been
    /// sent, and in Sent on its server, where Ore files the copy. No message is started on that there is too
    /// little time for ([`TIME_TO_SEND`]). What hasn't come back by then goes on when Ore opens again, as for
    /// what Ore was cut off in the middle of: a message that may have gone is asked after, or waits for the
    /// person where no one can tell.
    pub(super) fn finish_sending_by(&mut self, deadline: Instant, tx: &mut Tx) {
        loop {
            // What the last step made way for: the account's next message, or the copy of the one that went.
            self.store.end_holds(format::now());
            if deadline.saturating_duration_since(rune::time::now()) >= TIME_TO_SEND {
                self.ask_due();
            }
            if self.disk.is_noting() {
                let Some(done) = self.disk.finished_by(deadline) else { break };
                self.take_done(done, tx);
            } else {
                // Its server is asked what changed when Ore opens again.
                let Some(report) = self.mailer.0.wait(deadline) else { break };
                self.take_in(report, format::now());
            }
        }
        // None was handed over: they are not to be taken for ones that may have gone.
        let unnoted = self.disk.take_noting();
        self.hold_back(unnoted, "Ore closed before it could go.");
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

    /// Lets go of the sending of each message past taking back, its notice offering that no more: on its
    /// way, by the clock or sent now, or out of the outbox. `now` is the window's clock.
    fn forget_sent(&mut self, now: f64) {
        let store = &self.store;
        let past = self.history.forget(|change| match change {
            Change::Send(id) => !store.queued(*id).is_some_and(|queued| queued.phase.can_take_back()),
            Change::Mail(_) | Change::Calendar(_) => false,
        });
        for change in past {
            self.notices.past_undo(change, now);
        }
    }

    /// Keeps `report`, which came at `at`, in the outbox, and does what is left to do. Gives its
    /// account when the account's server is to be asked what changed.
    fn take_in(&mut self, report: Report, at: Timestamp) -> Option<AccountId> {
        let (id, account, is_news) = (report.id, report.account, report.is_news());
        match report.keep(&mut self.store, at) {
            Upshot::Settled => {}
            Upshot::Goes => self.start_on_their_way(vec![id]),
            Upshot::Waits => self.tell_failed(id),
            Upshot::Barred => self.tell_barred(account),
            Upshot::Uncopied(subject) => {
                self.tell_no_more(id);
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
            self.tell_sending(id, None);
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
        self.tell_no_more(id);
        self.store.arrived(id);
    }

    /// Opens the Outbox, in the sidebar's foot, wherever the person is.
    pub(crate) fn show_outbox(&mut self) {
        self.show_mail();
        shell::show_sidebar(self);
        outbox::open(self);
    }

    /// Opens `copy`, the message sent from `account` as it is in Sent now: that mailbox, when it is
    /// nowhere to be found.
    pub(crate) fn show_sent_copy(&mut self, account: AccountId, copy: Option<MessageId>) {
        self.show_mail();
        let copy = copy.map(|copy| self.store.goes_on_as(copy)).filter(|copy| self.store.message(*copy).is_some());
        match copy {
            Some(copy) => self.go_to(copy),
            None => self.show_sent(account),
        }
    }

    /// Shows `account`'s Sent, where a message that may have gone would be.
    pub(crate) fn show_sent(&mut self, account: AccountId) {
        match self.store.mailbox_with_role(account, MailboxRole::Sent) {
            Some(sent) => self.show_scope(Scope::Mailbox(sent.id)),
            None => self.show_scope(Scope::AllSent),
        }
    }

    /// Has the servers of messages `ids` asked for the step each is at: once the disk has them so, and not
    /// before ([`hand_over`](Self::hand_over), [`hold_back`](Self::hold_back)). Should Ore be cut off before
    /// they answer, it knows as it opens again what may have become of each: one that hadn't gone goes on,
    /// one that may have is asked after by its name, or waits for the person, and none goes twice as if it
    /// hadn't left.
    fn start_on_their_way(&mut self, ids: Vec<OutboxId>) {
        if ids.is_empty() {
            return;
        }
        self.save_changes();
        if !self.disk.note(ids.clone()) {
            self.hold_back(ids, "Ore can’t keep your mail on this computer.");
        }
    }

    /// Has the servers of messages `ids` asked for the step each is at. True when one couldn't be, and stands
    /// otherwise by it.
    pub(super) fn hand_over(&mut self, ids: Vec<OutboxId>) -> bool {
        ids.into_iter().fold(false, |moved, id| !self.ask_for(id, format::now()) | moved)
    }

    /// Asks no server for the step messages `ids` are at after all, for `why`: they are tried again later.
    pub(super) fn hold_back(&mut self, ids: Vec<OutboxId>, why: &str) {
        for id in ids {
            let Some(errand) = Errand::of(&self.store, id) else { continue };
            let report = errand.map(|errand| errand.failed(ServerError::Unavailable(why.to_owned())));
            self.take_in(report.unwrap_or_else(|report| report), format::now());
        }
    }

    /// Has the mailer ask the server of message `id`, in the outbox or out of it, for what is next for
    /// it at `at`. When it can't be asked (the message can't go as it reads, or nothing would send it
    /// now), what comes of that is taken in at once, and this is false.
    fn ask_for(&mut self, id: OutboxId, at: Timestamp) -> bool {
        let Some(errand) = Errand::of(&self.store, id) else { return true };
        let report = match errand {
            Ok(errand) => {
                // Never missing: an account removed takes its outbox with it.
                let Some(account) = self.store.account(errand.account) else { return true };
                match self.syncs.transport(account) {
                    Ok(transport) => {
                        self.mailer.run(Job { errand, transport });
                        return true;
                    }
                    Err(why) => errand.failed(why),
                }
            }
            Err(report) => report,
        };
        self.take_in(report, at);
        false
    }
}

#[cfg(test)]
pub(super) use tests::{OneQuiet, Server, note_from, noted};

#[cfg(test)]
mod tests;
