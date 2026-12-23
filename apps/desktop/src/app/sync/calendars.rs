//! Keeping each account's calendars in step with its calendar service, beside its mail: a Google
//! account's through Google Calendar, a demo account's with a service in Ore's memory. Each such
//! account has a calendar worker of its own, apart from its mail's, which holds its calendar session
//! and does one job at a time ([`calendar::run`]). The account's calendar syncing
//! ([`calendar::Syncing`]) runs here, on the window's thread, between that worker and the
//! [`CalendarStore`], and its timers share the mail's wake.
//!
//! An account gone takes its calendars with it, from the store too. A change its service didn't take
//! is told to the person ([`told`]). A worker that stops on its own has met a problem of Ore's: the
//! person is told, and Get Mail starts another. A calendar the person asked to add waits for its
//! service's answer, which [`CalendarSyncs::take_added`] gives, and so does asking when people are
//! busy ([`CalendarSyncs::take_found`]); what an account's worker stopped before asking for is
//! answered with that.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::mpsc::{Receiver, SendError, Sender, TryRecvError};

use ore_calendar::busy::{BusyQuery, BusyTimes};
use ore_calendar::request::{RequestId, Work};
use ore_calendar::sync::{Event, Searched, State};
use ore_calendar::{CalendarId, CalendarStore, Setback, Window};
use ore_core::sync::Status;
use ore_core::{Account, AccountId, MailStore, ServerError, Timestamp};
use ore_sync::CalendarSession;
use ore_sync::calendar::{self, Done, Job, Syncing};
use ore_ui::format;
use rune::Tx;

use super::{Servers, Stopped, Syncs, title};
use crate::App;
use crate::app::serving::serve;
use crate::app::wake::Wake;

/// Each account's calendar syncing, and the workers doing its jobs.
#[derive(Default)]
pub(super) struct CalendarSyncs {
    /// The accounts whose calendars are kept up to date, each with its worker.
    lines: BTreeMap<AccountId, Line>,
    /// The accounts whose calendar services Ore doesn't reach, kept here alone.
    unreached: BTreeSet<AccountId>,
    /// The accounts whose calendar workers stopped or couldn't start, kept here alone until Get Mail.
    stopped: BTreeSet<AccountId>,
    /// The calendars asked to be added that no service will be asked for, as their accounts'
    /// calendars aren't kept up to date, until taken.
    given_up: Vec<Added>,
    /// The questions of when people are busy that no service will be asked, for the same reason,
    /// until taken.
    unasked: Vec<Found>,
}

/// How adding a calendar the person asked for went: whether the calendar `account`'s service knows
/// by `remote` is on its list, as the store's calendar, or why it isn't.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Added {
    pub(super) account: AccountId,
    pub(super) remote: String,
    pub(super) result: Result<CalendarId, ServerError>,
}

impl Added {
    /// How adding each of `ended`, by its account's service's id, went for `account`.
    fn all(account: AccountId, ended: Vec<(String, Result<CalendarId, ServerError>)>) -> impl Iterator<Item = Self> {
        ended.into_iter().map(move |(remote, result)| Self { account, remote, result })
    }
}

/// What asking `account`'s calendar service when the people of `query` are busy came to: when each
/// is, or why that isn't known.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) account: AccountId,
    pub(super) query: BusyQuery,
    pub(super) result: Result<BusyTimes, ServerError>,
}

impl Found {
    /// What `account`'s question `ended` with, once it has.
    fn ended(account: AccountId, ended: Option<(BusyQuery, Result<BusyTimes, ServerError>)>) -> Option<Self> {
        ended.map(|(query, result)| Self { account, query, result })
    }
}

/// What moving the accounts' calendar syncing on came to.
#[derive(Debug, Default)]
pub(super) struct Polled {
    /// Whether the calendars changed, or where an account's stand.
    pub(super) changed: bool,
    /// What to tell the person, each a sentence or two.
    pub(super) problems: Vec<String>,
    /// The changes let go of, as their services refused them or had lost what they changed.
    pub(super) let_go: Vec<RequestId>,
}

impl CalendarSyncs {
    /// Whether Get Mail would ask any calendar service anything.
    pub(super) fn can_refresh(&self) -> bool {
        !self.lines.is_empty() || !self.stopped.is_empty()
    }

    /// Whether no account's calendar worker is at a job.
    pub(super) fn is_idle(&self) -> bool {
        !self.lines.values().any(Line::is_at_work)
    }

    /// Where keeping `account`'s calendars in step stands; None when Ore doesn't keep them.
    fn status(&self, account: AccountId) -> Option<Status> {
        self.lines.get(&account).map(|line| line.syncing.state().status())
    }

    /// When an account's calendars were last read whole, of those that stand where that left them.
    fn synced_at(&self) -> Option<Timestamp> {
        self.lines.values().filter_map(|line| line.syncing.state().synced_at()).max()
    }

    /// Why calendar `id` of `account` couldn't be read in the last full pass, when it couldn't.
    fn unread(&self, account: AccountId, id: CalendarId) -> Option<ServerError> {
        let line = self.lines.get(&account)?;
        let unread = line.syncing.state().unread();
        unread.iter().find(|(calendar, _)| *calendar == id).map(|(_, why)| why.clone())
    }

    /// When an account's calendars next have something to do on their own.
    pub(super) fn next_wake(&self, store: &CalendarStore) -> Option<Timestamp> {
        self.lines.values().filter_map(|line| line.syncing.next_wake(store)).min()
    }

    /// Follows the accounts in `mail`, reaching their calendar services through `servers`, then
    /// takes in what their workers finished and starts what came due by `now`.
    pub(super) fn poll(
        &mut self,
        servers: &mut dyn Servers,
        mail: &MailStore,
        store: &mut CalendarStore,
        now: Timestamp,
        wake: &Wake,
    ) -> Polled {
        let mut polled = Polled::default();
        self.follow(servers, mail, store, now, wake, &mut polled.problems);
        let mut stopped = Vec::new();
        for (&account, line) in &mut self.lines {
            let mut setbacks = Vec::new();
            match line.poll(store, now, &mut setbacks) {
                Ok(moved) => polled.changed |= moved,
                Err(Stopped) => stopped.push(account),
            }
            polled.problems.extend(told(title(mail, account), store, &setbacks));
            polled.let_go.extend(setbacks.iter().filter_map(Setback::let_go));
        }
        polled.changed |= !stopped.is_empty();
        polled.problems.extend(self.stop(mail, store, stopped, now));
        polled
    }

    /// Has each account's calendar service take what changed here by `now`, none of it held any
    /// longer, and takes in what their workers finished: whether one has yet to answer for a change.
    pub(super) fn finish_changes(&mut self, store: &mut CalendarStore, now: Timestamp) -> bool {
        store.end_hold(now);
        self.lines.retain(|_, line| line.poll(store, now, &mut Vec::new()).is_ok());
        self.lines.iter().any(|(&account, line)| line.is_at_work() && store.awaits_answer(account, now))
    }

    /// Keeps the calendars of each account in `mail` up to date that aren't already, from `now`,
    /// when Ore reaches its calendar service; an account gone stops being, its worker ending once it
    /// is done with its job, and its calendars leave `store`. Says in `problems` what couldn't start.
    pub(super) fn follow(
        &mut self,
        servers: &mut dyn Servers,
        mail: &MailStore,
        store: &mut CalendarStore,
        now: Timestamp,
        wake: &Wake,
        problems: &mut Vec<String>,
    ) {
        let kept = |account: &AccountId| mail.account(*account).is_some();
        self.lines.retain(|account, _| kept(account));
        self.unreached.retain(kept);
        self.stopped.retain(kept);
        for gone in store.accounts().into_iter().filter(|account| !kept(account)) {
            store.remove_account(gone);
        }
        for account in mail.accounts() {
            let id = account.id;
            if self.lines.contains_key(&id) || self.unreached.contains(&id) || self.stopped.contains(&id) {
                continue;
            }
            problems.extend(self.start(servers, account, Syncing::new(id, now), wake));
        }
    }

    /// Keeps `account`'s calendars up to date from where `syncing` stands, by a worker of its own,
    /// when Ore reaches its calendar service. What to tell the person when the worker couldn't start.
    fn start(&mut self, servers: &mut dyn Servers, account: &Account, syncing: Syncing, wake: &Wake) -> Option<String> {
        let id = account.id;
        let Some(session) = servers.calendar(account) else {
            self.unreached.insert(id);
            return None;
        };
        match Line::start(syncing, session, wake) {
            Ok(line) => {
                self.lines.insert(id, line);
                None
            }
            Err(err) => {
                self.stopped.insert(id);
                let title = account.title();
                Some(format!("Ore couldn’t start keeping {title}’s calendars up to date: {err}. Get Mail tries again."))
            }
        }
    }

    /// Get Mail, and Refresh Calendars: asks every account's calendar service what changed, now,
    /// another worker taking the place of each that stopped.
    pub(super) fn refresh(
        &mut self,
        servers: &mut dyn Servers,
        mail: &MailStore,
        store: &mut CalendarStore,
        now: Timestamp,
        wake: &Wake,
    ) -> Vec<String> {
        let mut problems = Vec::new();
        for account in std::mem::take(&mut self.stopped) {
            problems.extend(self.restart(servers, mail, account, now, wake));
        }
        problems.extend(self.tell_all(mail, store, &Event::Refresh, now));
        problems
    }

    /// Has another worker take the place of `account`'s, which stopped: it reads first, as handing
    /// over a change may be what stopped it. What to tell the person when it couldn't start.
    fn restart(
        &mut self,
        servers: &mut dyn Servers,
        mail: &MailStore,
        account: AccountId,
        now: Timestamp,
        wake: &Wake,
    ) -> Option<String> {
        self.start(servers, mail.account(account)?, Syncing::restarted(account, now), wake)
    }

    /// The person signed in to `account` again: its calendar service is asked what changed, now,
    /// another worker taking the place of one that stopped.
    pub(super) fn signed_in(
        &mut self,
        servers: &mut dyn Servers,
        mail: &MailStore,
        store: &mut CalendarStore,
        account: AccountId,
        now: Timestamp,
        wake: &Wake,
    ) -> Vec<String> {
        if self.stopped.remove(&account) {
            return self.restart(servers, mail, account, now, wake).into_iter().collect();
        }
        self.tell(mail, store, account, Event::SignedIn, now)
    }

    /// Moves `account`'s calendar syncing on by `event` at `now`. Nothing happens to an account whose
    /// calendars aren't kept.
    fn tell(
        &mut self,
        mail: &MailStore,
        store: &mut CalendarStore,
        account: AccountId,
        event: Event,
        now: Timestamp,
    ) -> Vec<String> {
        let Some(line) = self.lines.get_mut(&account) else { return Vec::new() };
        match line.handle(store, event, now) {
            Ok(()) => Vec::new(),
            Err(Stopped) => self.stop(mail, store, vec![account], now),
        }
    }

    /// Moves every account's calendar syncing on by `event` at `now`.
    pub(super) fn tell_all(
        &mut self,
        mail: &MailStore,
        store: &mut CalendarStore,
        event: &Event,
        now: Timestamp,
    ) -> Vec<String> {
        self.move_each(mail, store, now, |syncing, store| syncing.handle(store, event.clone(), now))
    }

    /// The person sees `window` of the calendars shown at `now`: each account's are read for what
    /// of it isn't here yet ([`Syncing::see`]).
    fn see(&mut self, mail: &MailStore, store: &mut CalendarStore, window: Window, now: Timestamp) -> Vec<String> {
        self.move_each(mail, store, now, |syncing, store| syncing.see(store, window, now))
    }

    /// The person asked at `now` for the events each account's calendar service finds for each of
    /// `words`, on the calendars they see.
    fn search(&mut self, mail: &MailStore, store: &mut CalendarStore, words: &[String], now: Timestamp) -> Vec<String> {
        self.move_each(mail, store, now, |syncing, store| syncing.search(store, words.to_vec(), now))
    }

    /// The person asked at `now` for the calendar `account`'s service knows by `remote` on its list:
    /// what to tell them of a worker that stopped. How it went comes from
    /// [`take_added`](Self::take_added).
    fn add(
        &mut self,
        mail: &MailStore,
        store: &mut CalendarStore,
        account: AccountId,
        remote: String,
        now: Timestamp,
    ) -> Vec<String> {
        let Some(line) = self.lines.get_mut(&account) else {
            self.given_up.push(Added { account, remote, result: Err(not_kept()) });
            return Vec::new();
        };
        let job = line.syncing.add(store, remote, now);
        match line.hand_over(store, job, now) {
            Ok(()) => Vec::new(),
            Err(Stopped) => self.stop(mail, store, vec![account], now),
        }
    }

    /// How adding each calendar the person asked for went, since this was last asked: those still
    /// being added are followed on.
    fn take_added(&mut self) -> Vec<Added> {
        let mut added = std::mem::take(&mut self.given_up);
        for (&account, line) in &mut self.lines {
            added.extend(Added::all(account, line.syncing.take_added()));
        }
        added
    }

    /// The person asked at `now` when the people of `query` are busy, of `account`'s calendar
    /// service: what to tell them of a worker that stopped. What it said comes from
    /// [`take_found`](Self::take_found).
    fn find_busy(
        &mut self,
        mail: &MailStore,
        store: &mut CalendarStore,
        account: AccountId,
        query: BusyQuery,
        now: Timestamp,
    ) -> Vec<String> {
        let Some(line) = self.lines.get_mut(&account) else {
            self.unasked.push(Found { account, query, result: Err(not_kept()) });
            return Vec::new();
        };
        let job = line.syncing.find_busy(store, query, now);
        match line.hand_over(store, job, now) {
            Ok(()) => Vec::new(),
            Err(Stopped) => self.stop(mail, store, vec![account], now),
        }
    }

    /// What asking when people are busy came to at each account, since this was last asked: what
    /// is still being asked is followed on.
    fn take_found(&mut self) -> Vec<Found> {
        let mut found = std::mem::take(&mut self.unasked);
        for (&account, line) in &mut self.lines {
            found.extend(Found::ended(account, line.syncing.take_busy()));
        }
        found
    }

    /// How asking for `words` stands at each account of `mail` whose calendars are kept up to date,
    /// in the person's order: None where they weren't asked for, or other words were since.
    fn searched(&self, mail: &MailStore, words: &[String]) -> Vec<(AccountId, Option<Searched>)> {
        let line = |account: &AccountId| self.lines.get(account).map(|line| (*account, line.syncing.searched(words)));
        mail.accounts().iter().filter_map(|account| line(&account.id)).collect()
    }

    /// Moves each account's calendar syncing on by `step` at `now`, handing its worker the job it
    /// starts: what to tell the person of the workers that stopped.
    fn move_each(
        &mut self,
        mail: &MailStore,
        store: &mut CalendarStore,
        now: Timestamp,
        mut step: impl FnMut(&mut Syncing, &mut CalendarStore) -> Option<Job>,
    ) -> Vec<String> {
        let mut stopped = Vec::new();
        for (&account, line) in &mut self.lines {
            let job = step(&mut line.syncing, store);
            if line.hand_over(store, job, now).is_err() {
                stopped.push(account);
            }
        }
        self.stop(mail, store, stopped, now)
    }

    /// Keeps `accounts`, whose calendar workers stopped at `now`, here alone until Get Mail, giving
    /// up on the calendars they were adding and what they were asking; the changes they were asking
    /// their services for wait to be asked again. What to tell the person.
    fn stop(
        &mut self,
        mail: &MailStore,
        store: &mut CalendarStore,
        accounts: Vec<AccountId>,
        now: Timestamp,
    ) -> Vec<String> {
        let mut problems = Vec::with_capacity(accounts.len());
        for account in accounts {
            store.lose_answers(account, now);
            if let Some(mut line) = self.lines.remove(&account) {
                line.syncing.give_up(&worker_stopped());
                self.given_up.extend(Added::all(account, line.syncing.take_added()));
                self.unasked.extend(Found::ended(account, line.syncing.take_busy()));
            }
            self.stopped.insert(account);
            let title = title(mail, account);
            problems.push(format!(
                "Ore stopped keeping {title}’s calendars up to date after a problem of its own. Get Mail tries again."
            ));
        }
        problems
    }
}

/// One account's calendars kept up to date: their syncing, and the worker doing its jobs.
struct Line {
    syncing: Syncing,
    /// Where its jobs go to the worker.
    jobs: Sender<Job>,
    /// What came of them.
    done: Receiver<Done>,
}

impl Line {
    /// An account's calendars kept up to date from where `syncing` stands through `session`, held by a
    /// worker of its own, which wakes the window through `wake` each time it is done with a job, and
    /// as it ends.
    fn start(syncing: Syncing, session: Box<dyn CalendarSession>, wake: &Wake) -> io::Result<Self> {
        #[expect(clippy::redundant_closure, reason = "a boxed session's lifetime doesn't coerce in a bound")]
        let (jobs, done) = serve("ore-calendar", session, wake, |session, job| calendar::run(session, job))?;
        Ok(Self { syncing, jobs, done })
    }

    fn is_at_work(&self) -> bool {
        matches!(self.syncing.state(), State::Working(_))
    }

    /// Takes in what the worker finished, gathering the changes that didn't go through in
    /// `setbacks`, then what came due by `now`, handing the worker its next job. Whether the
    /// syncing moved.
    fn poll(
        &mut self,
        store: &mut CalendarStore,
        now: Timestamp,
        setbacks: &mut Vec<Setback>,
    ) -> Result<bool, Stopped> {
        let mut moved = false;
        loop {
            let done = match self.done.try_recv() {
                Ok(done) => done,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Err(Stopped),
            };
            moved = true;
            let turn = self.syncing.finished(store, done, now);
            setbacks.extend(turn.setbacks);
            self.hand_over(store, turn.job, now)?;
        }
        let job = self.syncing.wake(store, now);
        moved |= job.is_some();
        self.hand_over(store, job, now)?;
        Ok(moved)
    }

    /// Moves the syncing on by `event` at `now`, handing the worker the job it starts.
    fn handle(&mut self, store: &mut CalendarStore, event: Event, now: Timestamp) -> Result<(), Stopped> {
        let job = self.syncing.handle(store, event, now);
        self.hand_over(store, job, now)
    }

    /// Hands `job` to the worker. When the worker has stopped, the job fails at once instead, so the
    /// calls it hands over are asked again later.
    fn hand_over(&mut self, store: &mut CalendarStore, job: Option<Job>, now: Timestamp) -> Result<(), Stopped> {
        let Some(job) = job else { return Ok(()) };
        let Err(SendError(job)) = self.jobs.send(job) else { return Ok(()) };
        self.syncing.finished(store, job.failed(worker_stopped()), now);
        Err(Stopped)
    }
}

/// Why what the person asked of an account's calendar service won't be asked: Ore isn't keeping its
/// calendars up to date.
fn not_kept() -> ServerError {
    ServerError::Unavailable(
        "Ore isn’t keeping this account’s calendars up to date right now. Get Mail tries again.".to_owned(),
    )
}

/// Why what an account's calendar worker was to do won't be done: it stopped.
fn worker_stopped() -> ServerError {
    ServerError::Unavailable("Ore’s calendar worker for this account stopped. Get Mail starts it again.".to_owned())
}

/// What to tell the person of the changes to `account`'s calendars that didn't go through, each
/// kind of setback in a sentence or two: none when every change did. An event `store` keeps unsaved
/// is named, for them to find it.
fn told(account: &str, store: &CalendarStore, setbacks: &[Setback]) -> Vec<String> {
    let mut told = Vec::new();
    let elsewhere = setbacks.iter().filter(|setback| matches!(setback, Setback::DeletedElsewhere { .. })).count();
    match elsewhere {
        0 => {}
        1 => told.push(format!("An event you changed in {account} was deleted elsewhere, so your change is let go.")),
        count => told.push(format!(
            "{count} events you changed in {account} were deleted elsewhere, so your changes are let go."
        )),
    }
    let unsaved: Vec<(RequestId, &str)> = setbacks
        .iter()
        .filter_map(|setback| match setback {
            Setback::NotSaved { request, reason } => Some((*request, reason.as_str())),
            _ => None,
        })
        .collect();
    match unsaved.as_slice() {
        [] => {}
        [(request, why)] => {
            let event = event_named(store, *request);
            told.push(format!(
                "{account} didn’t save your change to {event}. Open it to try again or discard it. {why}"
            ));
        }
        [(_, why), ..] => told.push(format!(
            "{account} didn’t save {} of your changes to events. Open each to try again or discard it. {why}",
            unsaved.len()
        )),
    }
    let mut kinds = BTreeSet::new();
    for setback in setbacks {
        if let Setback::UnsupportedKind { kind, reason, .. } = setback
            && kinds.insert(kind.as_str())
        {
            let kind = kind_name(kind);
            told.push(format!("{account} can’t keep {kind} events, so Ore won’t offer them there again. {reason}"));
        }
    }
    let refused: Vec<(&Work, &str)> = setbacks
        .iter()
        .filter_map(|setback| match setback {
            Setback::Refused { work, reason, .. } => Some((work.as_ref(), reason.as_str())),
            _ => None,
        })
        .collect();
    match refused.as_slice() {
        [] => {}
        [(work, why)] => told.push(format!("{account} {}. {why}", refusal(work))),
        [(_, why), ..] => told
            .push(format!("{account} refused {} of your changes to events, so they’re undone. {why}", refused.len())),
    }
    told
}

/// The event `request` changes, by its title in a sentence.
fn event_named(store: &CalendarStore, request: RequestId) -> String {
    let changed = store.request(request).and_then(|request| match &request.work {
        Work::Update { target, .. } => Some(target.clone()),
        work => work.events().next(),
    });
    let title = changed.as_ref().and_then(|event| store.event(event)).map(|event| event.title.trim());
    match title.filter(|title| !title.is_empty()) {
        Some(title) => format!("“{title}”"),
        None => "an event".to_owned(),
    }
}

/// What `account` did, said after its name, when it refused `work`: what the change did is undone.
fn refusal(work: &Work) -> &'static str {
    match work {
        Work::Delete { .. } => "refused to delete an event, so it’s back",
        Work::Respond { .. } => "refused your answer to an invitation, so it’s as it was",
        Work::Move { .. } => "refused to move an event, so it’s back where it was",
        Work::Restore(_) => "refused to put back an event you deleted, so it stays deleted",
        Work::ChangeCalendar { .. } => "refused your change to a calendar, so it’s as it was",
        Work::Unsubscribe { .. } => "refused to remove a calendar, so it’s back in your list",
        Work::Create(_) | Work::Update { .. } | Work::Split { .. } => "refused your change to an event, so it’s undone",
    }
}

/// A kind of event, by the name its service gives it, in the words of a sentence.
fn kind_name(name: &str) -> &str {
    match name {
        "outOfOffice" => "out-of-office",
        "focusTime" => "focus time",
        "workingLocation" => "working location",
        "fromGmail" => "from Gmail",
        other => other,
    }
}

impl App {
    /// Moves each account's calendar syncing on by `now`: takes in what its worker finished and
    /// starts what came due, and lets go of the changes that leaves nothing to take back, their
    /// notices closing by the window's clock. True when what the window shows changed.
    pub(super) fn poll_calendars(&mut self, now: Timestamp, tx: &Tx) -> bool {
        let Syncs { servers, calendars, wake, .. } = &mut self.syncs;
        let polled = calendars.poll(servers.as_mut(), &self.store, &mut self.calendars, now, wake);
        for problem in polled.problems {
            self.tell(problem);
        }
        self.forget_saved(&polled.let_go, tx.clock());
        let changed = self.answer_added() | self.answer_found() | polled.changed;
        if changed {
            ore_feature_calendar::follow(self);
        }
        changed
    }

    /// Asks `account`'s calendar service to put the calendar it knows by `remote` on the account's
    /// list: Add Calendar hears how it went, now or once the service answers.
    pub(crate) fn add_calendar(&mut self, account: AccountId, remote: String) {
        let problems = self.syncs.calendars.add(&self.store, &mut self.calendars, account, remote, format::now());
        for problem in problems {
            self.tell(problem);
        }
        self.answer_added();
    }

    /// Tells Add Calendar how adding each calendar went that the person asked for. True when any
    /// went either way.
    fn answer_added(&mut self) -> bool {
        let added = self.syncs.calendars.take_added();
        let any = !added.is_empty();
        for Added { account, remote, result } in added {
            ore_feature_calendar::calendar_added(self, account, remote, result);
        }
        any
    }

    /// Asks `account`'s calendar service when the people of `query` are busy: Find a Time hears what
    /// it said, now or once it answers.
    pub(crate) fn find_busy(&mut self, account: AccountId, query: BusyQuery) {
        let problems = self.syncs.calendars.find_busy(&self.store, &mut self.calendars, account, query, format::now());
        for problem in problems {
            self.tell(problem);
        }
        self.answer_found();
    }

    /// Tells Find a Time what each account's calendar service said of when people are busy, or why
    /// it couldn't. True when any did.
    fn answer_found(&mut self) -> bool {
        let found = self.syncs.calendars.take_found();
        let any = !found.is_empty();
        for Found { account, query, result } in found {
            ore_feature_calendar::busy_found(self, account, query, result);
        }
        any
    }

    /// The person looks at their calendars: each account's are read again when they were last
    /// read over a minute ago ([`Event::Look`]).
    pub(crate) fn look_at_calendars(&mut self) {
        let problems = self.syncs.calendars.tell_all(&self.store, &mut self.calendars, &Event::Look, format::now());
        for problem in problems {
            self.tell(problem);
        }
    }

    /// When an account's calendars were last read whole.
    pub(crate) fn calendars_synced_at(&self) -> Option<Timestamp> {
        self.syncs.calendars.synced_at()
    }

    /// The person sees `window` of the calendars shown: each account's are read for what of it
    /// isn't here yet, once.
    pub(crate) fn see_in_calendars(&mut self, window: Window) {
        let problems = self.syncs.calendars.see(&self.store, &mut self.calendars, window, format::now());
        for problem in problems {
            self.tell(problem);
        }
    }

    /// Asks each account's calendar service for the events its search finds for each of `words`,
    /// on the calendars the person sees: what they find joins the calendars.
    pub(crate) fn search_calendar_services(&mut self, words: &[String]) {
        let problems = self.syncs.calendars.search(&self.store, &mut self.calendars, words, format::now());
        for problem in problems {
            self.tell(problem);
        }
    }

    /// How asking for `words` stands at each account whose calendars are kept up to date, in the
    /// person's order: None where they weren't asked for, or other words were since.
    pub(crate) fn calendar_services_searched(&self, words: &[String]) -> Vec<(AccountId, Option<Searched>)> {
        self.syncs.calendars.searched(&self.store, words)
    }

    /// Whether there is a calendar service to ask what changed: Refresh Calendars.
    pub(crate) fn can_refresh_all_calendars(&self) -> bool {
        self.syncs.calendars.can_refresh()
    }

    /// Asks every account's calendar service what changed, now: Refresh Calendars. False when there
    /// is none to ask.
    pub(crate) fn refresh_all_calendars(&mut self) -> bool {
        if !self.syncs.calendars.can_refresh() {
            return false;
        }
        for problem in self.syncs.refresh_calendars(&self.store, &mut self.calendars, format::now()) {
            self.tell(problem);
        }
        true
    }

    /// Has `account`'s calendars read again: mail brought an invitation they don't show yet.
    pub(crate) fn await_invitation(&mut self, account: AccountId) {
        let problems =
            self.syncs.calendars.tell(&self.store, &mut self.calendars, account, Event::Invited, format::now());
        for problem in problems {
            self.tell(problem);
        }
    }

    /// Where keeping `account`'s calendars in step with its calendar service stands; None when Ore
    /// doesn't keep them.
    pub(crate) fn calendar_status(&self, account: AccountId) -> Option<Status> {
        self.syncs.calendars.status(account)
    }

    /// Why calendar `id` couldn't be read when its account's calendars were last read whole, when
    /// it couldn't: what it shows may be out of date.
    pub(crate) fn unread_calendar(&self, id: CalendarId) -> Option<ServerError> {
        let account = self.calendars.calendar(id)?.account;
        self.syncs.calendars.unread(account, id)
    }
}

#[cfg(test)]
mod tests;
