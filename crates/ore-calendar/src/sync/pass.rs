//! A pass of keeping an account's calendars in step: the job with the account's worker, the jobs
//! after it, and what comes of each job's result.

use std::collections::VecDeque;
use std::mem;

use jiff::Timestamp;
use ore_core::ServerError;

use super::{Effect, Event, EventRead, FULL_PASS_EVERY, Last, Page, Progress, State, TRY_AGAIN_AFTER};
use crate::busy::BusyQuery;
use crate::calendar::CalendarId;
use crate::time::Window;

/// A pass under way: the job with the account's worker, and what comes after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pass {
    pub(super) job: Job,
    /// The jobs after it, in order.
    pub(super) plan: VecDeque<Job>,
    pub(super) kind: Kind,
    order: Order,
    /// Requests came due during the job: they are handed over in their turn (`order`).
    pub(super) due: bool,
    /// A full pass this one doesn't make was asked for: it starts once this one ends.
    pub(super) again: bool,
    pub(super) standing: Standing,
    /// The calendars this pass couldn't read, each with why.
    skipped: Vec<(CalendarId, ServerError)>,
    /// The calendars that couldn't be read lately, by the last full pass or one that stopped at them
    /// since ([`Self::passes_over`]).
    failing: Vec<CalendarId>,
}

/// What a pass is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Reading the calendar list and every calendar.
    Full,
    /// Between full passes, handing over requests that came due, then resting as before: until
    /// `next`, the last full pass having ended as `last` says.
    Between { next: Timestamp, last: Last },
}

/// When a pass hands over the requests that came due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Before its next job: the service has what changed here before it says how the calendars stand.
    HandOverFirst,
    /// Once its other jobs are done: handing over is what stopped the pass before.
    ReadFirst,
}

/// What a failure that stops everything would come after, as far as a pass knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Standing {
    /// An answer of the service's, or nothing yet.
    Answered,
    /// The failures that paused the account before the pass, none of its jobs having gone well since:
    /// one more like them pauses it for longer.
    Failing(Streak),
    /// The way to the service perhaps closing and opening again since the job under way was asked,
    /// perhaps over the way that closed: should that job find no service, it says nothing of the way
    /// there is now, which is tried soon ([`TRY_AGAIN_AFTER`]).
    Reopened,
    /// The person signing in again since the job under way was asked, perhaps with the credentials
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

/// One job of a pass, which the account's worker does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Job {
    /// Reading the calendar list, to read the calendars it gives, what waits for a later try due at
    /// once first when in a `hurry`.
    List { hurry: bool },
    /// Handing over the requests that are due.
    Perform,
    /// Reading a page of a calendar's events: the one `page` names, or the first of the read its
    /// listing calls for.
    Read { calendar: CalendarId, page: Option<Page> },
    /// Adding the calendar its service knows by this id to the account's list.
    Subscribe(String),
    /// Asking when people are busy.
    Busy(BusyQuery),
}

impl Job {
    /// What starting it asks.
    pub(super) fn effect(&self) -> Effect {
        match self {
            Self::List { hurry } => Effect::List { hurry: *hurry },
            Self::Perform => Effect::Perform,
            Self::Read { calendar, page } => Effect::Read { calendar: *calendar, page: page.clone() },
            Self::Subscribe(remote) => Effect::Subscribe { remote: remote.clone() },
            Self::Busy(query) => Effect::FindBusy { query: query.clone() },
        }
    }

    pub(super) fn read(calendar: CalendarId) -> Self {
        Self::Read { calendar, page: None }
    }

    /// Reading a calendar for a stretch before the horizon.
    pub(super) fn look_back((calendar, stretch): (CalendarId, Window)) -> Self {
        Self::read_aside(calendar, EventRead::Past(stretch))
    }

    /// Reading what its service's search finds on a calendar for some words.
    pub(super) fn search((calendar, words): (CalendarId, String)) -> Self {
        Self::read_aside(calendar, EventRead::Matching(words))
    }

    fn read_aside(calendar: CalendarId, read: EventRead) -> Self {
        Self::Read { calendar, page: Some(Page { read, token: None }) }
    }

    /// The read it makes apart from keeping the calendar in step, with its calendar, when it makes
    /// one: a stretch before the horizon, or a search.
    pub(super) fn aside(&self) -> Option<(CalendarId, &EventRead)> {
        match self {
            Self::Read {
                calendar,
                page: Some(Page { read: read @ (EventRead::Past(_) | EventRead::Matching(_)), .. }),
            } => Some((*calendar, read)),
            Self::List { .. } | Self::Perform | Self::Read { .. } | Self::Subscribe(_) | Self::Busy(_) => None,
        }
    }

    /// Whether it is a search's read.
    pub(super) fn searches(&self) -> bool {
        matches!(self.aside(), Some((_, EventRead::Matching(_))))
    }

    /// Whether the person asked for it, apart from keeping the calendars in step: a calendar to
    /// add, when people are busy, or a read aside.
    fn is_asked(&self) -> bool {
        matches!(self, Self::Subscribe(_) | Self::Busy(_)) || self.aside().is_some()
    }
}

impl Pass {
    /// A full pass, the account standing as `standing` says.
    pub(super) fn full(standing: Standing) -> Self {
        Self::new(Job::List { hurry: true }, Kind::Full, standing)
    }

    /// The full pass after a pause, in `order`. What waits for a later try is due at once in a
    /// `hurry`: always, but where a request is what stopped everything, which then keeps its own wait.
    pub(super) fn resumed(standing: Standing, order: Order, hurry: bool) -> Self {
        let hurry = hurry || order == Order::HandOverFirst;
        Self { order, ..Self::new(Job::List { hurry }, Kind::Full, standing) }
    }

    /// A pass between full passes that hands over the requests due.
    pub(super) fn between(next: Timestamp, last: Last) -> Self {
        Self::new(Job::Perform, Kind::Between { next, last }, Standing::Answered)
    }

    fn new(job: Job, kind: Kind, standing: Standing) -> Self {
        Self {
            job,
            plan: VecDeque::new(),
            kind,
            order: Order::HandOverFirst,
            due: false,
            again: false,
            standing,
            skipped: Vec::new(),
            failing: Vec::new(),
        }
    }

    /// It passing over the calendars `failing` lately if they fail once more.
    pub(super) fn passing_over(self, failing: Vec<CalendarId>) -> Self {
        Self { failing, ..self }
    }

    /// Whether `error`, its job's, is that of the calendar being read alone, though one like it stops
    /// everything: the service couldn't be reached as it was last read either, and answered since.
    pub(super) fn passes_over(&self, error: &ServerError) -> bool {
        matches!(error, ServerError::Unavailable(_))
            && self.standing == Standing::Answered
            && self.reading().is_some_and(|calendar| self.failing.contains(&calendar))
    }

    /// The calendar being read to keep it in step.
    fn reading(&self) -> Option<CalendarId> {
        match &self.job {
            Job::Read { calendar, .. } if self.job.aside().is_none() => Some(*calendar),
            _ => None,
        }
    }

    pub fn is_full(&self) -> bool {
        self.kind == Kind::Full
    }

    /// Whether it makes the full pass asked for now: a full pass that has yet to read the list.
    pub(super) fn covers_full_pass(&self) -> bool {
        matches!(self.job, Job::List { .. }) || self.plan.iter().any(|job| matches!(job, Job::List { .. }))
    }

    /// It with `job` before the one it was to start with.
    pub(super) fn starting_with(mut self, job: Job) -> Self {
        let then = mem::replace(&mut self.job, job);
        self.plan.push_front(then);
        self
    }

    /// The job after the one done, taken from the plan: none when the pass is at its end.
    pub(super) fn next_job(&mut self) -> Option<Job> {
        if self.due && (self.order == Order::HandOverFirst || self.plan.is_empty()) {
            self.due = false;
            return Some(Job::Perform);
        }
        self.plan.pop_front()
    }

    /// Reads each of `calendars` right after the job under way that it doesn't read already, or
    /// won't once it has the list.
    pub(super) fn read_next(&mut self, calendars: Vec<CalendarId>) {
        if self.covers_full_pass() {
            return;
        }
        for calendar in calendars.into_iter().rev() {
            let reads = |job: &Job| {
                matches!(job, Job::Read { calendar: read, .. } if *read == calendar) && job.aside().is_none()
            };
            if !reads(&self.job) && !self.plan.iter().any(reads) {
                self.plan.push_front(Job::read(calendar));
            }
        }
    }

    /// Adds the calendar its service knows by `remote` next, after the job under way and any other
    /// calendar being added before it.
    pub(super) fn subscribe_next(&mut self, remote: String) {
        let at = self.plan.iter().take_while(|job| matches!(job, Job::Subscribe(_))).count();
        self.plan.insert(at, Job::Subscribe(remote));
    }

    /// Asks `query` right after the job under way, in place of what was to be asked of when people
    /// are busy: the person moved on from it.
    pub(super) fn find_busy_next(&mut self, query: BusyQuery) {
        self.plan.retain(|job| !matches!(job, Job::Busy(_)));
        self.plan.push_front(Job::Busy(query));
    }

    /// Takes how its job went, short of a failure that stops everything.
    pub(super) fn took(&mut self, result: Event) -> Took {
        let failure = match (&self.job, result) {
            (Job::List { .. }, Event::Listed(calendars)) => {
                self.plan.extend(calendars.into_iter().map(Job::read));
                None
            }
            (Job::Perform, Event::Performed) | (Job::Read { .. }, Event::Read(Progress::Done)) => None,
            (Job::Read { calendar, .. }, Event::Read(Progress::More { page })) => {
                self.plan.push_front(Job::Read { calendar: *calendar, page });
                None
            }
            (Job::Read { calendar, .. }, Event::Read(Progress::Later)) => {
                self.plan.push_back(Job::read(*calendar));
                None
            }
            (job @ Job::Read { calendar, .. }, Event::Failed(error)) => {
                // A stretch before the horizon is asked again for as long as the person sees it, a
                // search when they ask again: the calendar is no less in step for either.
                if job.aside().is_none() {
                    self.skipped.push((*calendar, error));
                }
                None
            }
            (Job::Subscribe(_), Event::Subscribed(calendar)) => {
                if let Some(calendar) = calendar {
                    self.plan.push_front(Job::read(calendar));
                }
                None
            }
            // The person is told why it isn't on the list, or why nobody's time shows: the calendars
            // are no less in step.
            (Job::Subscribe(_), Event::Failed(_)) | (Job::Busy(_), Event::FoundBusy | Event::Failed(_)) => None,
            (Job::List { .. } | Job::Perform, Event::Failed(error)) => Some(error),
            _ => return Took::Ignored,
        };
        // The service answered: whatever paused the account is over.
        self.standing = Standing::Answered;
        match failure {
            None => Took::Went,
            Some(error) => Took::Failed(error),
        }
    }

    /// Where `error`, a failure that stops everything, leaves the account at `now`.
    pub(super) fn stopped(mut self, error: ServerError, now: Timestamp) -> State {
        if self.standing == Standing::Renewed && error.wants_sign_in() {
            self.again = true;
            return self.end(now, None);
        }
        if error == ServerError::NoCredentials {
            return State::SignedOut;
        }
        let stopped_at = self.reading().filter(|calendar| !self.failing.contains(calendar));
        self.failing.extend(stopped_at);
        let failures = match self.standing {
            Standing::Reopened | Standing::Renewed if matches!(error, ServerError::Unavailable(_)) => 0,
            Standing::Failing(streak) if streak.error.is_like(&error) => streak.failures + 1,
            Standing::Answered | Standing::Failing(_) | Standing::Reopened | Standing::Renewed => 1,
        };
        let pause = if failures == 0 { TRY_AGAIN_AFTER } else { error.pause_after(failures) };
        let order = if self.job == Job::Perform { Order::ReadFirst } else { self.order };
        State::Paused { since: now, until: now + pause, error, failures, order, failing: self.failing }
    }

    /// Where the account stands once this pass ends at `now`, failed with `failure` or not: in
    /// another full pass when one was asked for or came due, resting otherwise. What the person
    /// asked for that it didn't get to goes on after the full pass's jobs, or in a pass of its own.
    pub(super) fn end(self, now: Timestamp, failure: Option<ServerError>) -> State {
        let asked = self.plan.into_iter().filter(Job::is_asked);
        let due = matches!(&self.kind, Kind::Between { next, .. } if *next <= now);
        let (next, last) = match self.kind {
            Kind::Full => (now + FULL_PASS_EVERY, Last::Synced { at: now, skipped: self.skipped }),
            Kind::Between { next, last } => (next, last),
        };
        if self.again || due {
            let mut full = Pass::full(Standing::Answered).passing_over(last.failing());
            full.plan.extend(asked);
            return State::Working(full);
        }
        let last = match failure {
            Some(why) => Last::Failed { at: now, why },
            None => last,
        };
        match Pass::asked(next, &last, asked) {
            Some(pass) => State::Working(pass),
            None => State::Resting { next, last },
        }
    }

    /// A pass between full passes that does `jobs`, the person's, then rests as before: until
    /// `next`, the last full pass having ended as `last` says. None when there are none.
    pub(super) fn asked(next: Timestamp, last: &Last, jobs: impl IntoIterator<Item = Job>) -> Option<Self> {
        let mut jobs = jobs.into_iter();
        let mut pass = Self::new(jobs.next()?, Kind::Between { next, last: last.clone() }, Standing::Answered);
        pass.plan.extend(jobs);
        Some(pass)
    }
}

/// What a job's result did to its pass.
pub(super) enum Took {
    /// It wasn't the job's own.
    Ignored,
    /// The pass goes on.
    Went,
    /// The pass can't go on without it.
    Failed(ServerError),
}
