//! Keeping each account in step with its server: when Ore lists the account's mailboxes, hands the
//! server what changed here and reads what changed there, and what it does when the server can't be
//! reached or won't let Ore in. Each account has one state machine, [`step`]. Whoever keeps it runs
//! what each step asks ([`Effect`]): the talking on the account's worker, the applying in the
//! store. It then tells the machine how that went ([`Event`]).
//!
//! The work comes in *passes*, one job at a time. A full pass lists the mailboxes, then reads each
//! scope the server is read by, in the order it gives. One comes [`FULL_PASS_EVERY`], when the
//! person asks for mail, and when the way to the server may have opened again. Changes made here
//! go to the server as they come due: before the next job of a pass, or in a short pass of their own
//! between full passes. A scope the server says changed, unasked (IMAP IDLE), is read the same way:
//! next in a pass under way, or in a short pass between full passes. Older mail the person asks for
//! is read back the same way, a batch at a time, before the pass's other scopes. A scope whose new mail
//! is in, with much left to say of old mail all the same, says the rest of it once every other has
//! given its own new mail. A failure of one thing (a scope the server won't read) lets the pass go on.
//! One that stops everything (no connection, too many requests, a sign-in turned down) pauses the
//! account, longer each time in a row. The way to the server opening again starts that count afresh
//! ([`Event::Reconnect`]), as does the person signing in again ([`Event::SignedIn`]).
//!
//! Handing over goes before reading, so that the server has what changed here before it says how the
//! mail stands. Where handing over is what stopped everything, the pass after reads first and hands
//! over last ([`Order`]): one change a server keeps dropping never keeps new mail away.

use std::collections::VecDeque;
use std::{iter, mem};

use jiff::{SignedDuration, Timestamp};

use crate::{Rest, SyncScope};

pub use server_error::ServerError;

mod server_error;

/// How long after a full pass ends the next one starts, unless something brings it sooner.
pub const FULL_PASS_EVERY: SignedDuration = SignedDuration::from_mins(5);

/// How long after a failure a server is tried again when the way to it may have opened meanwhile:
/// time for the network to come up, and the most often a server that is down is tried however often
/// the way seems to open.
const TRY_AGAIN_AFTER: SignedDuration = SignedDuration::from_secs(5);

/// How soon a full pass comes after a scope the server said changed couldn't be read, or wasn't as
/// the pass failed first: the server may never say so again.
const READ_AGAIN_AFTER: SignedDuration = SignedDuration::from_secs(30);

/// Where keeping one account in step with its server stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Between passes: the next full pass starts at `next`. `last` says how the last one ended.
    Resting { next: Timestamp, last: Last },
    /// A pass is under way.
    Working(Pass),
    /// Failures that stop everything paused syncing from `since` until `until`: `error` is the
    /// `failures`th like it in a row, none of them counting once the way to the server may have
    /// opened again. The pass after it goes in `order`.
    Paused { since: Timestamp, until: Timestamp, error: ServerError, failures: u32, order: Order },
    /// Ore has no credentials for the account. Nothing is tried until the person gives some.
    SignedOut,
}

impl State {
    /// An account not yet synced since Ore opened: its first full pass is due at `now`.
    pub fn new(now: Timestamp) -> Self {
        Self::Resting { next: now, last: Last::Never }
    }

    /// An account whose worker stopped, as another starts at `now`. Handing over a change may be
    /// what stopped it, so the full pass due reads first: one that does so each time never keeps new
    /// mail away.
    pub fn restarted(now: Timestamp) -> Self {
        let error = ServerError::Unavailable("Ore’s worker for this account stopped.".to_owned());
        Self::Paused { since: now, until: now, error, failures: 0, order: Order::ReadFirst }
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

    /// Why nothing more is to be asked of the server for now, when the account waits for the
    /// person to sign in again: each sign-in a server refuses brings it closer to locking the
    /// account. None when Ore may ask.
    pub fn waits_for_sign_in(&self) -> Option<ServerError> {
        match self {
            Self::SignedOut => Some(ServerError::NoCredentials),
            Self::Paused { error: error @ ServerError::SignInRefused(_), .. } => Some(error.clone()),
            Self::Resting { .. } | Self::Working(_) | Self::Paused { .. } => None,
        }
    }

    /// When the last full pass ended, having reached the server, while the account stands where it
    /// left it: resting after it, or between it and the next. None before any, during a full pass,
    /// while paused or signed out, and when the last couldn't list the mailboxes or hand over
    /// requests.
    pub fn synced_at(&self) -> Option<Timestamp> {
        let last = match self {
            Self::Resting { last, .. } | Self::Working(Pass { kind: Kind::Between { last, .. }, .. }) => last,
            Self::Working(_) | Self::Paused { .. } | Self::SignedOut => return None,
        };
        match last {
            Last::Synced { at, .. } => Some(*at),
            Last::Never | Last::Failed(_) => None,
        }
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

    /// Whether it reads `scope` back for older mail, now or later in the pass under way
    /// ([`Event::Older`]).
    pub fn loads_older(&self, scope: &SyncScope) -> bool {
        matches!(self, Self::Working(pass) if pass.reads_back(scope))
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

    /// Whether the server was lost, and no full pass has got to its end since: it wasn't reached
    /// yet since Ore opened, a failure stopped everything, the way to it may have closed for a while
    /// ([`Event::Reconnect`]), or it may have turned Ore away until the person signed in again
    /// ([`Event::SignedIn`]). Once one has, mail that waits for a later try is worth trying
    /// at once ([`MailStore::hurry_outbox`](crate::MailStore::hurry_outbox)). An answer alone
    /// doesn't say so: a server may answer and be gone again, over and over.
    pub fn lost_server(&self) -> bool {
        match self {
            Self::Resting { last, .. } => last.reach() != Reach::Held,
            Self::Working(pass) => pass.reach != Reach::Held,
            Self::Paused { .. } | Self::SignedOut => true,
        }
    }

    /// Has no wait last longer from `now` than it was to: one counted by a clock set back since would
    /// go on for as much longer.
    fn bound_waits(&mut self, now: Timestamp) {
        match self {
            Self::Resting { next, .. } | Self::Working(Pass { kind: Kind::Between { next, .. }, .. }) => {
                *next = (*next).min(now + FULL_PASS_EVERY);
            }
            Self::Paused { since, until, error, failures, .. } => {
                *since = (*since).min(now);
                *until = (*until).min(now + error.pause_after(*failures));
            }
            Self::Working(_) | Self::SignedOut => {}
        }
    }
}

/// How the last full pass ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Last {
    /// None has ended since Ore opened.
    Never,
    /// It ended at `at`, having read every scope but those `skipped`, each failed for its reason.
    Synced { at: Timestamp, skipped: Vec<(SyncScope, ServerError)> },
    /// The mailboxes couldn't be listed, or the requests handed over, for this reason.
    Failed(ServerError),
}

impl Last {
    /// Notes the scopes a pass between full passes `skipped`, each with why: whether the last full
    /// pass had read any of them.
    fn skip(&mut self, skipped: Vec<(SyncScope, ServerError)>) -> bool {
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
    fn read(&mut self, scope: &SyncScope) {
        if let Self::Synced { skipped, .. } = self {
            skipped.retain(|(unread, _)| unread != scope);
        }
    }

    fn status(&self) -> Status {
        match self {
            Self::Never => Status::Updated(None),
            Self::Synced { at, skipped } => match skipped.first() {
                Some((_, why)) => Status::Failed(why.clone()),
                None => Status::Updated(Some(*at)),
            },
            Self::Failed(why) => Status::Failed(why.clone()),
        }
    }

    /// How the server stands for a pass that starts after it.
    fn reach(&self) -> Reach {
        match self {
            Self::Never => Reach::Lost { streak: None },
            Self::Synced { .. } | Self::Failed(_) => Reach::Held,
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

/// A pass under way: the job with the account's worker, and what comes after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pass {
    job: Job,
    /// The jobs after it, in order: what the person asked for first, the rest of what scopes have to say
    /// of old mail last.
    plan: VecDeque<Job>,
    kind: Kind,
    order: Order,
    /// Requests came due during the job: they are handed over in their turn (`order`).
    due: bool,
    /// A full pass this one doesn't make was asked for: it starts once this one ends.
    again: bool,
    reach: Reach,
    /// The scopes this pass couldn't read, each with why.
    skipped: Vec<(SyncScope, ServerError)>,
}

/// What a pass is for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    /// Listing the mailboxes and reading every scope.
    Full,
    /// Between full passes, handing over requests that came due, reading a scope the server said
    /// changed or reading one back for older mail, then resting as before: until `next`, the last
    /// full pass having ended as `last` says.
    Between { next: Timestamp, last: Last },
}

/// When a pass hands over the requests that came due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Before its next job: the server has what changed here before it says how the mail stands.
    HandOverFirst,
    /// Once it has read every scope, or the last of them has said some of what it has to: handing
    /// over is what stopped the pass before.
    ReadFirst,
}

/// Whether the server is in reach, as far as a pass knows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Reach {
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
struct Streak {
    error: ServerError,
    failures: u32,
}

/// One job of a pass, which the account's worker does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Job {
    /// Listing the mailboxes, to read the scopes the server gives for them, what waits for a later
    /// try due at once first when in a `hurry`.
    List { hurry: bool },
    /// Listing the mailboxes again, for a change set of the read that named one the store didn't
    /// know, before reading again.
    Relist(Read),
    /// Handing over the requests that are due.
    Perform,
    /// Reading a scope; `relisted` once the mailboxes were listed again for it.
    Read { read: Read, relisted: bool },
}

/// Which way a job reads a scope.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Read {
    /// On: what changed since the store last read it.
    On(SyncScope),
    /// On, its new mail being in: what it has left to say is of old mail, and waits for the others.
    Rest(SyncScope),
    /// Back: a batch of the mail older than the oldest the scope was read back to.
    Back(SyncScope),
}

impl Read {
    /// The scope it reads.
    fn scope(&self) -> &SyncScope {
        match self {
            Self::On(scope) | Self::Rest(scope) | Self::Back(scope) => scope,
        }
    }
}

impl Job {
    /// What starting it asks.
    fn effect(&self) -> Effect {
        match self {
            Self::List { hurry } => Effect::List { hurry: *hurry },
            Self::Relist(_) => Effect::List { hurry: false },
            Self::Perform => Effect::Perform,
            Self::Read { read: Read::On(scope) | Read::Rest(scope), .. } => Effect::Sync(scope.clone()),
            Self::Read { read: Read::Back(scope), .. } => Effect::Older(scope.clone()),
        }
    }

    /// Reading `scope` on from where the store read it up to.
    fn sync(scope: SyncScope) -> Self {
        Self::Read { read: Read::On(scope), relisted: false }
    }

    /// The scope it reads on, whatever it has left to say.
    fn reads_on(&self) -> Option<&SyncScope> {
        match self {
            Self::Read { read: Read::On(scope) | Read::Rest(scope), .. } => Some(scope),
            _ => None,
        }
    }

    /// Whether it reads on a scope that may have new mail yet.
    fn reads_new(&self) -> bool {
        matches!(self, Self::Read { read: Read::On(_), .. })
    }

    /// Whether it reads `scope` back for older mail, or lists the mailboxes again to.
    fn reads_back(&self, scope: &SyncScope) -> bool {
        matches!(self, Self::Read { read: Read::Back(back), .. } | Self::Relist(Read::Back(back)) if back == scope)
    }
}

impl Pass {
    /// A full pass, the server standing as `reach` says.
    fn full(reach: Reach) -> Self {
        Self::new(Job::List { hurry: true }, Kind::Full, reach)
    }

    /// A pass between full passes that starts with `job`: handing over requests, reading a scope
    /// the server said changed, or reading one back for older mail.
    fn between(job: Job, next: Timestamp, last: Last) -> Self {
        let reach = last.reach();
        Self::new(job, Kind::Between { next, last }, reach)
    }

    fn new(job: Job, kind: Kind, reach: Reach) -> Self {
        Self {
            job,
            plan: VecDeque::new(),
            kind,
            order: Order::HandOverFirst,
            due: false,
            again: false,
            reach,
            skipped: Vec::new(),
        }
    }

    /// The full pass after a pause, in `order`. What waits for a later try is due at once in a
    /// `hurry`: always, but where a request is what stopped everything, which then keeps its own wait.
    fn resumed(reach: Reach, order: Order, hurry: bool) -> Self {
        let hurry = hurry || order == Order::HandOverFirst;
        Self { job: Job::List { hurry }, order, ..Self::full(reach) }
    }

    /// Whether it lists the mailboxes and reads every scope, rather than only handing over requests.
    pub fn is_full(&self) -> bool {
        self.kind == Kind::Full
    }

    /// Whether it makes the full pass asked for now: a full pass that has yet to list the mailboxes.
    fn covers_full_pass(&self) -> bool {
        matches!(self.job, Job::List { .. })
    }

    /// `scope` was read up to the present: whatever kept it from being read before is over.
    fn has_read(&mut self, scope: &SyncScope) {
        self.skipped.retain(|(unread, _)| unread != scope);
        if let Kind::Between { last, .. } = &mut self.kind {
            last.read(scope);
        }
    }

    /// Where `error`, a failure that stops everything, leaves the account at `now`.
    fn stopped(&self, error: ServerError, now: Timestamp) -> State {
        if self.reach == Reach::Renewed && error.wants_sign_in() {
            return State::Working(Self::full(Reach::Lost { streak: None }));
        }
        if error == ServerError::NoCredentials {
            return State::SignedOut;
        }
        let failures = match &self.reach {
            Reach::Reopened | Reach::Renewed if matches!(error, ServerError::Unavailable(_)) => 0,
            Reach::Lost { streak: Some(streak) } if streak.error.is_like(&error) => streak.failures + 1,
            Reach::Held | Reach::Lost { .. } | Reach::Reopened | Reach::Renewed => 1,
        };
        let pause = if failures == 0 { TRY_AGAIN_AFTER } else { error.pause_after(failures) };
        let order = if self.job == Job::Perform { Order::ReadFirst } else { self.order };
        State::Paused { since: now, until: now + pause, error, failures, order }
    }

    /// The job after the one done, taken from the plan: none when the pass is at its end.
    fn next_job(&mut self) -> Option<Job> {
        if self.due && (self.order == Order::HandOverFirst || self.plan.is_empty()) {
            self.due = false;
            return Some(Job::Perform);
        }
        self.plan.pop_front()
    }

    /// Reads `scope` as the server said it changed, once every other scope planned has given its new
    /// mail: unless this pass plans to already.
    fn read_again(&mut self, scope: SyncScope) {
        let planned = self.plan.iter().position(|job| job.reads_on() == Some(&scope));
        if planned.is_some_and(|at| self.plan[at].reads_new()) {
            return;
        }
        // Planned for the rest of its old mail alone, it goes before that of the others now.
        planned.map(|at| self.plan.remove(at));
        let rest = self.plan.iter().position(|job| job.reads_on().is_some() && !job.reads_new());
        self.plan.insert(rest.unwrap_or(self.plan.len()), Job::sync(scope));
    }

    /// Reads on `scope`, which left `rest` to say, `relisted` as before. However much that is, what the
    /// person asked for meanwhile comes before it: the older mail they scrolled to, and, once each scope
    /// has given its new mail, what is to be handed over.
    fn read_rest(&mut self, scope: SyncScope, rest: Rest, relisted: bool) {
        if rest == Rest::Nothing {
            return self.has_read(&scope);
        }
        if !self.plan.iter().any(Job::reads_new) {
            self.order = Order::HandOverFirst;
        }
        if rest == Rest::New {
            let is_asked = |job: &&Job| matches!(job, Job::Read { read: Read::Back(_), .. });
            let asked = self.plan.iter().take_while(is_asked).count();
            self.plan.insert(asked, Job::Read { read: Read::On(scope), relisted });
        // Planned already, as the server said meanwhile that it changed, it is read on for that.
        } else if !self.plan.iter().any(|job| job.reads_on() == Some(&scope)) {
            self.plan.push_back(Job::Read { read: Read::Rest(scope), relisted });
        }
    }

    /// Reads `scope` back for older mail next, as the person asked: unless it does already.
    fn read_back(&mut self, scope: SyncScope) {
        if !self.reads_back(&scope) {
            self.plan.push_front(Job::Read { read: Read::Back(scope), relisted: false });
        }
    }

    /// Whether it reads `scope` back for older mail, now or later.
    fn reads_back(&self, scope: &SyncScope) -> bool {
        iter::once(&self.job).chain(&self.plan).any(|job| job.reads_back(scope))
    }

    /// Takes how its job went, short of a failure that stops everything.
    fn took(&mut self, result: Event) -> Took {
        let failure = match (&self.job, result) {
            (Job::List { .. }, Event::Listed(scopes)) => {
                // Each scope is to be read, those the server said changed meanwhile among them.
                self.plan.retain(|job| job.reads_on().is_none());
                self.plan.extend(scopes.into_iter().map(Job::sync));
                None
            }
            (Job::Relist(read), Event::Listed(scopes)) => {
                // One listed no more, gone or called otherwise by now, has nothing to be read.
                if scopes.contains(read.scope()) {
                    self.plan.push_front(Job::Read { read: read.clone(), relisted: true });
                }
                None
            }
            (Job::Read { read: Read::On(scope) | Read::Rest(scope), relisted }, Event::Synced { rest }) => {
                let (scope, relisted) = (scope.clone(), *relisted);
                self.read_rest(scope, rest, relisted);
                None
            }
            (Job::Perform, Event::Performed)
            // One batch of older mail at a time: the person asks again for more.
            | (Job::Read { read: Read::Back(_), .. }, Event::Synced { .. }) => None,
            (Job::Read { read, relisted: false }, Event::Unlisted) => {
                self.plan.push_front(Job::Relist(read.clone()));
                None
            }
            (Job::Read { read: Read::On(scope) | Read::Rest(scope), relisted: true }, Event::Unlisted) => {
                self.skipped.push((scope.clone(), ServerError::unlisted()));
                None
            }
            (
                Job::Read { read: Read::On(scope) | Read::Rest(scope), .. }
                | Job::Relist(Read::On(scope) | Read::Rest(scope)),
                Event::Failed(error),
            ) => {
                self.skipped.push((scope.clone(), error));
                None
            }
            // Older mail that couldn't be read is the person's to hear of, not the account's state.
            (Job::Read { read: Read::Back(_), .. } | Job::Relist(Read::Back(_)), Event::Unlisted | Event::Failed(_)) => {
                None
            }
            (Job::List { .. } | Job::Perform, Event::Failed(error)) => Some(error),
            _ => return Took::Ignored,
        };
        // The server answered: whatever paused the account is over.
        if self.reach != Reach::Held {
            self.reach = Reach::Lost { streak: None };
        }
        match failure {
            None => Took::Went,
            Some(error) => Took::Failed(error),
        }
    }

    /// Where the account stands once this pass ends at `now`, failed with `failure` or not: in
    /// another full pass when one was asked for or came due, resting otherwise. A scope the last full
    /// pass read, and this one couldn't, brings the next one sooner, and so does one this pass was to
    /// read and failed before it got to: the server may never say again that it changed. One that the
    /// last couldn't read either doesn't, so a scope that can't be read is tried at the pace of full
    /// passes.
    fn end(self, now: Timestamp, failure: Option<ServerError>) -> State {
        let due = matches!(&self.kind, Kind::Between { next, .. } if *next <= now);
        if self.again || due {
            let reach = if self.is_full() { Reach::Held } else { self.reach };
            return State::Working(Pass::full(reach));
        }
        let mut soon = self.plan.iter().any(|job| job.reads_on().is_some());
        let (next, last) = match self.kind {
            Kind::Full => (now + FULL_PASS_EVERY, Last::Synced { at: now, skipped: self.skipped }),
            Kind::Between { next, mut last } => {
                soon |= last.skip(self.skipped);
                (next, last)
            }
        };
        let next = if soon { next.min(now + READ_AGAIN_AFTER) } else { next };
        State::Resting { next, last: failure.map_or(last, Last::Failed) }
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

/// What happens to an account's syncing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The clock moved on, or was set back: a full pass may be due, a pause over.
    Tick,
    /// The account's server has requests due ([`MailStore::requests_due`](crate::MailStore::requests_due)).
    Due,
    /// The person asked for mail now (Get Mail).
    Refresh,
    /// The person signed in to the account again. Whatever paused it is over, and what failed for
    /// the credentials it had says nothing of those it has now.
    SignedIn,
    /// The way to servers may have opened again: the network changed, the computer woke. A pause for
    /// want of a connection ends, and what failed before it says nothing of the way there is now.
    Reconnect,
    /// The server said, unasked, that something changed in this scope: mail came or went, or a
    /// message's flags changed elsewhere (IMAP IDLE).
    Pushed(SyncScope),
    /// The person asked for mail in this scope older than the oldest it was read back to
    /// ([`MailStore::older_mail`](crate::MailStore::older_mail)): a batch of it is read next.
    /// Nothing is asked of the server while paused or signed out.
    Older(SyncScope),
    /// The worker listed the mailboxes and the store took them: the server is read by these scopes,
    /// in this order.
    Listed(Vec<SyncScope>),
    /// The requests handed over were answered.
    Performed,
    /// A change set of the scope being read was applied, leaving `rest` to say
    /// ([`ChangeSet::rest`](crate::ChangeSet::rest)).
    Synced { rest: Rest },
    /// A change set of the scope being read named a mailbox the store doesn't know, and was refused.
    Unlisted,
    /// The job failed.
    Failed(ServerError),
}

/// What a step asks of whoever keeps the account's syncing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Nothing that shows.
    None,
    /// Only where syncing stands changed: show it.
    Changed,
    /// List the account's mailboxes. At the start of a full pass (`hurry`), first make whatever
    /// waits for a later try due at once ([`MailStore::hurry`](crate::MailStore::hurry)): a full
    /// pass asks the server everything.
    List { hurry: bool },
    /// Hand over the requests that are due ([`MailStore::claim`](crate::MailStore::claim)).
    Perform,
    /// Read what changed in the scope since the store last read it.
    Sync(SyncScope),
    /// Read a batch of the mail in the scope older than the oldest the store read it back to.
    Older(SyncScope),
}

/// Moves an account's syncing in `state` on by `event`, which came at `now`.
pub fn step(state: &mut State, event: Event, now: Timestamp) -> Effect {
    if event == Event::Tick {
        state.bound_waits(now);
    }
    match state {
        State::Resting { next, last } => match event {
            Event::Tick if *next <= now => {
                let pass = Pass::full(last.reach());
                enter(state, State::Working(pass))
            }
            Event::Refresh => {
                let pass = Pass::full(last.reach());
                enter(state, State::Working(pass))
            }
            Event::Reconnect | Event::SignedIn => {
                enter(state, State::Working(Pass::full(Reach::Lost { streak: None })))
            }
            Event::Due => {
                let pass = Pass::between(Job::Perform, *next, last.clone());
                enter(state, State::Working(pass))
            }
            Event::Pushed(scope) => {
                let pass = Pass::between(Job::sync(scope), *next, last.clone());
                enter(state, State::Working(pass))
            }
            Event::Older(scope) => {
                let job = Job::Read { read: Read::Back(scope), relisted: false };
                let pass = Pass::between(job, *next, last.clone());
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
            Event::Due => {
                pass.due = true;
                Effect::None
            }
            Event::Refresh => {
                pass.again |= !pass.covers_full_pass();
                Effect::None
            }
            Event::Reconnect => {
                pass.again |= !pass.covers_full_pass();
                if pass.reach != Reach::Renewed {
                    pass.reach = Reach::Reopened;
                }
                Effect::None
            }
            Event::SignedIn => {
                pass.again |= !pass.covers_full_pass();
                pass.reach = Reach::Renewed;
                Effect::None
            }
            Event::Pushed(scope) => {
                pass.read_again(scope);
                Effect::None
            }
            Event::Older(scope) => {
                pass.read_back(scope);
                Effect::None
            }
            Event::Failed(error) if error.stops_all() => {
                let stopped = pass.stopped(error, now);
                enter(state, stopped)
            }
            result => match pass.took(result) {
                Took::Ignored => Effect::None,
                Took::Went => next(state, now),
                Took::Failed(error) => {
                    let ended = mem::replace(pass, Pass::full(Reach::Held)).end(now, Some(error));
                    enter(state, ended)
                }
            },
        },
        State::Paused { since, until, error, failures, order } => {
            let in_a_row = || Reach::Lost { streak: Some(Streak { error: error.clone(), failures: *failures }) };
            let pass = match event {
                Event::Tick if *until <= now => Pass::resumed(in_a_row(), *order, false),
                Event::Refresh => Pass::resumed(in_a_row(), *order, true),
                Event::SignedIn => Pass::resumed(Reach::Lost { streak: None }, *order, true),
                Event::Reconnect if matches!(error, ServerError::Unavailable(_)) => {
                    let soonest = *since + TRY_AGAIN_AFTER;
                    if now < soonest {
                        *failures = 0;
                        *until = soonest.min(*until);
                        return Effect::Changed;
                    }
                    Pass::resumed(Reach::Lost { streak: None }, *order, true)
                }
                _ => return Effect::None,
            };
            enter(state, State::Working(pass))
        }
        State::SignedOut => match event {
            Event::Refresh | Event::SignedIn => enter(state, State::Working(Pass::full(Reach::Lost { streak: None }))),
            _ => Effect::None,
        },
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
    match pass.next_job() {
        Some(job) => {
            pass.job = job;
            pass.job.effect()
        }
        None => {
            let ended = mem::replace(pass, Pass::full(Reach::Held)).end(now, None);
            enter(state, ended)
        }
    }
}

#[cfg(test)]
mod tests;
