//! Sending mail. A message sent waits in the store's outbox, held a moment for the person to take
//! it back ([`App::send`]); once due, it is built and handed to its account's server on a worker,
//! one message at a time, in the order they were sent ([`Mailer`]). What the server answered moves
//! it on in the outbox: gone and filed in Sent, tried again later, or waiting for the person, who
//! sends it again, changes it or throws it away from the Outbox.

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ore_core::outbox::Failure;
use ore_core::selection::Event;
use ore_core::{
    Account, AccountId, Draft, MailboxRole, OutboxId, Phase, Provider, Scope, Stamp, StoreError, Timestamp,
    display_subject,
};
use ore_feature_composer::{self as composer, Request};
use ore_feature_message_list as message_list;
use ore_mime::builder::{self, Built, Purpose};
use ore_ui::format;
use rune::{Tx, WakeKey};

use super::history::{Change, ChangeId};
use super::wake::Wake;
use super::{Notice, random_bytes};
use crate::App;

/// How long a message sent is held for the person to take it back, until Settings let them choose.
pub(crate) const UNDO_SEND: Duration = Duration::from_secs(5);

/// The wake that starts a message on its way once its hold ends or its next try is due.
const OUTBOX_DUE: WakeKey = WakeKey::new(3);

/// What hands a built message to its account's server: [`Providers`], or a stand-in.
pub(crate) trait Transport: Send + Sync {
    /// Hands `message` to `account`'s server, or says why the server didn't take it.
    fn send(&self, account: &Account, message: &Built) -> Result<(), Failure>;
}

/// Each account's own server, by its provider. The demo's mail goes nowhere: it is taken at once.
pub(crate) struct Providers;

impl Transport for Providers {
    fn send(&self, account: &Account, _: &Built) -> Result<(), Failure> {
        match account.provider {
            Provider::Demo => Ok(()),
            other => Err(Failure::Refused(format!("Ore can’t send from {} accounts yet.", other.name()))),
        }
    }
}

/// A message to hand over: message `id` of the outbox, from `account`.
struct Job {
    id: OutboxId,
    account: Account,
    draft: Draft,
    stamp: Stamp,
}

/// What came of handing message `id` over: the Message-ID it went with, or why it didn't go.
pub(crate) struct Handed {
    id: OutboxId,
    went: Result<String, Failure>,
}

/// Hands messages to their servers on a worker, one at a time, in the order they came: a message
/// never overtakes one sent before it.
pub(crate) struct Mailer {
    transport: Arc<dyn Transport>,
    queue: Arc<Mutex<Queue>>,
    done: Sender<Handed>,
    handed: Receiver<Handed>,
    wake: Wake,
}

/// The messages waiting for the worker, and whether it is at work.
#[derive(Default)]
struct Queue {
    waiting: VecDeque<Job>,
    working: bool,
}

impl Mailer {
    pub(crate) fn new(transport: Arc<dyn Transport>, wake: Wake) -> Self {
        let (done, handed) = mpsc::channel();
        Self { transport, queue: Arc::default(), done, handed, wake }
    }

    /// Hands `job` over once the messages before it have been, starting the worker if it isn't at
    /// work. When no worker can start, what came of it comes at once: a try that failed for now.
    fn send(&self, job: Job) {
        let mut queue = lock(&self.queue);
        queue.waiting.push_back(job);
        if queue.working {
            return;
        }
        let worker = Worker {
            transport: self.transport.clone(),
            queue: self.queue.clone(),
            done: self.done.clone(),
            wake: self.wake.clone(),
        };
        // The worker takes its first job once this lets go of the queue.
        match rune::task::spawn("ore-send", move || worker.run()) {
            Ok(()) => queue.working = true,
            Err(err) => {
                let why = format!("Ore couldn’t start sending: {err}.");
                for job in queue.waiting.drain(..) {
                    // The receiving end is this one's own, so it is there to take it.
                    self.done.send(Handed { id: job.id, went: Err(Failure::Later(why.clone())) }).ok();
                }
            }
        }
    }

    /// What came of the messages handed over since the last look.
    fn handed(&self) -> impl Iterator<Item = Handed> + '_ {
        self.handed.try_iter()
    }

    /// Whether every message given to it has been handed over.
    pub(crate) fn is_idle(&self) -> bool {
        let queue = lock(&self.queue);
        !queue.working && queue.waiting.is_empty()
    }
}

/// Takes jobs off the queue, one at a time, until none are waiting.
struct Worker {
    transport: Arc<dyn Transport>,
    queue: Arc<Mutex<Queue>>,
    done: Sender<Handed>,
    wake: Wake,
}

impl Worker {
    fn run(self) {
        while let Some(job) = self.next() {
            let went = hand_over(self.transport.as_ref(), &job);
            // Sending fails only once the app has gone, and with it anyone to tell.
            if self.done.send(Handed { id: job.id, went }).is_err() {
                return;
            }
            self.wake.wake();
        }
    }

    /// The next job; `None` when none is waiting, this worker then no longer at work.
    fn next(&self) -> Option<Job> {
        let mut queue = lock(&self.queue);
        let job = queue.waiting.pop_front();
        queue.working = job.is_some();
        job
    }
}

/// Builds `job`'s message as it goes out and hands it to its server, giving its Message-ID.
fn hand_over(transport: &dyn Transport, job: &Job) -> Result<String, Failure> {
    // The store took it only as it can go: a Settings change since could still leave it short.
    let outgoing = job
        .draft
        .outgoing(&job.account)
        .map_err(|err| Failure::Refused(format!("It can’t go as it is: {}.", StoreError::Unsendable(err))))?;
    let built = builder::build(&outgoing, Purpose::Transmission, job.stamp);
    transport.send(&job.account, &built)?;
    Ok(built.message_id)
}

/// The queue, also after the worker panicked holding it: each change to it is a single step.
fn lock(queue: &Mutex<Queue>) -> MutexGuard<'_, Queue> {
    queue.lock().unwrap_or_else(PoisonError::into_inner)
}

impl App {
    /// Sends `draft`, kept in Drafts just before: it leaves Drafts for the outbox, held for the
    /// person to take back with the notice's Undo or ⌘Z, then goes. Refused, it stays in Drafts.
    pub(crate) fn send(&mut self, draft: Draft) {
        let now = format::now();
        let stamp = Stamp { date: now, unique: u128::from_le_bytes(random_bytes()) };
        let fallback = self.selection.fallback(&message_list::rows(self));
        match self.store.queue(draft, stamp, now + self.undo_send) {
            Ok(id) if !self.undo_send.is_zero() => {
                let change = self.history.record(Change::Send(id));
                self.notices.say(Notice::Sending { change });
            }
            Ok(_) => {}
            Err(err) => self.tell(format!("Couldn’t send your message: {err}. It’s still in Drafts.")),
        }
        self.choose(Event::Changed { fallback });
    }

    /// Takes back message `id`, sent as `change`, while it is held: the notice closes, and the
    /// message goes back to Drafts and opens again for the person to go on with.
    pub(crate) fn unsend(&mut self, id: OutboxId, change: ChangeId, now: f64) {
        self.notices.withdraw(change, now);
        match self.store.take_back(id) {
            Some(draft) => self.reopen(draft),
            None => self.tell("Your message was already on its way, so it couldn’t be taken back.".to_owned()),
        }
    }

    /// Takes in what came of the messages handed over, then starts those due on their way, and
    /// wakes the window when the next is due. `now` is the window's clock. True when the outbox
    /// changed.
    pub(crate) fn poll_outbox(&mut self, now: f64, tx: &mut Tx) -> bool {
        let at = format::now();
        let handed: Vec<Handed> = self.mailer.handed().collect();
        let came = !handed.is_empty();
        for Handed { id, went } in handed {
            match went {
                Ok(message_id) => {
                    self.store.delivered(id, &message_id, at);
                }
                Err(failure) => self.not_delivered(id, failure, at),
            }
        }
        if came {
            ore_feature_outbox::refresh(self);
        }
        let due = self.store.send_due(at);
        let started = !due.is_empty();
        for id in due {
            // On its way, it is past taking back.
            if let Some(change) = self.history.sent(id) {
                self.notices.withdraw(change, now);
            }
            self.hand_over(id);
        }
        match self.store.outbox_due() {
            Some(due) => tx.wake_at_key(OUTBOX_DUE, now + at.duration_until(due).as_secs_f64().max(0.0)),
            None => tx.cancel_wake(OUTBOX_DUE),
        }
        came || started
    }

    /// Sends message `id` again now, its tries having failed: the Outbox's Send Again or Try Now.
    pub(crate) fn send_now(&mut self, id: OutboxId) {
        if self.store.send_now(id) {
            self.hand_over(id);
        }
    }

    /// Takes message `id` out of the Outbox, its tries having failed, back to Drafts, and opens it
    /// for the person to change.
    pub(crate) fn edit_unsent(&mut self, id: OutboxId) {
        if let Some(draft) = self.store.withdraw(id) {
            self.reopen(draft);
        }
    }

    /// Throws message `id` away, its tries having failed: the Outbox's Discard.
    pub(crate) fn discard_unsent(&mut self, id: OutboxId) {
        self.store.withdraw(id);
    }

    /// Shows `account`'s Sent, where a message that may have gone would be.
    pub(crate) fn show_sent(&mut self, account: AccountId) {
        match self.store.mailbox_with_role(account, MailboxRole::Sent) {
            Some(sent) => self.open_scope(Scope::Mailbox(sent.id)),
            None => self.open_scope(Scope::AllSent),
        }
    }

    /// Hands message `id`, on its way, to the mailer.
    fn hand_over(&mut self, id: OutboxId) {
        let Some(queued) = self.store.queued(id) else { return };
        let job = self.store.account(queued.account()).map(|account| Job {
            id,
            account: account.clone(),
            draft: queued.draft.clone(),
            stamp: queued.stamp,
        });
        match job {
            Some(job) => self.mailer.send(job),
            // Its account went while it waited: it waits for the person, who can still keep it.
            None => self.not_delivered(id, Failure::Refused("Its account is gone.".to_owned()), format::now()),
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

    /// Puts `draft` back in Drafts and opens it in a composer.
    fn reopen(&mut self, draft: Draft) {
        match self.store.save_draft(draft, None, format::now()) {
            Ok(message) => {
                composer::open(self, Request::Edit(message));
            }
            Err(err) => self.tell(format!("Couldn’t put your message back in Drafts: {err}.")),
        }
    }
}

#[cfg(test)]
mod tests;
