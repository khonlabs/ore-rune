//! A pass of keeping an account in step with its server: what comes after the job with the account's
//! worker, what that job's result does to it, and where the account stands once it ends.

use std::collections::VecDeque;
use std::mem;

use jiff::Timestamp;

use super::{Effect, Event, FULL_PASS_EVERY, Last, READ_AGAIN_AFTER, ServerError, State, TRY_AGAIN_AFTER, Task};

/// What comes after the job under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pass<T: Task> {
    /// The jobs to come, in order.
    pub plan: VecDeque<Job<T>>,
    pub(super) kind: Kind<T::Scope>,
    pub(super) order: Order,
    /// Requests came due during the job: they are handed over in their turn (`order`).
    pub(super) due: bool,
    /// A full pass this one doesn't make was asked for: it starts once this one ends.
    again: bool,
    pub(super) reach: Reach,
    /// The scopes this pass couldn't read, each with why.
    skipped: Vec<(T::Scope, ServerError)>,
    /// The scopes that couldn't be read lately, by the last full pass or one that stopped at them
    /// since ([`Self::passes_over`]).
    failing: Vec<T::Scope>,
}

/// One job of a pass, which the account's worker does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job<T> {
    /// Listing what the server has, to read each scope of it, what waits for a later try due at once
    /// first when in a `hurry`.
    List {
        hurry: bool,
    },
    /// Handing over the requests that are due.
    Perform,
    Task(T),
}

/// What a pass is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind<S> {
    /// Listing what the server has and reading every scope of it, any of which it has `answered` for.
    Full { answered: bool },
    /// Between full passes, handing over requests that came due or doing what was asked for, then
    /// resting as before: until `next`, the last full pass having ended as `last` says.
    Between { next: Timestamp, last: Last<S> },
}

/// When a pass hands over the requests that came due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Before its next job: the server has what changed here before it says how things stand there.
    HandOverFirst,
    /// Once its other jobs are done: handing over is what stopped the pass before.
    ReadFirst,
}

/// Whether the server is in reach, as far as a pass knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    /// It is: a full pass got to its end since it last wasn't.
    Held,
    /// It wasn't, or may not have been, and no full pass has got to its end since. `streak` is the
    /// failures that paused the account before the pass, while none of its jobs has gone well: one
    /// more like them pauses it for longer.
    Lost { streak: Option<Streak> },
    /// The way to it may have closed and opened again since the job under way was asked, perhaps
    /// over the way that closed: should that job find no server, it says nothing of the way there is
    /// now, which is tried soon ([`TRY_AGAIN_AFTER`]).
    Reopened,
    /// The person signed in again since the job under way was asked, perhaps with the credentials
    /// there were: should that job be turned down for those, it says nothing of the new ones, which
    /// are tried at once. Nor does it of the way there is, as when that [reopened](Self::Reopened).
    Renewed,
}

/// Failures of one kind in a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Streak {
    pub error: ServerError,
    pub failures: u32,
}

impl<T: Task> Job<T> {
    /// What starting it asks.
    pub(super) fn effect(&self) -> Effect<T> {
        match self {
            Self::List { hurry } => Effect::List { hurry: *hurry },
            Self::Perform => Effect::Perform,
            Self::Task(task) => task.effect(),
        }
    }

    pub fn task(&self) -> Option<&T> {
        match self {
            Self::Task(task) => Some(task),
            Self::List { .. } | Self::Perform => None,
        }
    }

    /// The scope it keeps in step ([`Task::scope`]).
    pub fn scope(&self) -> Option<&T::Scope> {
        self.task().and_then(Task::scope)
    }

    /// Whether it is something the person asked for, apart from keeping the scopes in step.
    pub fn is_asked(&self) -> bool {
        self.task().is_some_and(|task| task.scope().is_none())
    }
}

impl<T: Task> Pass<T> {
    /// A full pass, the server standing as `reach` says and the scopes `failing` lately. What waits
    /// for a later try is due at once with it when in a `hurry`.
    pub(super) fn full(hurry: bool, reach: Reach, failing: Vec<T::Scope>) -> Self {
        Self::new([Job::List { hurry }].into(), Kind::Full { answered: false }, reach, failing)
    }

    /// A pass between full passes, with nothing to do yet: the next is due at `next`, the last having
    /// ended as `last` says.
    pub(super) fn between(next: Timestamp, last: Last<T::Scope>) -> Self {
        let (reach, failing) = (last.reach(), last.failing());
        Self::new(VecDeque::new(), Kind::Between { next, last }, reach, failing)
    }

    fn new(plan: VecDeque<Job<T>>, kind: Kind<T::Scope>, reach: Reach, failing: Vec<T::Scope>) -> Self {
        Self { plan, kind, order: Order::HandOverFirst, due: false, again: false, reach, skipped: Vec::new(), failing }
    }

    /// This pass, taken out of the state it is about to leave.
    pub(super) fn take(&mut self) -> Self {
        mem::replace(self, Self::full(false, Reach::Held, Vec::new()))
    }

    /// Whether it lists what the server has and reads every scope of it, rather than coming between
    /// two passes that do.
    pub fn is_full(&self) -> bool {
        self.last().is_none()
    }

    /// How the last full pass ended, when this one comes after it and before the next.
    pub fn last(&self) -> Option<&Last<T::Scope>> {
        match &self.kind {
            Kind::Full { .. } => None,
            Kind::Between { last, .. } => Some(last),
        }
    }

    /// When the clock next means something to it: the next full pass comes due, unless one follows
    /// it already.
    pub(super) fn next_tick(&self) -> Option<Timestamp> {
        match &self.kind {
            Kind::Between { next, .. } if !self.again => Some(*next),
            Kind::Between { .. } | Kind::Full { .. } => None,
        }
    }

    /// Whether it has nothing to do.
    pub(super) fn is_empty(&self) -> bool {
        self.plan.is_empty() && !self.due && !self.again
    }

    /// Notes `event`, no result of a job's, for its turn: `under_way` is the job it comes during, or
    /// none before the pass begins.
    pub(super) fn note(&mut self, event: Event<T>, under_way: Option<&Job<T>>, now: Timestamp) {
        match event {
            Event::Tick => self.again |= self.next_tick().is_some_and(|next| next <= now),
            Event::Due => self.due = true,
            Event::Refresh => self.check_all(under_way),
            Event::Reconnect => {
                self.check_all(under_way);
                // The person signing in again says that, and more.
                if self.reach != Reach::Renewed {
                    self.reach = Reach::Reopened;
                }
            }
            Event::SignedIn => {
                self.check_all(under_way);
                self.reach = Reach::Renewed;
            }
            Event::Asked(ask) => T::plan(ask, self, under_way, now),
            Event::Listed(_) | Event::Performed | Event::Did(_) | Event::Failed(_) => {}
        }
    }

    /// A full pass is asked for: one follows this, unless it has yet to list what the server has, the
    /// job `under_way` coming first.
    pub fn check_all(&mut self, under_way: Option<&Job<T>>) {
        self.again |= !under_way.into_iter().chain(&self.plan).any(|job| matches!(job, Job::List { .. }));
    }

    /// `scope` couldn't be read, for `why`.
    pub fn skip(&mut self, scope: &T::Scope, why: ServerError) {
        self.skipped.push((scope.clone(), why));
    }

    /// `scope` was read up to the present: whatever kept it from being read before is over.
    pub fn has_read(&mut self, scope: &T::Scope) {
        self.skipped.retain(|(unread, _)| unread != scope);
        if let Kind::Between { last, .. } = &mut self.kind {
            last.read(scope);
        }
    }

    /// Whether `error`, `job`'s, is that of the scope it reads alone, though one like it stops
    /// everything: the server couldn't be reached as that was last read either, and answered since.
    pub(super) fn passes_over(&self, job: &Job<T>, error: &ServerError) -> bool {
        matches!(error, ServerError::Unavailable(_))
            && matches!(self.reach, Reach::Held | Reach::Lost { streak: None })
            && job.scope().is_some_and(|scope| self.failing.contains(scope))
    }

    /// Takes how `job` went, planning what that leads to. False when `result` isn't the job's own;
    /// the failure, when the pass can't go on without what failed.
    pub(super) fn took(&mut self, job: &Job<T>, result: Event<T>) -> Result<bool, ServerError> {
        let went = match (job, result) {
            (Job::List { .. }, Event::Listed(scopes)) => {
                // Each scope is to be read, those asked for meanwhile among them.
                self.plan.retain(|job| job.scope().is_none());
                self.plan.extend(scopes.into_iter().map(|scope| Job::Task(T::read(scope))));
                Ok(true)
            }
            (Job::Perform, Event::Performed) => Ok(true),
            (Job::List { .. } | Job::Perform, Event::Failed(error)) => Err(error),
            (Job::Task(task), Event::Failed(error)) => {
                if let Some(scope) = task.scope() {
                    self.answers(!error.stops_all());
                    self.skip(scope, error);
                }
                Ok(true)
            }
            (Job::Task(task), result) => {
                let took = task.took(result, self);
                if let Some(scope) = task.scope().filter(|_| took) {
                    self.answers(true);
                    // However much there is to read of it still, the server doesn't fail at it.
                    self.failing.retain(|failing| failing != scope);
                }
                Ok(took)
            }
            (Job::List { .. } | Job::Perform, _) => Ok(false),
        };
        // The server answered: whatever paused the account is over.
        if went != Ok(false) && self.reach != Reach::Held {
            self.reach = Reach::Lost { streak: None };
        }
        went
    }

    /// Notes whether the server `answers` for a scope.
    fn answers(&mut self, answers: bool) {
        if let Kind::Full { answered } = &mut self.kind {
            *answered |= answers;
        }
    }

    /// Goes on with its next job, or ends at `now` when none is left: where that leaves the account.
    pub(super) fn go_on(mut self, now: Timestamp) -> State<T> {
        let job = if self.due && (self.order == Order::HandOverFirst || self.plan.is_empty()) {
            self.due = false;
            Some(Job::Perform)
        } else {
            self.plan.pop_front()
        };
        let Some(job) = job else { return self.end(now, None) };
        // Asked from now on, it speaks for the way there is and the credentials there are.
        if matches!(self.reach, Reach::Reopened | Reach::Renewed) {
            self.reach = Reach::Lost { streak: None };
        }
        State::Working { job, pass: self }
    }

    /// Where `error`, a failure of `job` that stops everything, leaves the account at `now`.
    pub(super) fn stopped(mut self, job: &Job<T>, error: ServerError, now: Timestamp) -> State<T> {
        if self.reach == Reach::Renewed && error.wants_sign_in() {
            let failing = mem::take(&mut self.failing);
            return Self::full(true, Reach::Lost { streak: None }, failing).with(self.asked()).go_on(now);
        }
        if error == ServerError::NoCredentials {
            return State::SignedOut;
        }
        let stopped_at = job.scope().filter(|scope| !self.failing.contains(scope));
        self.failing.extend(stopped_at.cloned());
        let failures = match &self.reach {
            Reach::Reopened | Reach::Renewed if matches!(error, ServerError::Unavailable(_)) => 0,
            Reach::Lost { streak: Some(streak) } if streak.error.is_like(&error) => streak.failures + 1,
            Reach::Held | Reach::Lost { .. } | Reach::Reopened | Reach::Renewed => 1,
        };
        let pause = if failures == 0 { TRY_AGAIN_AFTER } else { error.pause_after(failures) };
        let order = if *job == Job::Perform { Order::ReadFirst } else { self.order };
        State::Paused { since: now, until: now + pause, error, failures, order, failing: self.failing }
    }

    /// Where the account stands once this pass ends at `now`, failed with `failure` or not: in
    /// another full pass when one was asked for or came due, resting otherwise. A server that wasn't in
    /// reach for any scope of a full pass is out of reach for the account, whatever it listed. What the person asked
    /// for that it didn't get to goes on in the full pass, or in a pass of its own. A scope the last
    /// full pass read, and this one couldn't, brings the next one sooner, and so does one this pass
    /// was to read and failed before it got to: the server may never say again that it changed. One
    /// that the last couldn't read either doesn't, so a scope that can't be read is tried at the pace
    /// of full passes.
    pub(super) fn end(mut self, now: Timestamp, failure: Option<ServerError>) -> State<T> {
        if let (Kind::Full { answered: false }, Some((_, error))) = (&self.kind, self.skipped.first()) {
            let (until, error) = (now + error.pause_after(1), error.clone());
            return State::Paused { since: now, until, error, failures: 1, order: self.order, failing: self.failing };
        }
        let mut soon = self.plan.iter().any(|job| job.scope().is_some());
        let asked = self.asked();
        let (next, last, reach) = match self.kind {
            Kind::Full { .. } => (now + FULL_PASS_EVERY, Last::Synced { at: now, skipped: self.skipped }, Reach::Held),
            Kind::Between { next, mut last } => {
                soon |= last.skip(self.skipped);
                (next, last, self.reach)
            }
        };
        if self.again || next <= now {
            return Self::full(true, reach, last.failing()).with(asked).go_on(now);
        }
        let next = if soon { next.min(now + READ_AGAIN_AFTER) } else { next };
        let last = failure.map_or(last, |why| Last::Failed { at: now, why });
        if asked.is_empty() { State::Resting { next, last } } else { Self::between(next, last).with(asked).go_on(now) }
    }

    /// What the person asked for that is still planned, taken out of the plan.
    fn asked(&mut self) -> VecDeque<Job<T>> {
        mem::take(&mut self.plan).into_iter().filter(Job::is_asked).collect()
    }

    /// It with `jobs` planned after its own.
    fn with(mut self, jobs: VecDeque<Job<T>>) -> Self {
        self.plan.extend(jobs);
        self
    }
}
