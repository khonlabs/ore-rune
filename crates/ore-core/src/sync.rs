//! Keeping what an account has here in step with its server: when Ore lists what the server has,
//! hands it what changed here and reads what changed there, and what it does when the server can't be
//! reached or won't let Ore in. One state machine, [`step`], keeps an account's mail ([`mail`]), and
//! another of the same kind its calendars (`ore_calendar::sync`), apart from each other: a calendar
//! service that fails stops only the calendars. Whoever keeps one runs what each step asks
//! ([`Effect`]): the talking on a worker of its own, the applying in the store. It then tells the
//! machine how that went ([`Event`]).
//!
//! The work comes in *passes* ([`Pass`]), one job at a time. A full pass lists what the server has,
//! its *scopes* (the parts that are read each on its own: the mailboxes, the calendars), then reads
//! each in the order listed. One comes [`FULL_PASS_EVERY`], when the person asks, and when the way to
//! the server may have opened again. Changes made here go to the server as they come due: before the
//! next job of a pass, or in a short pass of their own between full passes. So does what is asked for
//! meanwhile ([`Event::Asked`]), each kind in its own place. What a pass does beside listing and
//! handing over, and what may be asked of it, is where mail and calendars differ: that is a [`Task`].
//!
//! A failure of one thing (a scope the server won't read) lets the pass go on. One that stops
//! everything (no connection, too many requests, a sign-in turned down) pauses the account, longer
//! each time in a row. The way to the server opening again starts that count afresh
//! ([`Event::Reconnect`]), as does the person signing in again ([`Event::SignedIn`]).
//!
//! Handing over goes before reading, so that the server has what changed here before it says how
//! things stand there. Where handing over is what stopped everything, the pass after reads first and
//! hands over last ([`Order`]): one change a server keeps failing at never keeps from the person what
//! is new there.

use std::fmt::Debug;
use std::iter;

use jiff::{SignedDuration, Timestamp};

pub use pass::{Job, Order, Pass};
pub use server_error::ServerError;

use pass::{Kind, Reach, Streak};

pub mod mail;
mod pass;
mod server_error;

/// How long after a full pass ends the next one starts, unless something brings it sooner.
pub const FULL_PASS_EVERY: SignedDuration = SignedDuration::from_mins(5);

/// How long after a failure a server is tried again when the way to it may have opened meanwhile:
/// time for the network to come up, and the most often a server that is down is tried however often
/// the way seems to open.
pub const TRY_AGAIN_AFTER: SignedDuration = SignedDuration::from_secs(5);

/// How soon a full pass comes after a scope that was to be read between full passes couldn't be, or
/// wasn't as the pass failed first: the server may never say again that it changed.
pub const READ_AGAIN_AFTER: SignedDuration = SignedDuration::from_secs(30);

/// What a pass does beside listing what the server has and handing over: a read of one of its
/// scopes, or something the person asked for. Which tasks there are, what each leads to, and what may
/// be asked for meanwhile is all that keeping mail and keeping calendars in step differ in.
pub trait Task: Clone + Debug + PartialEq + Eq {
    /// A part of what the server has that is read on its own.
    type Scope: Clone + Debug + PartialEq + Eq;
    /// What may be asked for, between passes or during one.
    type Ask: Clone + Debug + PartialEq + Eq;
    /// What the worker is to do for a task.
    type Call: Clone + Debug + PartialEq + Eq;
    /// How a task went, short of a failure.
    type Answer: Clone + Debug + PartialEq + Eq;

    /// Whether a server out of reach only as one scope is read, time after time, is taken to fail at
    /// that scope: passed over then, it no longer keeps those after it from being read.
    const PASSES_OVER_OUTAGES: bool;

    /// Reading `scope` in its turn, as a full pass does each scope listed.
    fn read(scope: Self::Scope) -> Self;

    /// The scope it keeps in step. None when it is something the person asked for apart from that:
    /// failing, it is theirs to hear of, the scopes being no less in step, and left undone by a pass
    /// that ends short, it goes on after it.
    fn scope(&self) -> Option<&Self::Scope>;

    /// What starting it asks.
    fn effect(&self) -> Effect<Self>;

    /// Plans what `ask` asks for in `pass`, whose job `under_way` comes first: none is when the pass
    /// is yet to begin.
    fn plan(ask: Self::Ask, pass: &mut Pass<Self>, under_way: Option<&Job<Self>>, now: Timestamp);

    /// Takes how it went, short of a failure, planning in `pass` what that leads to. False for a
    /// result that isn't its own.
    fn took(&self, result: Event<Self>, pass: &mut Pass<Self>) -> bool;

    /// Whether `ask` has a paused account tried again at once, as when the person asks for all that
    /// is new.
    fn ends_pause(_ask: &Self::Ask) -> bool {
        false
    }
}

/// Where keeping one account's mail, or its calendars, in step with its server stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State<T: Task> {
    /// Between passes: the next full pass starts at `next`. `last` says how the last one ended.
    Resting { next: Timestamp, last: Last<T::Scope> },
    /// A pass is under way: `job` is with the account's worker, and `pass` says what comes after it.
    Working { job: Job<T>, pass: Pass<T> },
    /// Failures that stop everything paused syncing from `since` until `until`: `error` is the
    /// `failures`th like it in a row, none of them counting once the way to the server may have
    /// opened again. The pass after it goes in `order`, the scopes `failing` being those that couldn't
    /// be read lately.
    Paused {
        since: Timestamp,
        until: Timestamp,
        error: ServerError,
        failures: u32,
        order: Order,
        failing: Vec<T::Scope>,
    },
    /// Ore has no credentials for the account. Nothing is tried until the person gives some.
    SignedOut,
}

impl<T: Task> State<T> {
    /// An account not yet synced since Ore opened: its first full pass is due at `now`.
    pub fn new(now: Timestamp) -> Self {
        Self::Resting { next: now, last: Last::Never }
    }

    /// An account whose worker stopped, as another starts at `now`. Handing over a change may be
    /// what stopped it, so the full pass due reads first: one that does so each time never keeps from
    /// the person what is new on the server.
    pub fn restarted(now: Timestamp) -> Self {
        let error = ServerError::Unavailable("Ore’s worker for this account stopped.".to_owned());
        Self::Paused { since: now, until: now, error, failures: 0, order: Order::ReadFirst, failing: Vec::new() }
    }

    /// Where it stands, as the person is shown it. In a pass between full passes, it stands where the
    /// last full pass left it.
    pub fn status(&self) -> Status {
        match self {
            Self::Resting { last, .. } => last.status(),
            Self::Working { pass, .. } => pass.last().map_or(Status::Checking, Last::status),
            Self::Paused { until, error, .. } => Status::Paused { why: error.clone(), until: *until },
            Self::SignedOut => Status::SignedOut,
        }
    }

    /// How the last full pass ended, while the account stands where it left it: resting after it, or
    /// between it and the next.
    fn last(&self) -> Option<&Last<T::Scope>> {
        match self {
            Self::Resting { last, .. } => Some(last),
            Self::Working { pass, .. } => pass.last(),
            Self::Paused { .. } | Self::SignedOut => None,
        }
    }

    /// When the last full pass ended, having reached the server, while the account stands where it
    /// left it. None before any, during a full pass, while paused or signed out, and when the last
    /// couldn't list what the server has or hand over requests.
    pub fn synced_at(&self) -> Option<Timestamp> {
        match self.last()? {
            Last::Synced { at, .. } => Some(*at),
            Last::Never | Last::Failed { .. } => None,
        }
    }

    /// The scopes that couldn't be read, each with why, while the account stands where the last full
    /// pass left it.
    pub fn unread(&self) -> &[(T::Scope, ServerError)] {
        match self.last() {
            Some(Last::Synced { skipped, .. }) => skipped,
            _ => &[],
        }
    }

    /// Why the account asks its server nothing until something moves it on: paused for a failure,
    /// or signed out. None while it may ask.
    pub fn stopped_for(&self) -> Option<ServerError> {
        match self {
            Self::Paused { error, .. } => Some(error.clone()),
            Self::SignedOut => Some(ServerError::NoCredentials),
            Self::Resting { .. } | Self::Working { .. } => None,
        }
    }

    /// Why nothing more is to be asked of the server for now, when the account waits for the
    /// person to sign in again: each sign-in a server refuses brings it closer to locking the
    /// account. None when Ore may ask.
    pub fn waits_for_sign_in(&self) -> Option<ServerError> {
        self.stopped_for().filter(ServerError::wants_sign_in)
    }

    /// When the clock next means something to it ([`Event::Tick`]): a full pass comes due or a
    /// pause ends. None while only a job's result or the person moves it on.
    pub fn next_tick(&self) -> Option<Timestamp> {
        match self {
            Self::Resting { next, .. } => Some(*next),
            Self::Paused { until, .. } => Some(*until),
            Self::Working { pass, .. } => pass.next_tick(),
            Self::SignedOut => None,
        }
    }

    /// Whether requests coming due move it on ([`Event::Due`]): not while paused or signed out,
    /// nor once the pass under way has noted them.
    pub fn heeds_due(&self) -> bool {
        match self {
            Self::Resting { .. } => true,
            Self::Working { pass, .. } => !pass.due,
            Self::Paused { .. } | Self::SignedOut => false,
        }
    }

    /// Whether the server was lost, and no full pass has got to its end since: it wasn't reached
    /// yet since Ore opened, a failure stopped everything, the way to it may have closed for a while
    /// ([`Event::Reconnect`]), or it may have turned Ore away until the person signed in again
    /// ([`Event::SignedIn`]). Once one has, mail that waits for a later try is worth trying
    /// at once ([`MailStore::hurry_outbox`](crate::MailStore::hurry_outbox)). An answer alone
    /// doesn't say so: a server may answer and be gone again, over and over.
    pub fn lost_server(&self) -> bool {
        match self {
            Self::Resting { last, .. } => last.reach() != Reach::Held,
            Self::Working { pass, .. } => pass.reach != Reach::Held,
            Self::Paused { .. } | Self::SignedOut => true,
        }
    }

    /// Whether a pass is under way: its worker is at a job.
    pub fn is_at_work(&self) -> bool {
        matches!(self, Self::Working { .. })
    }

    /// The tasks of the pass under way, the one with the worker first: none between passes.
    pub fn tasks(&self) -> impl Iterator<Item = &T> {
        let jobs = match self {
            Self::Working { job, pass } => Some(iter::once(job).chain(&pass.plan)),
            Self::Resting { .. } | Self::Paused { .. } | Self::SignedOut => None,
        };
        jobs.into_iter().flatten().filter_map(Job::task)
    }

    /// Has no wait last longer from `now` than it was to: one counted by a clock set back since would
    /// go on for as much longer.
    fn bound_waits(&mut self, now: Timestamp) {
        match self {
            Self::Resting { next, .. } | Self::Working { pass: Pass { kind: Kind::Between { next, .. }, .. }, .. } => {
                *next = (*next).min(now + FULL_PASS_EVERY);
            }
            Self::Paused { since, until, error, failures, .. } => {
                *since = (*since).min(now);
                *until = (*until).min(now + error.pause_after(*failures));
            }
            Self::Working { .. } | Self::SignedOut => {}
        }
    }
}

/// How the last full pass ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Last<S> {
    /// None has ended since Ore opened.
    Never,
    /// It ended at `at`. The scopes `skipped` couldn't be read, then or since, each for its reason.
    Synced { at: Timestamp, skipped: Vec<(S, ServerError)> },
    /// It ended at `at` without what the server has listed, or the requests handed over, for `why`.
    Failed { at: Timestamp, why: ServerError },
}

impl<S: Clone + PartialEq> Last<S> {
    /// Notes the scopes a pass between full passes `skipped`, each with why: whether the last full
    /// pass had read any of them.
    fn skip(&mut self, skipped: Vec<(S, ServerError)>) -> bool {
        let Self::Synced { skipped: unread, .. } = self else { return false };
        let mut had_read = false;
        for (scope, why) in skipped {
            match unread.iter_mut().find(|(known, _)| *known == scope) {
                Some((_, known)) => *known = why,
                None => {
                    unread.push((scope, why));
                    had_read = true;
                }
            }
        }
        had_read
    }

    /// Notes that `scope` was read since, up to the present.
    fn read(&mut self, scope: &S) {
        if let Self::Synced { skipped, .. } = self {
            skipped.retain(|(unread, _)| unread != scope);
        }
    }

    /// The scopes that couldn't be read.
    fn failing(&self) -> Vec<S> {
        match self {
            Self::Synced { skipped, .. } => skipped.iter().map(|(scope, _)| scope.clone()).collect(),
            Self::Never | Self::Failed { .. } => Vec::new(),
        }
    }

    /// Whether it ended longer than `age` before `now`, or none has.
    pub fn is_older_than(&self, age: SignedDuration, now: Timestamp) -> bool {
        match self {
            Self::Never => true,
            Self::Synced { at, .. } | Self::Failed { at, .. } => *at + age <= now,
        }
    }

    fn status(&self) -> Status {
        match self {
            Self::Never => Status::Updated(None),
            Self::Synced { at, skipped } => match skipped.first() {
                Some((_, why)) => Status::Failed(why.clone()),
                None => Status::Updated(Some(*at)),
            },
            Self::Failed { why, .. } => Status::Failed(why.clone()),
        }
    }

    /// How the server stands for a pass that starts after it.
    fn reach(&self) -> Reach {
        match self {
            Self::Never => Reach::Lost { streak: None },
            Self::Synced { .. } | Self::Failed { .. } => Reach::Held,
        }
    }
}

/// Where keeping an account in step stands, as the person is shown it ([`State::status`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Checking with the server: a full pass is under way.
    Checking,
    /// In step as of when the last full pass ended: `None` until one has since Ore opened.
    Updated(Option<Timestamp>),
    /// The last full pass ended short, for this reason: what the account lists (its mailboxes, its
    /// calendars) couldn't be listed, something listed couldn't be read, or the requests couldn't be
    /// handed over.
    Failed(ServerError),
    /// Paused for this reason until `until`, when Ore tries again on its own.
    Paused { why: ServerError, until: Timestamp },
    /// Waiting for the person to sign in.
    SignedOut,
}

impl Status {
    /// Why the account waits for the person to sign in again before Ore asks its server anything
    /// more, as [`State::waits_for_sign_in`] says; none when it doesn't.
    pub fn waits_for_sign_in(&self) -> Option<ServerError> {
        match self {
            Self::SignedOut => Some(ServerError::NoCredentials),
            Self::Paused { why: why @ ServerError::SignInRefused(_), .. } => Some(why.clone()),
            Self::Checking | Self::Updated(_) | Self::Failed(_) | Self::Paused { .. } => None,
        }
    }
}

/// What happens to an account's syncing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event<T: Task> {
    /// The clock moved on, or was set back: a full pass may be due, a pause over.
    Tick,
    /// The account's server has requests due ([`MailStore::requests_due`](crate::MailStore::requests_due),
    /// and the calendars' own).
    Due,
    /// The person asked for what is new now (Get Mail).
    Refresh,
    /// The person signed in to the account again. Whatever paused it is over, and what failed for
    /// the credentials it had says nothing of those it has now.
    SignedIn,
    /// The way to servers may have opened again: the network changed, the computer woke. A pause for
    /// want of a connection ends, and what failed before it says nothing of the way there is now.
    Reconnect,
    /// Something was asked for that has a place of its own in a pass: in the one under way, or in a
    /// pass of its own between full passes. Nothing is asked of the server for it while paused, unless
    /// it [ends the pause](Task::ends_pause), or signed out.
    Asked(T::Ask),
    /// The worker listed what the server has and the store took it: these scopes are read, in this
    /// order.
    Listed(Vec<T::Scope>),
    /// The requests handed over were answered.
    Performed,
    /// The task under way was done, and went so.
    Did(T::Answer),
    /// The job failed.
    Failed(ServerError),
}

/// What a step asks of whoever keeps the account's syncing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect<T: Task> {
    /// Nothing that shows.
    None,
    /// Only where syncing stands changed: show it.
    Changed,
    /// List what the server has. In a `hurry`, first make whatever waits for a later try due at once
    /// ([`MailStore::hurry`](crate::MailStore::hurry)): a full pass asks the server everything, unless
    /// a request is what stopped the one before, which then keeps its own wait.
    List { hurry: bool },
    /// Hand over the requests that are due ([`MailStore::claim`](crate::MailStore::claim)).
    Perform,
    /// Do a task of the pass.
    Do(T::Call),
}

/// Moves an account's syncing in `state` on by `event`, which came at `now`.
pub fn step<T: Task>(state: &mut State<T>, event: Event<T>, now: Timestamp) -> Effect<T> {
    if event == Event::Tick {
        state.bound_waits(now);
    }
    match state {
        State::Resting { next, last } => {
            // What comes between passes is noted in one with nothing to do yet, which begins with it.
            let mut pass = Pass::between(*next, last.clone());
            pass.note(event, None, now);
            if pass.is_empty() { Effect::None } else { enter(state, pass.go_on(now)) }
        }
        State::Working { job, pass } => match event {
            Event::Failed(error) if error.stops_all() && !pass.passes_over(job, &error) => {
                let stopped = pass.take().stopped(job, error, now);
                enter(state, stopped)
            }
            Event::Listed(_) | Event::Performed | Event::Did(_) | Event::Failed(_) => {
                let after = match pass.took(job, event) {
                    Ok(true) => pass.take().go_on(now),
                    Ok(false) => return Effect::None,
                    Err(why) => pass.take().end(now, Some(why)),
                };
                enter(state, after)
            }
            _ => {
                pass.note(event, Some(job), now);
                Effect::None
            }
        },
        State::Paused { since, until, error, failures, order, failing } => {
            let in_a_row = || Reach::Lost { streak: Some(Streak { error: error.clone(), failures: *failures }) };
            // What waits for a later try is due at once with a full pass, but where a request is what
            // stopped everything: that keeps its own wait, unless the person asks.
            let (reach, hurry) = match &event {
                Event::Tick if *until <= now => (in_a_row(), *order == Order::HandOverFirst),
                Event::Refresh => (in_a_row(), true),
                Event::Asked(ask) if T::ends_pause(ask) => (in_a_row(), true),
                Event::SignedIn => (Reach::Lost { streak: None }, true),
                Event::Reconnect if matches!(error, ServerError::Unavailable(_)) => {
                    let soonest = *since + TRY_AGAIN_AFTER;
                    if now < soonest {
                        *failures = 0;
                        *until = soonest.min(*until);
                        return Effect::Changed;
                    }
                    (Reach::Lost { streak: None }, true)
                }
                _ => return Effect::None,
            };
            let mut pass = Pass::full(hurry, reach, failing.clone());
            pass.order = *order;
            if let Event::Asked(ask) = event {
                T::plan(ask, &mut pass, None, now);
            }
            enter(state, pass.go_on(now))
        }
        State::SignedOut => match event {
            Event::Refresh | Event::SignedIn => {
                enter(state, Pass::full(true, Reach::Lost { streak: None }, Vec::new()).go_on(now))
            }
            _ => Effect::None,
        },
    }
}

/// Puts the account in `new`, saying what that asks.
fn enter<T: Task>(state: &mut State<T>, new: State<T>) -> Effect<T> {
    *state = new;
    match state {
        State::Working { job, .. } => job.effect(),
        _ => Effect::Changed,
    }
}

#[cfg(test)]
mod tests;
