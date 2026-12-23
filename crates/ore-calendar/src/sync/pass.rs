//! A pass of keeping an account's calendars in step: the job with the account's worker, the jobs
//! after it, and what comes of each job's result.

use std::collections::VecDeque;
use std::mem;

use jiff::Timestamp;
use ore_core::ServerError;

use super::{Effect, Event, EventRead, FULL_PASS_EVERY, Last, Page, Progress, State};
use crate::busy::BusyQuery;
use crate::calendar::CalendarId;

/// A pass under way: the job with the account's worker, and what comes after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pass {
    pub(super) job: Job,
    /// The jobs after it, in order.
    pub(super) plan: VecDeque<Job>,
    pub(super) kind: Kind,
    /// Requests came due during the job: they are handed over before the next job.
    pub(super) due: bool,
    /// A full pass this one doesn't make was asked for: it starts once this one ends.
    pub(super) again: bool,
    pub(super) standing: Standing,
    /// The calendars this pass couldn't read, each with why.
    skipped: Vec<(CalendarId, ServerError)>,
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

/// What a failure that stops everything would come after, as far as a pass knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Standing {
    /// An answer of the service's, or nothing yet.
    Answered,
    /// The failures that paused the account before the pass, none of its jobs having gone well since:
    /// one more like them pauses it for longer.
    Failing(Streak),
    /// The person signing in again since the job under way was asked, perhaps with the credentials
    /// there were: should that job be turned down for those, it says nothing of the new ones, which
    /// are tried at once.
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
    /// Reading the calendar list, to read the calendars it gives.
    List,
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
            Self::List => Effect::List { hurry: true },
            Self::Perform => Effect::Perform,
            Self::Read { calendar, page } => Effect::Read { calendar: *calendar, page: page.clone() },
            Self::Subscribe(remote) => Effect::Subscribe { remote: remote.clone() },
            Self::Busy(query) => Effect::FindBusy { query: query.clone() },
        }
    }

    fn read(calendar: CalendarId) -> Self {
        Self::Read { calendar, page: None }
    }

    /// Reading `calendar` by `read` from its start: for a stretch before the horizon, or a search.
    pub(super) fn read_aside((calendar, read): (CalendarId, EventRead)) -> Self {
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
            Self::List | Self::Perform | Self::Read { .. } | Self::Subscribe(_) | Self::Busy(_) => None,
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
        Self::new(Job::List, Kind::Full, standing)
    }

    /// A pass between full passes that hands over the requests due.
    pub(super) fn between(next: Timestamp, last: Last) -> Self {
        Self::new(Job::Perform, Kind::Between { next, last }, Standing::Answered)
    }

    fn new(job: Job, kind: Kind, standing: Standing) -> Self {
        Self { job, plan: VecDeque::new(), kind, due: false, again: false, standing, skipped: Vec::new() }
    }

    pub fn is_full(&self) -> bool {
        self.kind == Kind::Full
    }

    /// Whether it makes the full pass asked for now: a full pass that has yet to read the list.
    pub(super) fn covers_full_pass(&self) -> bool {
        self.job == Job::List || self.plan.contains(&Job::List)
    }

    /// Puts `job` before the one it was to start with.
    pub(super) fn first(&mut self, job: Job) {
        let then = mem::replace(&mut self.job, job);
        self.plan.push_front(then);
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
            (Job::List, Event::Listed(calendars)) => {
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
                // A stretch before the horizon is asked again when the person goes back to it, a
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
            (Job::List | Job::Perform, Event::Failed(error)) => Some(error),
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
        let failures = match self.standing {
            Standing::Failing(streak) if streak.error.is_like(&error) => streak.failures + 1,
            Standing::Answered | Standing::Failing(_) | Standing::Renewed => 1,
        };
        State::Paused { until: now + error.pause_after(failures), error, failures }
    }

    /// Where the account stands once this pass ends at `now`, failed with `failure` or not: in
    /// another full pass when one was asked for or came due, resting otherwise. What the person
    /// asked for that it didn't get to goes on after the full pass's jobs, or in a pass of its own.
    pub(super) fn end(self, now: Timestamp, failure: Option<ServerError>) -> State {
        let asked = self.plan.into_iter().filter(Job::is_asked);
        let due = matches!(&self.kind, Kind::Between { next, .. } if *next <= now);
        if self.again || due {
            let mut full = Pass::full(Standing::Answered);
            full.plan.extend(asked);
            return State::Working(full);
        }
        let (next, last) = match self.kind {
            Kind::Full => (now + FULL_PASS_EVERY, Last::Synced { at: now, skipped: self.skipped }),
            Kind::Between { next, last } => (next, last),
        };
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
