//! Sending mail. A message sent waits in the store's outbox, held a moment for the person to take
//! it back ([`App::send`]), or until the time the person scheduled it for ([`App::schedule`]);
//! once due, it is built and handed to its account's server through the account's transport on the
//! account's worker, one message at a time, in the order they were sent ([`Mailer`]). What the
//! server answered moves it on in the outbox: gone and filed in Sent, tried again later or once the
//! server is reached again, or waiting for the person, who sends it again, changes it or throws it
//! away from the Outbox. Once one went, its account's server is asked what changed: the copy it keeps in Sent
//! takes the place of the stand-in filed here. A server that keeps no copy of what it sends, as SMTP
//! keeps none, has the copy filed in its Sent by the same worker, tried again later while what
//! stops it passes, and given up, with a word to the person, when the server won't take it.

use std::collections::HashMap;
use std::panic::{self, AssertUnwindSafe};
use std::time::Duration;

use ore_core::outbox::Failure;
use ore_core::selection::Event;
use ore_core::{
    Account, AccountId, Draft, MailboxRole, OutboxId, OutgoingMessage, Phase, Receipt, RemoteMailboxId, Scope,
    ServerError, Stamp, StoreError, Timestamp, display_subject,
};
use ore_feature_composer as composer;
use ore_feature_message_list as message_list;
use ore_mime::builder::{self, Purpose};
use ore_sync::{SendError, Transport};
use ore_ui::format;
use rune::time::Instant;
use rune::{Tx, WakeKey};

use super::history::{Change, ChangeId};
use super::sync::Syncs;
use super::wake::Wake;
use super::workers::Workers;
use super::{Notice, stamp};
use crate::App;

/// The wake that starts a message on its way once its hold ends or its next try is due.
const OUTBOX_DUE: WakeKey = WakeKey::new(3);

/// The longest closing waits for the messages on their way to be handed to their servers.
const CLOSE_WAIT: Duration = Duration::from_secs(10);

/// What to do with message `id` of the outbox, from `account`, going as `message` says, stamped
/// `stamp`, through `transport`, its account's.
struct Job {
    id: OutboxId,
    account: AccountId,
    message: OutgoingMessage,
    stamp: Stamp,
    task: Task,
    transport: Box<dyn Transport>,
}

impl Job {
    /// Builds its message, the same bytes each time from its one stamp, so the copy filed is the
    /// message that went, and hands it to the server.
    fn hand_over(&mut self) -> Came {
        let built = builder::build(&self.message, Purpose::Transmission, self.stamp);
        match &self.task {
            Task::Send => {
                let sent = self.transport.send(&built);
                Came::Sent(sent.map(|kept_as| Receipt { message_id: built.message_id, kept_as }))
            }
            Task::File(sent) => Came::Filed(self.transport.file_sent(&built, sent)),
        }
    }
}

/// What a job does with its message.
enum Task {
    /// Hands it to the server to deliver.
    Send,
    /// Files the copy of it, which went, in the account's Sent on its server, by its name there.
    File(RemoteMailboxId),
}

impl Task {
    /// What came of it when `why` kept it from being tried.
    fn failed(&self, why: ServerError) -> Came {
        match self {
            Self::Send => Came::Sent(Err(SendError::TurnedBack(why))),
            Self::File(_) => Came::Filed(Err(why)),
        }
    }

    /// What came of it when it stopped partway for a problem of Ore's: a message may have gone.
    fn lost(&self) -> Came {
        let why = "Ore ran into a problem on the way.".to_owned();
        match self {
            Self::Send => Came::Sent(Err(SendError::Uncertain(why))),
            Self::File(_) => Came::Filed(Err(ServerError::Refused(why))),
        }
    }
}

/// What came of a job for message `id`, from `account`.
pub(crate) struct Handed {
    id: OutboxId,
    account: AccountId,
    came: Came,
}

enum Came {
    /// It was sent: what its server said as it took it, or why it didn't go.
    Sent(Result<Receipt, SendError>),
    /// Its copy was filed in Sent on the server, or why it wasn't.
    Filed(Result<(), ServerError>),
}

/// Hands messages to their servers, and files their copies, on a worker for each account: one at a
/// time for the account, in the order they came, so a message never overtakes one sent before it
/// from its account. A server slow to answer, or one that never finishes answering until the
/// connection gives up, holds back its own account's mail alone.
pub(crate) struct Mailer {
    /// Each account's worker, made when the account first sends.
    accounts: HashMap<AccountId, Workers<Job, Handed>>,
    /// What came of the jobs no worker could start for: tries that failed for now.
    unstarted: Vec<Handed>,
    /// How many of the messages given to it from each account have yet to come back, handed over
    /// or not.
    out: HashMap<AccountId, usize>,
    wake: Wake,
}

impl Mailer {
    pub(crate) fn new(wake: Wake) -> Self {
        Self { accounts: HashMap::new(), unstarted: Vec::new(), out: HashMap::new(), wake }
    }

    /// Hands `job` over on its account's worker, once the messages before it from the account
    /// have been. When no worker can start, what came of it comes with the next look, at once: a
    /// try that failed for now.
    fn send(&mut self, job: Job) {
        *self.out.entry(job.account).or_default() += 1;
        let wake = &self.wake;
        let worker = self.accounts.entry(job.account).or_insert_with(|| Workers::new("ore-send", 1, wake.clone(), run));
        if let Err(job) = worker.ask(job) {
            let why = ServerError::Unavailable("Ore couldn’t start sending.".to_owned());
            self.unstarted.push(Handed { id: job.id, account: job.account, came: job.task.failed(why) });
            self.wake.wake();
        }
    }

    /// What came of the messages handed over since the last look.
    fn handed(&mut self) -> Vec<Handed> {
        let mut handed = std::mem::take(&mut self.unstarted);
        for worker in self.accounts.values() {
            handed.extend(worker.finished());
        }
        self.came_back(&handed);
        handed
    }

    /// What came of every message given to it, waiting until `deadline` for those still out: the
    /// window is closing, with no later look. Those that haven't come back by then are left on
    /// their way.
    fn finish(&mut self, deadline: Instant) -> Vec<Handed> {
        let mut handed = self.handed();
        let mut waited = Vec::new();
        for (account, worker) in &self.accounts {
            let out = self.out.get(account).copied().unwrap_or_default();
            waited.extend((0..out).map_while(|_| worker.wait(deadline)));
        }
        self.came_back(&waited);
        handed.append(&mut waited);
        handed
    }

    /// Counts `handed` back in.
    fn came_back(&mut self, handed: &[Handed]) {
        for Handed { account, .. } in handed {
            if let Some(out) = self.out.get_mut(account) {
                *out -= 1;
            }
        }
    }

    /// Whether every message given to it has come back, what came of it taken in.
    pub(crate) fn is_idle(&self) -> bool {
        self.out.values().all(|&out| out == 0)
    }
}

/// Does `job` on its account's worker. A problem of Ore's with one message is what came of that one:
/// the worker goes on with those after it.
fn run(mut job: Job) -> Handed {
    let came = panic::catch_unwind(AssertUnwindSafe(|| job.hand_over())).unwrap_or_else(|_| job.task.lost());
    Handed { id: job.id, account: job.account, came }
}

impl App {
    /// Sends `draft`: it leaves Drafts for the outbox, held for the person to take back with the
    /// notice's Undo or ⌘Z, then goes. Refused, it opens again.
    pub(crate) fn send(&mut self, draft: Draft) {
        let now = format::now();
        let stamp = stamp(now);
        let fallback = self.selection.fallback(&message_list::chosen_rows(self));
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
        self.choose(Event::Changed { fallback });
    }

    /// Schedules `draft` to be sent at `at`: it leaves Drafts for the outbox, where the Outbox lists
    /// it until then, and a notice says when it goes, its Undo or ⌘Z putting it back in Drafts.
    /// Refused, it opens again.
    pub(crate) fn schedule(&mut self, draft: Draft, at: Timestamp) {
        let now = format::now();
        let fallback = self.selection.fallback(&message_list::chosen_rows(self));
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
        self.choose(Event::Changed { fallback });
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

    /// Ore is closing, and no one is left to take back what is held: it goes now, rather than when
    /// Ore opens again, maybe days later. Closing waits up to [`CLOSE_WAIT`] for what is on its
    /// way, so what came of it is kept: a message the server took is in Sent when Ore opens again,
    /// not said to have maybe been sent, and in Sent on its server, where Ore files the copy. One
    /// that hasn't come back by then waits for the person, as one Ore closed in the middle of
    /// always does, and a copy not filed by then is filed when Ore opens again.
    pub(crate) fn finish_sending(&mut self) {
        self.finish_sending_by(rune::time::now() + CLOSE_WAIT);
    }

    /// [`App::finish_sending`], waiting until `deadline`.
    fn finish_sending_by(&mut self, deadline: Instant) {
        let held = self.store.send_held();
        self.start_on_their_way(held);
        let noted = self.disk.noted_by(deadline);
        self.hand_over(noted);
        self.take_in_by(deadline);
        self.file_due_copies(format::now());
        self.take_in_by(deadline);
    }

    /// Takes in what comes of every job handed over until `deadline`. Their servers are asked what
    /// changed when Ore opens again.
    fn take_in_by(&mut self, deadline: Instant) {
        for handed in self.mailer.finish(deadline) {
            self.take_in(handed, format::now());
        }
    }

    /// Hands over each copy due at `at` to be filed in Sent.
    fn file_due_copies(&mut self, at: Timestamp) {
        for id in self.store.file_due(at) {
            self.file_copy(id, at);
        }
    }

    /// Takes in what came of the jobs handed over. True when something did.
    pub(crate) fn take_handed(&mut self) -> bool {
        let at = format::now();
        let handed = self.mailer.handed();
        let came = !handed.is_empty();
        for handed in handed {
            if let Some(account) = self.take_in(handed, at) {
                self.refresh_account(account);
            }
        }
        came
    }

    /// Starts the messages due on their way, and the copies due to be filed: once syncing has moved
    /// on, which makes what waited for a server due as it is reached again. `now` is the window's
    /// clock. True when a message started.
    pub(crate) fn start_due(&mut self, now: f64) -> bool {
        let at = format::now();
        let due = self.store.send_due(at);
        let started = !due.is_empty();
        self.start_on_their_way(due);
        self.forget_sent(now);
        self.file_due_copies(at);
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

    /// Keeps what came of `handed` at `at` in the outbox. Gives its account when the account's
    /// server is to be asked what changed: it took the message or its copy, or wants the person to
    /// sign in again.
    fn take_in(&mut self, Handed { id, account, came }: Handed, at: Timestamp) -> Option<AccountId> {
        let changed = match came {
            Came::Sent(Ok(receipt)) => {
                self.went(id, &receipt, at);
                true
            }
            Came::Sent(Err(error)) => {
                let sign_in = error.wants_sign_in();
                self.not_delivered(id, error.failure(), at);
                sign_in
            }
            Came::Filed(Ok(())) => {
                self.store.copy_filed(id);
                true
            }
            Came::Filed(Err(error)) => {
                self.copy_not_filed(id, &error, at);
                error.wants_sign_in()
            }
        };
        changed.then_some(account)
    }

    /// Files message `id`, which its server took at `at` as `receipt` says, in Sent, telling the
    /// person when its account has none to keep a copy in.
    fn went(&mut self, id: OutboxId, receipt: &Receipt, at: Timestamp) {
        let subject = self.store.queued(id).map(|queued| display_subject(&queued.draft.subject).to_owned());
        if self.store.delivered(id, receipt, at).is_none()
            && let Some(subject) = subject
        {
            self.tell(format!("“{subject}” was sent. Its account has no Sent mailbox, so no copy of it was kept."));
        }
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
        let Some(queued) = self.store.queued(id) else { return };
        let Some(account) = self.store.account(queued.account()) else { return };
        let message_id = builder::message_id(&queued.draft.filed(account), queued.stamp);
        self.store.arrived(id, message_id);
    }

    /// Shows `account`'s Sent, where a message that may have gone would be.
    pub(crate) fn show_sent(&mut self, account: AccountId) {
        match self.store.mailbox_with_role(account, MailboxRole::Sent) {
            Some(sent) => self.show_scope(Scope::Mailbox(sent.id)),
            None => self.show_scope(Scope::AllSent),
        }
    }

    /// Starts messages `ids` on their way: to the disk first, and once it has them as going, to
    /// their servers ([`hand_over`](Self::hand_over)). Should Ore be cut off before those answer,
    /// they wait for the person when it opens again, as they may have arrived, and never go twice
    /// as if they hadn't left.
    fn start_on_their_way(&mut self, ids: Vec<OutboxId>) {
        if ids.is_empty() {
            return;
        }
        self.save_changes();
        if !self.disk.note(ids.clone()) {
            self.hand_over(ids);
        }
    }

    /// Hands messages `ids`, on their way, to the mailer to send.
    pub(super) fn hand_over(&mut self, ids: Vec<OutboxId>) {
        for id in ids {
            self.try_to_send(id, format::now());
        }
    }

    /// Hands message `id` to the mailer to send at `at`. When it can't be tried (it can't go as it
    /// reads, or nothing would send it now), the try fails at once.
    fn try_to_send(&mut self, id: OutboxId, at: Timestamp) {
        let Some(queued) = self.store.queued(id) else { return };
        // Never missing: an account removed takes its outbox with it.
        let Some(account) = self.store.account(queued.account()) else { return };
        // The store took it only as it can go: a Settings change since could still leave it short.
        let message = queued
            .draft
            .outgoing(account)
            .map_err(|err| ServerError::Refused(format!("It can’t go as it is: {}.", StoreError::Unsendable(err))));
        match message.and_then(|message| job(&mut self.syncs, account, id, message, queued.stamp, Task::Send)) {
            Ok(job) => self.mailer.send(job),
            Err(why) => self.not_delivered(id, SendError::TurnedBack(why).failure(), at),
        }
    }

    /// Hands the copy of message `id`, which went, to the mailer to file in its account's Sent on
    /// the server, as asked at `at`. When it can't be tried, the try fails at once.
    fn file_copy(&mut self, id: OutboxId, at: Timestamp) {
        let Some(copy) = self.store.sent_copy(id) else { return };
        // Never missing: an account removed takes its copies with it.
        let Some(account) = self.store.account(copy.account()) else { return };
        let sent = self.store.mailbox_with_role(account.id, MailboxRole::Sent).and_then(|sent| sent.remote.clone());
        let sent = sent.ok_or_else(|| ServerError::Refused("The server no longer lists a Sent mailbox.".to_owned()));
        // It went: whatever changed in Settings since, this is the message that did.
        let message = copy.draft.filed(account);
        match sent.and_then(|sent| job(&mut self.syncs, account, id, message, copy.stamp, Task::File(sent))) {
            Ok(job) => self.mailer.send(job),
            Err(why) => self.copy_not_filed(id, &why, at),
        }
    }

    /// Notes that filing message `id`'s copy in Sent failed at `at` for `error`, telling the person
    /// when it was given up: the copy filed here stays here alone.
    fn copy_not_filed(&mut self, id: OutboxId, error: &ServerError, at: Timestamp) {
        if let Some(copy) = self.store.copy_not_filed(id, error, at) {
            let subject = display_subject(&copy.draft.subject);
            self.tell(format!("“{subject}” was sent, but its copy couldn’t be kept in Sent on the server. {error}"));
        }
    }

    /// Notes that a try of message `id` failed at `at`, telling the person when it waits for them.
    fn not_delivered(&mut self, id: OutboxId, failure: Failure, at: Timestamp) {
        if !self.store.not_delivered(id, failure, at) {
            return;
        }
        let Some(queued) = self.store.queued(id) else { return };
        let subject = display_subject(&queued.draft.subject);
        match queued.phase {
            Phase::Unsent { maybe_sent: true, .. } => {
                self.tell(format!("“{subject}” may not have been sent. It waits in the Outbox."))
            }
            Phase::Unsent { .. } => self.tell(format!("Couldn’t send “{subject}”. It waits in the Outbox.")),
            // Tried again on its own; the Outbox shows it waiting.
            _ => {}
        }
    }
}

/// The job that does `task` with `message`, `id` of `account`'s, stamped `stamp`, through the
/// account's transport; or why it can't be tried: nothing would send it now.
fn job(
    syncs: &mut Syncs,
    account: &Account,
    id: OutboxId,
    message: OutgoingMessage,
    stamp: Stamp,
    task: Task,
) -> Result<Job, ServerError> {
    let transport = syncs.transport(account)?;
    Ok(Job { id, account: account.id, message, stamp, task, transport })
}

#[cfg(test)]
mod tests;
