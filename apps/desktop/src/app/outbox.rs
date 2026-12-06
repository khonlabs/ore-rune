//! Sending mail. A message sent waits in the store's outbox, held a moment for the person to take
//! it back ([`App::send`]); once due, it is built and handed to its account's server through the
//! account's transport on a worker, one message at a time, in the order they were sent
//! ([`Mailer`]). What the server answered moves it on in the outbox: gone and filed in Sent, tried
//! again later, or waiting for the person, who sends it again, changes it or throws it away from
//! the Outbox. Once one went, its account's server is asked what changed: the copy it keeps in Sent
//! takes the place of the one filed here.

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ore_core::outbox::Failure;
use ore_core::selection::Event;
use ore_core::{
    AccountId, Draft, MailboxRole, OutboxId, OutgoingMessage, Phase, Scope, ServerError, Stamp, StoreError, Timestamp,
    display_subject,
};
use ore_feature_composer::{self as composer, Request};
use ore_feature_message_list as message_list;
use ore_mime::builder::{self, Purpose};
use ore_sync::{SendError, Transport};
use ore_ui::format;
use rune::{Tx, WakeKey};

use super::history::{Change, ChangeId};
use super::wake::Wake;
use super::{Notice, random_bytes};
use crate::App;

/// The wake that starts a message on its way once its hold ends or its next try is due.
const OUTBOX_DUE: WakeKey = WakeKey::new(3);

/// A message to hand over: message `id` of the outbox, from `account`, going as `message` says
/// through `transport`, its account's.
struct Job {
    id: OutboxId,
    account: AccountId,
    message: OutgoingMessage,
    stamp: Stamp,
    transport: Box<dyn Transport>,
}

/// What came of handing message `id`, from `account`, over: the Message-ID it went with, or why it
/// didn't go.
pub(crate) struct Handed {
    id: OutboxId,
    account: AccountId,
    went: Result<String, SendError>,
}

/// Hands messages to their servers on a worker, one at a time, in the order they came: a message
/// never overtakes one sent before it.
pub(crate) struct Mailer {
    queue: Arc<Mutex<Queue>>,
    done: Sender<Handed>,
    handed: Receiver<Handed>,
    /// How many messages given to it have yet to come back, handed over or not.
    out: usize,
    wake: Wake,
}

/// The messages waiting for the worker, and whether it is at work.
#[derive(Default)]
struct Queue {
    waiting: VecDeque<Job>,
    working: bool,
}

impl Mailer {
    pub(crate) fn new(wake: Wake) -> Self {
        let (done, handed) = mpsc::channel();
        Self { queue: Arc::default(), done, handed, out: 0, wake }
    }

    /// Hands `job` over once the messages before it have been, starting the worker if it isn't at
    /// work. When no worker can start, what came of it comes at once: a try that failed for now.
    fn send(&mut self, job: Job) {
        self.out += 1;
        let mut queue = lock(&self.queue);
        queue.waiting.push_back(job);
        if queue.working {
            return;
        }
        let worker = Worker { queue: self.queue.clone(), done: self.done.clone(), wake: self.wake.clone() };
        // The worker takes its first job once this lets go of the queue.
        match rune::task::spawn("ore-send", move || worker.run()) {
            Ok(()) => queue.working = true,
            Err(err) => {
                let why = ServerError::Unavailable(format!("Ore couldn’t start sending: {err}."));
                for job in queue.waiting.drain(..) {
                    let went = Err(SendError::TurnedBack(why.clone()));
                    // The receiving end is this one's own, so it is there to take it.
                    self.done.send(Handed { id: job.id, account: job.account, went }).ok();
                }
            }
        }
    }

    /// What came of the messages handed over since the last look.
    fn handed(&mut self) -> Vec<Handed> {
        let handed: Vec<Handed> = self.handed.try_iter().collect();
        self.out -= handed.len();
        handed
    }

    /// Whether every message given to it has come back, what came of it taken in.
    pub(crate) fn is_idle(&self) -> bool {
        self.out == 0
    }
}

/// Takes jobs off the queue, one at a time, until none are waiting.
struct Worker {
    queue: Arc<Mutex<Queue>>,
    done: Sender<Handed>,
    wake: Wake,
}

impl Worker {
    fn run(self) {
        while let Some(mut job) = self.next() {
            let built = builder::build(&job.message, Purpose::Transmission, job.stamp);
            let went = job.transport.send(&built).map(|()| built.message_id);
            // Sending fails only once the app has gone, and with it anyone to tell.
            if self.done.send(Handed { id: job.id, account: job.account, went }).is_err() {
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
        let hold = self.choices.undo_send;
        match self.store.queue(draft, stamp, now + hold) {
            Ok(id) if !hold.is_zero() => {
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
        let handed = self.mailer.handed();
        let came = !handed.is_empty();
        for Handed { id, account, went } in handed {
            match went {
                Ok(message_id) => {
                    self.store.delivered(id, &message_id, at);
                    self.refresh_account(account);
                }
                Err(error) => {
                    if error.wants_sign_in() {
                        self.refresh_account(account);
                    }
                    self.not_delivered(id, error.failure(), at);
                }
            }
        }
        let due = self.store.send_due(at);
        let started = !due.is_empty();
        for id in due {
            // On its way, it is past taking back.
            if let Some(change) = self.history.sent(id) {
                self.notices.withdraw(change, now);
            }
            self.hand_over(id, at);
        }
        if came || started {
            ore_feature_outbox::refresh(self);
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
            self.hand_over(id, format::now());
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

    /// Hands message `id`, on its way at `at`, to the mailer with its account's transport. When it
    /// can't be tried (it can't go as it reads, or nothing would send it now), the try fails at once.
    fn hand_over(&mut self, id: OutboxId, at: Timestamp) {
        let Some(queued) = self.store.queued(id) else { return };
        // Never missing: an account removed takes its outbox with it.
        let Some(account) = self.store.account(queued.account()) else { return };
        // The store took it only as it can go: a Settings change since could still leave it short.
        let message = queued
            .draft
            .outgoing(account)
            .map_err(|err| Failure::Refused(format!("It can’t go as it is: {}.", StoreError::Unsendable(err))));
        let stamp = queued.stamp;
        let account = account.clone();
        match message.and_then(|message| Ok((message, self.syncs.transport(&account)?))) {
            Ok((message, transport)) => self.mailer.send(Job { id, account: account.id, message, stamp, transport }),
            Err(failure) => self.not_delivered(id, failure, at),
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
