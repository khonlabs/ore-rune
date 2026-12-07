//! Keeping an account's calendars in step with its calendar service: when Ore reads the calendar
//! list, hands the service what changed here and reads what changed there, and what it does when
//! the service can't be reached or won't let Ore in. Each account's calendars have one state
//! machine, [`step`], apart from its mail's ([`ore_core::sync`]): a calendar service that fails
//! stops only the calendars. Whoever keeps it runs what each step asks ([`Effect`]), and tells the
//! machine how that went ([`Event`]).
//!
//! The work comes in *passes*, one job at a time. A full pass reads the calendar list, then each
//! calendar's events, a page a job, in the order the list gives. A calendar not read before is
//! first read for the weeks around today, and the rest of it once every such calendar of the pass
//! has been: a new account's calendars all show soon ([`EventRead`]). A full pass comes
//! [`FULL_PASS_EVERY`], when the person asks, when they look at their calendars and the last is
//! over [`LOOKED_AFTER`] old, and when the way to the service may have opened again. Changes made
//! here go to the service as they come due: before the next job of a pass, or in a short pass of
//! their own between full passes. A calendar that can't be read lets the pass go on; a failure
//! that stops everything (no connection, too many requests, a sign-in turned down) pauses the
//! account's calendars, longer each time it happens again in a row.
//!
//! Events are kept in step from [`HORIZON`] back on. When the person goes further back, the
//! calendars they see are read for that stretch ([`Event::LookBack`]): between passes, or after
//! the jobs of the pass under way. What of it they were read for, a month at a time, is kept
//! until Ore quits ([`Past`]). The person can also have the calendars they see searched by their
//! service, whenever the events are ([`Event::Search`]), read the same way; how that went is
//! followed by a [`Search`]. A calendar the person adds to the account's list by its service's id
//! ([`Event::Subscribe`]) is added before the rest of the pass under way, or in a pass of its own,
//! then read first; how that went is followed by an [`Adding`]. What the person asked for that a
//! pass didn't get to, it ending short, goes on after it.

use std::collections::VecDeque;
use std::mem;

use jiff::{SignedDuration, Timestamp};
use ore_core::ServerError;
use ore_core::sync::Status;

use crate::calendar::CalendarId;
use crate::store::Listing;
use crate::time::Window;

mod adding;
mod past;
mod search;

pub use adding::Adding;
pub use past::Past;
pub use search::{Search, Searched};

/// How long after a full pass ends the next one starts, unless something brings it sooner.
pub const FULL_PASS_EVERY: SignedDuration = SignedDuration::from_mins(5);

/// How old the last full pass may be when the person looks at their calendars before another
/// starts ([`Event::Look`]).
pub const LOOKED_AFTER: SignedDuration = SignedDuration::from_mins(1);

/// How far back from now a calendar's events are kept in step: older ones are read when the
/// person goes to them ([`EventRead::Past`]).
pub const HORIZON: SignedDuration = SignedDuration::from_hours(365 * 24);

/// A calendar's first look: the weeks before and after now, read before the rest of it.
pub const GLIMPSE: (SignedDuration, SignedDuration) =
    (SignedDuration::from_hours(6 * 7 * 24), SignedDuration::from_hours(10 * 7 * 24));

/// Which of a calendar's events a read asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventRead {
    /// Those that touch the window: a first look at the weeks the person sees, before the rest.
    Between(Window),
    /// Every one that ends after the moment, ending with a token for what changes next.
    Since(Timestamp),
    /// What changed since the token was given.
    Changes(String),
    /// Those that touch the window, a stretch before the [`HORIZON`] the person went to. It leaves
    /// how far the calendar is read as it was.
    Past(Window),
    /// Those the service's search finds for the words, whenever they are: older ones than the
    /// [`HORIZON`] among them. It leaves how far the calendar is read as it was.
    Matching(String),
}

impl EventRead {
    /// The read a calendar's `listing` calls for at `now`: a first look at the weeks around now,
    /// then every event from [`HORIZON`] back on, then what changed since its token. A calendar
    /// being read again whole is read from where that began.
    pub fn of(listing: &Listing, now: Timestamp) -> Self {
        match listing {
            Listing::Unread => Self::Between(Window::new(now - GLIMPSE.0, now + GLIMPSE.1)),
            Listing::Glimpsed => Self::Since(now - HORIZON),
            Listing::Read { token } => Self::Changes(token.clone()),
            Listing::Rereading { since } => Self::Since(*since),
        }
    }

    /// How far the calendar is read once this read ends with `token`, None when the read leaves it
    /// as it was. A read that has to end with a token and didn't is the service's failure.
    pub fn listing_after(&self, token: Option<String>) -> Result<Option<Listing>, ServerError> {
        match (self, token) {
            (Self::Between(_), _) => Ok(Some(Listing::Glimpsed)),
            (Self::Since(_) | Self::Changes(_), Some(token)) => Ok(Some(Listing::Read { token })),
            (Self::Since(_) | Self::Changes(_), None) => Err(ServerError::Garbled(
                "The calendar’s service didn’t say where to read its changes from next.".to_owned(),
            )),
            (Self::Past(_) | Self::Matching(_), _) => Ok(None),
        }
    }

    /// Where reading the calendar stands once this read ends: a first look leaves the rest for
    /// later in the pass.
    pub fn ended(&self) -> Progress {
        match self {
            Self::Between(_) => Progress::Later,
            Self::Since(_) | Self::Changes(_) | Self::Past(_) | Self::Matching(_) => Progress::Done,
        }
    }
}

/// A page of a calendar's events to read: one of `read`'s, the one its service's `token` names,
/// or its first when none. The pages of one read are asked by the same read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub read: EventRead,
    pub token: Option<String>,
}

/// Where keeping one account's calendars in step stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Between passes: the next full pass starts at `next`. `last` says how the last one ended.
    Resting { next: Timestamp, last: Last },
    /// A pass is under way.
    Working(Pass),
    /// Failures that stop everything paused syncing until `until`: `error` is the `failures`th
    /// like it in a row.
    Paused { until: Timestamp, error: ServerError, failures: u32 },
    /// Ore has no credentials for the account. Nothing is tried until the person gives some.
    SignedOut,
}

impl State {
    /// An account whose calendars aren't yet synced since Ore opened: its first full pass is due at
    /// `now`.
    pub fn new(now: Timestamp) -> Self {
        Self::Resting { next: now, last: Last::Never }
    }

    /// Where it stands, as the person is shown it. Handing over requests between full passes, it
    /// stands where the last full pass left it.
    pub fn status(&self) -> Status {
        match self {
            Self::Resting { last, .. } => last.status(),
            Self::Working(pass) => match &pass.kind {
                Kind::Full => Status::Checking,
                Kind::Between { last, .. } => last.status(),
            },
            Self::Paused { until, error, .. } => Status::Paused { why: error.clone(), until: *until },
            Self::SignedOut => Status::SignedOut,
        }
    }

    /// The calendars the last full pass couldn't read, each with why, while the account stands
    /// where it left them.
    pub fn unread(&self) -> &[(CalendarId, ServerError)] {
        match self.last() {
            Some(Last::Synced { skipped, .. }) => skipped,
            _ => &[],
        }
    }

    /// Why the account asks its service nothing until something moves it on: paused for a
    /// failure, or signed out. None while it may ask.
    pub fn stopped_for(&self) -> Option<ServerError> {
        match self {
            Self::Paused { error, .. } => Some(error.clone()),
            Self::SignedOut => Some(ServerError::NoCredentials),
            Self::Resting { .. } | Self::Working(_) => None,
        }
    }

    /// Why nothing more is to be asked of the service for now, when the account waits for the
    /// person to sign in again. None when Ore may ask.
    pub fn waits_for_sign_in(&self) -> Option<ServerError> {
        match self {
            Self::SignedOut => Some(ServerError::NoCredentials),
            Self::Paused { error: error @ ServerError::SignInRefused(_), .. } => Some(error.clone()),
            Self::Resting { .. } | Self::Working(_) | Self::Paused { .. } => None,
        }
    }

    /// When the last full pass ended, having reached the service, while the account stands where
    /// it left it. None before any, during a full pass, while paused or signed out, and when the
    /// last couldn't read the calendar list or hand over requests.
    pub fn synced_at(&self) -> Option<Timestamp> {
        match self.last() {
            Some(Last::Synced { at, .. }) => Some(*at),
            _ => None,
        }
    }

    /// The stretches before the horizon being read, or to be in the pass under way, each with its
    /// calendar.
    pub fn looking_back(&self) -> impl Iterator<Item = (CalendarId, Window)> + '_ {
        self.reads_aside().filter_map(|(calendar, read)| match read {
            EventRead::Past(window) => Some((calendar, *window)),
            _ => None,
        })
    }

    /// The words the service's search is asked for, or to be in the pass under way, each with the
    /// calendar it searches.
    pub fn searching(&self) -> impl Iterator<Item = (CalendarId, &str)> + '_ {
        self.reads_aside().filter_map(|(calendar, read)| match read {
            EventRead::Matching(words) => Some((calendar, words.as_str())),
            _ => None,
        })
    }

    /// The ids of the calendars being added to the account's list, or to be in the pass under way,
    /// as the person gave them.
    pub fn subscribing(&self) -> impl Iterator<Item = &str> + '_ {
        self.jobs().filter_map(|job| match job {
            Job::Subscribe(remote) => Some(remote.as_str()),
            Job::List | Job::Perform | Job::Read { .. } => None,
        })
    }

    /// The reads apart from keeping the calendars in step under way, or to be in the pass under
    /// way, each with its calendar.
    fn reads_aside(&self) -> impl Iterator<Item = (CalendarId, &EventRead)> + '_ {
        self.jobs().filter_map(Job::aside)
    }

    /// The job under way and those to come after it in the pass, while one is.
    fn jobs(&self) -> impl Iterator<Item = &Job> + '_ {
        let pass = match self {
            Self::Working(pass) => Some(pass),
            Self::Resting { .. } | Self::Paused { .. } | Self::SignedOut => None,
        };
        pass.into_iter().flat_map(|pass| std::iter::once(&pass.job).chain(&pass.plan))
    }

    /// When the clock next means something to it ([`Event::Tick`]): a full pass comes due or a
    /// pause ends. None while only a job's result or the person moves it on.
    pub fn next_tick(&self) -> Option<Timestamp> {
        match self {
            Self::Resting { next, .. } => Some(*next),
            Self::Paused { until, .. } => Some(*until),
            Self::Working(pass) => match &pass.kind {
                Kind::Between { next, .. } if !pass.again => Some(*next),
                _ => None,
            },
            Self::SignedOut => None,
        }
    }

    /// Whether requests coming due move it on ([`Event::Due`]): not while paused or signed out,
    /// nor once the pass under way has noted them.
    pub fn heeds_due(&self) -> bool {
        match self {
            Self::Resting { .. } => true,
            Self::Working(pass) => !pass.due,
            Self::Paused { .. } | Self::SignedOut => false,
        }
    }

    /// How the last full pass ended, while the account stands where it left it: resting after it,
    /// or between it and the next.
    fn last(&self) -> Option<&Last> {
        match self {
            Self::Resting { last, .. } | Self::Working(Pass { kind: Kind::Between { last, .. }, .. }) => Some(last),
            Self::Working(_) | Self::Paused { .. } | Self::SignedOut => None,
        }
    }
}

/// How the last full pass ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Last {
    /// None has ended since Ore opened.
    Never,
    /// It ended at `at`, having read every calendar but those `skipped`, each failed for its
    /// reason.
    Synced { at: Timestamp, skipped: Vec<(CalendarId, ServerError)> },
    /// It ended at `at` without the calendar list read, or the requests handed over, for `why`.
    Failed { at: Timestamp, why: ServerError },
}

impl Last {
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

    /// Whether it ended longer than `age` before `now`, or none has.
    fn older_than(&self, age: SignedDuration, now: Timestamp) -> bool {
        match self {
            Self::Never => true,
            Self::Synced { at, .. } | Self::Failed { at, .. } => *at + age <= now,
        }
    }
}

/// A pass under way: the job with the account's worker, and what comes after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pass {
    job: Job,
    /// The jobs after it, in order.
    plan: VecDeque<Job>,
    kind: Kind,
    /// Requests came due during the job: they are handed over before the next job.
    due: bool,
    /// A full pass this one doesn't make was asked for: it starts once this one ends.
    again: bool,
    /// The failures that paused the account before this pass, while none of its jobs has gone
    /// well: one more like them pauses it for longer.
    streak: Option<Streak>,
    /// The calendars this pass couldn't read, each with why.
    skipped: Vec<(CalendarId, ServerError)>,
}

/// What a pass is for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    /// Reading the calendar list and every calendar.
    Full,
    /// Between full passes, handing over requests that came due, then resting as before: until
    /// `next`, the last full pass having ended as `last` says.
    Between { next: Timestamp, last: Last },
}

/// Failures of one kind in a row.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Streak {
    error: ServerError,
    failures: u32,
}

/// One job of a pass, which the account's worker does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Job {
    /// Reading the calendar list, to read the calendars it gives.
    List,
    /// Handing over the requests that are due.
    Perform,
    /// Reading a page of a calendar's events: the one `page` names, or the first of the read its
    /// listing calls for.
    Read { calendar: CalendarId, page: Option<Page> },
    /// Adding the calendar its service knows by this id to the account's list.
    Subscribe(String),
}

impl Job {
    /// What starting it asks.
    fn effect(&self) -> Effect {
        match self {
            Self::List => Effect::List { hurry: true },
            Self::Perform => Effect::Perform,
            Self::Read { calendar, page } => Effect::Read { calendar: *calendar, page: page.clone() },
            Self::Subscribe(remote) => Effect::Subscribe { remote: remote.clone() },
        }
    }

    fn read(calendar: CalendarId) -> Self {
        Self::Read { calendar, page: None }
    }

    /// Reading `calendar` by `read` from its start: for a stretch before the horizon, or a search.
    fn read_aside((calendar, read): (CalendarId, EventRead)) -> Self {
        Self::Read { calendar, page: Some(Page { read, token: None }) }
    }

    /// The read it makes apart from keeping the calendar in step, with its calendar, when it makes
    /// one: a stretch before the horizon, or a search.
    fn aside(&self) -> Option<(CalendarId, &EventRead)> {
        match self {
            Self::Read {
                calendar,
                page: Some(Page { read: read @ (EventRead::Past(_) | EventRead::Matching(_)), .. }),
            } => Some((*calendar, read)),
            Self::List | Self::Perform | Self::Read { .. } | Self::Subscribe(_) => None,
        }
    }

    /// Whether it is a search's read.
    fn searches(&self) -> bool {
        matches!(self.aside(), Some((_, EventRead::Matching(_))))
    }

    /// Whether the person asked for it, apart from keeping the calendars in step: a calendar to
    /// add, or a read aside.
    fn is_asked(&self) -> bool {
        matches!(self, Self::Subscribe(_)) || self.aside().is_some()
    }
}

impl Pass {
    /// A full pass, after `streak` when failures paused the account.
    fn full(streak: Option<Streak>) -> Self {
        Self::new(Job::List, Kind::Full, streak)
    }

    /// A pass between full passes that hands over the requests due.
    fn between(next: Timestamp, last: Last) -> Self {
        Self::new(Job::Perform, Kind::Between { next, last }, None)
    }

    fn new(job: Job, kind: Kind, streak: Option<Streak>) -> Self {
        Self { job, plan: VecDeque::new(), kind, due: false, again: false, streak, skipped: Vec::new() }
    }

    pub fn is_full(&self) -> bool {
        self.kind == Kind::Full
    }

    /// Whether it makes the full pass asked for now: a full pass that has yet to read the list.
    fn covers_full_pass(&self) -> bool {
        self.job == Job::List || self.plan.contains(&Job::List)
    }

    /// Puts `job` before the one it was to start with.
    fn first(&mut self, job: Job) {
        let then = mem::replace(&mut self.job, job);
        self.plan.push_front(then);
    }

    /// Adds the calendar its service knows by `remote` next, after the job under way and any other
    /// calendar being added before it.
    fn subscribe_next(&mut self, remote: String) {
        let at = self.plan.iter().take_while(|job| matches!(job, Job::Subscribe(_))).count();
        self.plan.insert(at, Job::Subscribe(remote));
    }

    /// Takes how its job went, short of a failure that stops everything.
    fn took(&mut self, result: Event) -> Took {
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
            // The person is told why it isn't on the list: the calendars are no less in step.
            (Job::Subscribe(_), Event::Failed(_)) => None,
            (Job::List | Job::Perform, Event::Failed(error)) => Some(error),
            _ => return Took::Ignored,
        };
        // The service answered: whatever paused the account is over.
        self.streak = None;
        match failure {
            None => Took::Went,
            Some(error) => Took::Failed(error),
        }
    }

    /// Where the account stands once this pass ends at `now`, failed with `failure` or not: in
    /// another full pass when one was asked for or came due, resting otherwise. What the person
    /// asked for that it didn't get to goes on after the full pass's jobs, or in a pass of its own.
    fn end(self, now: Timestamp, failure: Option<ServerError>) -> State {
        let asked = self.plan.into_iter().filter(Job::is_asked);
        let due = matches!(&self.kind, Kind::Between { next, .. } if *next <= now);
        if self.again || due {
            let mut full = Pass::full(None);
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
    fn asked(next: Timestamp, last: &Last, jobs: impl IntoIterator<Item = Job>) -> Option<Self> {
        let mut jobs = jobs.into_iter();
        let mut pass = Self::new(jobs.next()?, Kind::Between { next, last: last.clone() }, None);
        pass.plan.extend(jobs);
        Some(pass)
    }
}

/// What a job's result did to its pass.
enum Took {
    /// It wasn't the job's own.
    Ignored,
    /// The pass goes on.
    Went,
    /// The pass can't go on without it.
    Failed(ServerError),
}

/// What happens to an account's calendar syncing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The clock moved on: a full pass may be due, a pause over.
    Tick,
    /// The account's calendars have requests due
    /// ([`CalendarStore::requests_due`](crate::CalendarStore::requests_due)).
    Due,
    /// The person asked for their calendars now, or gave the account credentials.
    Refresh,
    /// The way to services may have opened again: the network changed, the computer woke.
    Reconnect,
    /// The person looks at their calendars: a full pass, when the last ended over
    /// [`LOOKED_AFTER`] ago. Nothing is asked of the service while paused or signed out.
    Look,
    /// The person went back past the horizon: each calendar is read for its stretch before it
    /// ([`Past::wanted`]), between passes or after the jobs of the pass under way. Paused or signed
    /// out, they are not.
    LookBack(Vec<(CalendarId, Window)>),
    /// The person asked for the events the service's search finds for words, on calendars they
    /// see: each calendar is searched for its words, between passes or after the jobs of the pass
    /// under way, in place of what an earlier search had yet to start. Paused or signed out, they
    /// are not.
    Search(Vec<(CalendarId, String)>),
    /// The person asked for the calendar its service knows by this id on the account's list: it is
    /// added after the job under way, or in a pass of its own between full passes. Paused, the
    /// account tries again with it first; signed out, it isn't asked.
    Subscribe(String),
    /// The calendar asked for is on the account's list, and the store took it: it is read next
    /// when some, the weeks around today first.
    Subscribed(Option<CalendarId>),
    /// The worker read the calendar list and the store took it: these calendars are read, in this
    /// order.
    Listed(Vec<CalendarId>),
    /// A page of the calendar being read was applied.
    Read(Progress),
    /// The requests handed over were answered.
    Performed,
    /// The job failed.
    Failed(ServerError),
}

/// Where reading a calendar stands after a page of it was applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    /// More of it is read next: from `page`, or from the start of the read its listing calls for
    /// when none.
    More { page: Option<Page> },
    /// The weeks around today are read: the rest is read once the pass's other calendars have
    /// been looked at.
    Later,
    /// It is read up to the present.
    Done,
}

/// What a step asks of whoever keeps the account's calendar syncing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Nothing that shows.
    None,
    /// Only where syncing stands changed: show it.
    Changed,
    /// Read the calendar list. At the start of a full pass (`hurry`), first make whatever waits
    /// for a later try due at once ([`CalendarStore::hurry`](crate::CalendarStore::hurry)): a full
    /// pass asks the service everything.
    List { hurry: bool },
    /// Hand over the requests that are due ([`CalendarStore::claim`](crate::CalendarStore::claim)).
    Perform,
    /// Read a page of `calendar`'s events: the one `page` names, or the first of the read its
    /// listing calls for ([`EventRead::of`]).
    Read { calendar: CalendarId, page: Option<Page> },
    /// Add the calendar its service knows by `remote` to the account's list.
    Subscribe { remote: String },
}

/// Moves an account's calendar syncing in `state` on by `event`, which came at `now`.
pub fn step(state: &mut State, event: Event, now: Timestamp) -> Effect {
    match state {
        State::Resting { next, last } => match event {
            Event::Tick if *next <= now => enter(state, State::Working(Pass::full(None))),
            Event::Look if last.older_than(LOOKED_AFTER, now) => enter(state, State::Working(Pass::full(None))),
            Event::Refresh | Event::Reconnect => enter(state, State::Working(Pass::full(None))),
            Event::Due => {
                let pass = Pass::between(*next, last.clone());
                enter(state, State::Working(pass))
            }
            Event::LookBack(stretches) => {
                let reads = stretches.into_iter().map(|(calendar, window)| (calendar, EventRead::Past(window)));
                read_aside(state, reads.collect())
            }
            Event::Search(searches) => {
                let reads = searches.into_iter().map(|(calendar, words)| (calendar, EventRead::Matching(words)));
                read_aside(state, reads.collect())
            }
            Event::Subscribe(remote) => {
                let pass = Pass::new(Job::Subscribe(remote), Kind::Between { next: *next, last: last.clone() }, None);
                enter(state, State::Working(pass))
            }
            _ => Effect::None,
        },
        State::Working(pass) => match event {
            Event::Tick => {
                if matches!(&pass.kind, Kind::Between { next, .. } if *next <= now) {
                    pass.again = true;
                }
                Effect::None
            }
            Event::Look => {
                if matches!(&pass.kind, Kind::Between { last, .. } if last.older_than(LOOKED_AFTER, now)) {
                    pass.again = true;
                }
                Effect::None
            }
            Event::Due => {
                pass.due = true;
                Effect::None
            }
            Event::LookBack(stretches) => {
                let reads = stretches.into_iter().map(|(calendar, window)| (calendar, EventRead::Past(window)));
                pass.plan.extend(reads.map(Job::read_aside));
                Effect::None
            }
            Event::Search(searches) => {
                pass.plan.retain(|job| !job.searches());
                let reads = searches.into_iter().map(|(calendar, words)| (calendar, EventRead::Matching(words)));
                pass.plan.extend(reads.map(Job::read_aside));
                Effect::None
            }
            Event::Subscribe(remote) => {
                pass.subscribe_next(remote);
                Effect::None
            }
            Event::Refresh | Event::Reconnect => {
                pass.again |= !pass.covers_full_pass();
                Effect::None
            }
            Event::Failed(error) if error.stops_all() => {
                let stopped = stopped(pass.streak.take(), error, now);
                enter(state, stopped)
            }
            result => match pass.took(result) {
                Took::Ignored => Effect::None,
                Took::Went => next(state, now),
                Took::Failed(error) => {
                    let ended = mem::replace(pass, Pass::full(None)).end(now, Some(error));
                    enter(state, ended)
                }
            },
        },
        State::Paused { until, error, failures } => {
            let resume = match &event {
                Event::Tick => *until <= now,
                Event::Refresh | Event::Subscribe(_) => true,
                Event::Reconnect => matches!(error, ServerError::Unavailable(_)),
                _ => false,
            };
            if !resume {
                return Effect::None;
            }
            let mut pass = Pass::full(Some(Streak { error: error.clone(), failures: *failures }));
            if let Event::Subscribe(remote) = event {
                pass.first(Job::Subscribe(remote));
            }
            enter(state, State::Working(pass))
        }
        State::SignedOut => match event {
            Event::Refresh => enter(state, State::Working(Pass::full(None))),
            _ => Effect::None,
        },
    }
}

/// Starts a pass between full passes from `state`, resting, that makes `reads` apart from keeping
/// the calendars in step, each of its calendar; none when there are none.
fn read_aside(state: &mut State, reads: Vec<(CalendarId, EventRead)>) -> Effect {
    let State::Resting { next, last } = state else { return Effect::None };
    match Pass::asked(*next, last, reads.into_iter().map(Job::read_aside)) {
        Some(pass) => enter(state, State::Working(pass)),
        None => Effect::None,
    }
}

/// Puts the account in `new`, saying what that asks.
fn enter(state: &mut State, new: State) -> Effect {
    *state = new;
    match state {
        State::Working(pass) => pass.job.effect(),
        _ => Effect::Changed,
    }
}

/// Starts the next job of the pass in `state`, or ends the pass at `now` when none is left.
fn next(state: &mut State, now: Timestamp) -> Effect {
    let State::Working(pass) = state else { return Effect::None };
    let job = if mem::take(&mut pass.due) { Some(Job::Perform) } else { pass.plan.pop_front() };
    match job {
        Some(job) => {
            pass.job = job;
            pass.job.effect()
        }
        None => {
            let ended = mem::replace(pass, Pass::full(None)).end(now, None);
            enter(state, ended)
        }
    }
}

/// Where a failure that stops everything leaves the account at `now`, after `streak`.
fn stopped(streak: Option<Streak>, error: ServerError, now: Timestamp) -> State {
    if error == ServerError::NoCredentials {
        return State::SignedOut;
    }
    let failures = match streak {
        Some(streak) if streak.error.is_like(&error) => streak.failures + 1,
        _ => 1,
    };
    State::Paused { until: now + error.pause_after(failures), error, failures }
}

#[cfg(test)]
mod tests;
