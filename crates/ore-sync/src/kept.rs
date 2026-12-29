//! What keeping an account's mail in step and keeping its calendars have in common, for whoever runs
//! them: a state machine of passes ([`ore_core::sync`]) moved on by the clock, by the person and by what
//! a worker did, and a store that says what to ask the server next and takes what it answers.

use ore_core::sync::{Event, State, Task};
use ore_core::{AccountId, ServerError, Timestamp};

/// One account's mail ([`Syncing`](crate::Syncing)), or its calendars
/// ([`calendar::Syncing`](crate::calendar::Syncing)), kept in step with its server.
pub trait Kept: Sized + 'static {
    /// What its passes do of their own.
    type Task: Task;
    /// Where what the server has is kept, and what it is yet to be asked.
    type Store;
    /// What asks the server: its worker holds it.
    type Session: ?Sized + Send + 'static;
    /// One thing for the worker to do.
    type Job: Send + 'static;
    /// What came of a job.
    type Done: Send + 'static;
    /// What the store took of it that the app acts on.
    type News: Default;

    /// `account`'s as Ore opens, its first full pass due at `now`.
    fn new(account: AccountId, now: Timestamp) -> Self;

    fn state(&self) -> &State<Self::Task>;

    /// When the first of the requests for its server that wait in `store` is due.
    fn requests_due(&self, store: &Self::Store) -> Option<Timestamp>;

    /// Moves it on by `event` at `now`, doing what the step asks of the store. The job for the
    /// worker, when one starts.
    fn handle(&mut self, store: &mut Self::Store, event: Event<Self::Task>, now: Timestamp) -> Option<Self::Job>;

    /// Does `job` through `session`: the worker's part.
    fn run(session: &mut Self::Session, job: Self::Job) -> Self::Done;

    /// Takes what the worker did into the store at `now`, then moves on.
    fn finished(&mut self, store: &mut Self::Store, done: Self::Done, now: Timestamp) -> Turn<Self>;

    /// Its worker stopped at `now`, `why` saying so for the person, and the job it was at is gone. What
    /// that asked the server for is asked again later, and what the person waits for ends. Another
    /// worker goes on from here with a full pass ([`State::restarted`]).
    fn lost_worker(&mut self, store: &mut Self::Store, why: ServerError, now: Timestamp);

    /// When it next looks at what changed on its own between full passes, `None` when it doesn't: a
    /// server that says what changes, or that is asked beside it, needs no looks.
    fn next_look(&self) -> Option<Timestamp> {
        None
    }

    /// Looks at what changed at `now`, a look having come due ([`Self::next_look`]). The job for the
    /// worker, when one starts.
    fn look(&mut self, _store: &mut Self::Store, _now: Timestamp) -> Option<Self::Job> {
        None
    }

    /// When it next has something to do on its own: a full pass, a look or requests come due, a pause
    /// ends. None while only a job's result or the person moves it on.
    fn next_wake(&self, store: &Self::Store) -> Option<Timestamp> {
        let due = if self.state().heeds_due() { self.requests_due(store) } else { None };
        self.state().next_tick().into_iter().chain(due).chain(self.next_look()).min()
    }

    /// The clock reached `now`: requests come due are handed over, a full pass come due starts, a
    /// pause ends, a look come due is taken. The job for the worker, when one starts.
    fn wake(&mut self, store: &mut Self::Store, now: Timestamp) -> Option<Self::Job> {
        // A job started for requests due leaves a pass under way, which a tick starts no other in.
        let job = if self.is_due(store, now) { self.handle(store, Event::Due, now) } else { None };
        let job = job.or_else(|| self.handle(store, Event::Tick, now));
        let looks = job.is_none() && self.next_look().is_some_and(|next| next <= now);
        if looks { self.look(store, now) } else { job }
    }

    /// Whether `store` has requests due at `now` that the state machine is to hear of.
    fn is_due(&self, store: &Self::Store, now: Timestamp) -> bool {
        self.state().heeds_due() && self.requests_due(store).is_some_and(|due| due <= now)
    }
}

/// What taking in what a worker did came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn<S: Kept> {
    /// The job for the worker, when one starts.
    pub job: Option<S::Job>,
    pub news: S::News,
}
