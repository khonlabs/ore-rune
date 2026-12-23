//! Keeping each account up to date with its server. An account whose server Ore reaches has a
//! worker of its own, which holds the account's session and does one job at a time
//! ([`ore_sync::run`]). The account's syncing ([`Syncing`]) runs here, on the window's thread,
//! between that worker and the store, and every account's timers share one wake. An account whose
//! server Ore can't reach yet is kept here alone.
//!
//! Each account's messages download from its server beside its syncing ([`downloads`]): the
//! bodies the reader shows that aren't here, and those of new mail, fetched ahead, and the sources
//! the person saves or forwards as files. Its server is
//! watched beside it too ([`watching`]), so that what changes there is read as it changes.
//!
//! Older mail than the store holds is read back from the servers that hold it as the person asks
//! ([`older`]), and a search asks the servers for what they find, each account's beside its
//! syncing ([`searching`]); so is the rest of a conversation the person opens or files
//! ([`threads`]). Now and then a server is asked how all its mail stands, and what differs here is
//! read again ([`surveys`]).
//!
//! Each account's mail is sent through its server's own transport ([`Servers::transport`]), handed
//! out here so that no message is tried while its account waits for the person to sign in again.
//!
//! A Google or demo account's calendars are kept in step with its calendar service beside its mail,
//! by a worker of their own ([`calendars`]).
//!
//! An iCloud or other IMAP account is reached over the network, signed in to with the password kept
//! for it in the system's credential store, and a Gmail or Outlook account through Google's or
//! Microsoft's API, with the refresh token kept for it there ([`providers`]). A demo account keeps
//! in step with a server in Ore's memory ([`demo`]).
//!
//! As the computer wakes or its network changes, each server is reached anew ([`reconnecting`]).
//!
//! A worker ends once its account is gone. One that stops on its own has met a problem of Ore's:
//! the person is told, and Get Mail starts another.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::mpsc::{Receiver, SendError, Sender, TryRecvError};

use ore_calendar::CalendarStore;
use ore_core::sync::{Event, State, Status};
use ore_core::{Account, AccountId, Body, MailStore, MessageId, ServerError, Timestamp};
use ore_feature_composer as composer;
use ore_feature_reader as reader;
use ore_sync::{Done, Job, Pace, Session, Syncing, Transport};
use ore_ui::format;
use rune::{Tx, WakeKey};

use super::serving::serve;
use super::wake::Wake;
use crate::App;
use calendars::CalendarSyncs;
pub(crate) use downloads::Sourced;
use downloads::{Downloaded, Downloads, Finished, Wanted, worth_fetching};
use refused::Refused;
use searching::Searching;
use surveys::Surveys;
use threads::Threads;
use watching::Watcher;

mod calendars;
pub(crate) mod demo;
mod downloads;
mod leaving;
pub(crate) mod nearby;
mod older;
mod providers;
mod reconnecting;
mod refused;
mod searching;
mod surveys;
mod threads;
mod watching;

pub(crate) use providers::{Providers, Revoker, Servers, WorkerTimer};

/// Why an account whose worker stopped is kept here alone, until Get Mail.
const STOPPED: &str = "Ore stopped keeping this account up to date after a problem of its own. Get Mail tries again.";

/// Why a message the reader waits for didn't download, once the worker downloading it stopped.
const DOWNLOADS_STOPPED: &str = "Ore stopped downloading this account’s mail after a problem of its own.";

/// Why a message of an account removed meanwhile never came.
const REMOVED: &str = "Its account was removed.";

/// The wake that moves the accounts' syncing on when a pass or a request comes due, or a pause ends.
const SYNC_DUE: WakeKey = WakeKey::new(4);

/// Each account's syncing, and the workers doing its jobs.
pub(crate) struct Syncs {
    servers: Box<dyn Servers>,
    /// The accounts kept up to date, each with its worker.
    lines: BTreeMap<AccountId, Line>,
    /// The accounts whose servers Ore can't reach, kept here alone.
    unreached: BTreeSet<AccountId>,
    /// The accounts whose workers stopped or couldn't start, kept here alone until Get Mail.
    stopped: BTreeSet<AccountId>,
    /// Each account's downloads, from the first message it downloads.
    downloads: BTreeMap<AccountId, Downloads>,
    /// The search on the servers, and each account's worker asking them.
    searching: Searching,
    /// The conversations whose servers were asked for the rest of them.
    threads: Threads,
    /// Asking each account's server how all its mail stands.
    surveys: Surveys,
    /// Each account's calendars kept up to date with its calendar service.
    calendars: CalendarSyncs,
    /// How often a watch that has to ask its server does.
    pace: Pace,
    wake: Wake,
}

/// What moving the accounts' syncing on came to.
#[derive(Debug, Default)]
struct Polled {
    /// Whether the mail changed, or where an account stands.
    changed: bool,
    /// What to tell the person, each a sentence or two.
    problems: Vec<String>,
    /// The messages downloaded, each with its body or why it couldn't be had.
    downloaded: Vec<Downloaded>,
    /// The sources downloaded, each with its bytes or why they couldn't be had.
    sourced: Vec<Sourced>,
    /// The mail that arrived in each account, to tell of.
    arrived: Vec<(AccountId, Vec<MessageId>)>,
}

/// What came of asking for a message's body from its server.
pub(crate) enum Asked {
    /// It is on its way.
    Downloading,
    /// It can't be had for now, for this reason.
    Failed(ServerError),
    /// It is on no server Ore reaches: it is here alone, or its server is one Ore can't reach yet.
    Nowhere,
}

impl Syncs {
    pub(crate) fn new(servers: Box<dyn Servers>, wake: Wake) -> Self {
        Self {
            servers,
            lines: BTreeMap::new(),
            unreached: BTreeSet::new(),
            stopped: BTreeSet::new(),
            downloads: BTreeMap::new(),
            searching: Searching::default(),
            threads: Threads::default(),
            surveys: Surveys::default(),
            calendars: CalendarSyncs::default(),
            pace: Pace::EASY,
            wake,
        }
    }

    /// Whether Get Mail would ask any server or calendar service anything.
    pub(crate) fn can_refresh(&self) -> bool {
        !self.lines.is_empty() || !self.stopped.is_empty() || self.calendars.can_refresh()
    }

    /// Whether any account's server is being checked whole: a full pass, the person's or Ore's own.
    fn is_checking(&self) -> bool {
        self.lines.values().any(|line| matches!(line.syncing.state().status(), Status::Checking))
    }

    /// Where keeping `account` in step stands; None when Ore can't reach its server.
    fn status(&self, account: AccountId) -> Option<Status> {
        if let Some(line) = self.lines.get(&account) {
            return Some(line.syncing.state().status());
        }
        self.stopped.contains(&account).then(|| Status::Failed(ServerError::Unavailable(STOPPED.to_owned())))
    }

    /// What sends `account`'s mail now, or why nothing does: the account waits for the person to
    /// sign in again, which a try wouldn't change and its server would hold against it, or Ore
    /// can't send from that kind of account yet.
    pub(crate) fn transport(&mut self, account: &Account) -> Result<Box<dyn Transport>, ServerError> {
        let waiting = self.lines.get(&account.id).and_then(|line| line.syncing.state().waits_for_sign_in());
        if let Some(why) = waiting {
            return Err(why);
        }
        let unsupported =
            || ServerError::Refused(format!("Ore can’t send from {} accounts yet.", account.provider.name()));
        self.servers.transport(account).ok_or_else(unsupported)
    }

    /// What ends Ore's access to `account` at its provider, where Ore can end it itself.
    pub(crate) fn revoker(&self, account: &Account) -> Option<Revoker> {
        self.servers.revoker(account)
    }

    /// When `account`'s server was last reached, while the account stands where that left it
    /// ([`State::synced_at`]).
    fn synced_at(&self, account: AccountId) -> Option<Timestamp> {
        self.lines.get(&account)?.syncing.state().synced_at()
    }

    /// Whether any account has been kept up to date with its server since Ore opened, and stands
    /// where that left it.
    pub(crate) fn has_synced(&self) -> bool {
        self.lines.values().any(|line| line.syncing.state().synced_at().is_some())
    }

    /// Whether no account's worker is at a job, nor any message downloading, nor any server
    /// searching or saying how its mail stands, nor any calendar service read.
    pub(crate) fn is_idle(&self) -> bool {
        self.lines.values().all(|line| !matches!(line.syncing.state(), State::Working(_)))
            && self.downloads.values().all(Downloads::is_idle)
            && self.searching.is_idle()
            && self.surveys.is_idle()
            && self.calendars.is_idle()
    }

    /// When an account's mail, in `store`, or its calendars, in `calendars`, next have something to
    /// do on their own.
    fn next_wake(&self, store: &MailStore, calendars: &CalendarStore) -> Option<Timestamp> {
        let mail = self.lines.values().filter_map(|line| line.syncing.next_wake(store));
        mail.chain(self.calendars.next_wake(calendars)).min()
    }

    /// Follows the accounts in `store`, then takes in what their workers finished and starts what
    /// came due by `now`.
    fn poll(&mut self, store: &mut MailStore, now: Timestamp) -> Polled {
        let mut polled = Polled::default();
        self.follow(store, now, &mut polled.problems);
        // Before each account's syncing moves on: it reads again what a survey found in doubt.
        self.take_surveys(store, now);
        let mut stopped = Vec::new();
        let mut ahead = Vec::new();
        for (&account, line) in &mut self.lines {
            let mut taken = Taken::default();
            match line.poll(store, now, &mut taken) {
                Ok(moved) => {
                    polled.changed |= moved;
                    let watch = || store.account(account).and_then(|account| self.servers.watch(account));
                    line.watcher.follow(line.syncing.state(), watch, self.pace, &self.wake);
                }
                Err(Stopped) => stopped.push(account),
            }
            polled.problems.extend(taken.refused.told(title(store, account)));
            ahead.extend(worth_fetching(store, &taken.inserted));
            if !taken.arrived.is_empty() {
                polled.arrived.push((account, taken.arrived));
            }
        }
        polled.changed |= !stopped.is_empty();
        polled.problems.extend(self.stop(store, stopped, now));
        for message in ahead {
            self.download(store, message, Wanted::Ahead);
        }
        let before = store.revision();
        let finished = self.take_downloads(store);
        // What a message carries is learned as it is read whole.
        polled.changed |= store.revision() != before;
        (polled.downloaded, polled.sourced) = (finished.downloaded, finished.sourced);
        polled.changed |= self.take_search_answers(store);
        self.ask_surveys(store, now);
        polled
    }

    /// Asks `message`'s server for it, as `wanted`.
    fn download(&mut self, store: &MailStore, message: MessageId, wanted: Wanted) -> Asked {
        match self.downloads_of(store, message) {
            Ok(downloads) => {
                downloads.want(message, wanted);
                Asked::Downloading
            }
            Err(asked) => asked,
        }
    }

    /// The downloads of `message`'s account, started if they weren't; why nothing can be
    /// downloaded from its server when it can't.
    fn downloads_of(&mut self, store: &MailStore, message: MessageId) -> Result<&mut Downloads, Asked> {
        let synced = store.message(message).filter(|_| store.server_copy(message).is_some());
        let Some(account) = synced.map(|message| message.account) else { return Err(Asked::Nowhere) };
        let Some(line) = self.lines.get(&account) else {
            let stopped = self.stopped.contains(&account);
            return Err(if stopped {
                Asked::Failed(ServerError::Unavailable(STOPPED.to_owned()))
            } else {
                Asked::Nowhere
            });
        };
        if let Some(why) = line.syncing.state().waits_for_sign_in() {
            return Err(Asked::Failed(why));
        }
        match self.downloads.entry(account) {
            Entry::Occupied(started) => Ok(started.into_mut()),
            Entry::Vacant(unstarted) => {
                let Some(session) = store.account(account).and_then(|account| self.servers.session(account)) else {
                    return Err(Asked::Nowhere);
                };
                match Downloads::start(account, session, &self.wake) {
                    Ok(downloads) => Ok(unstarted.insert(downloads)),
                    Err(err) => Err(Asked::Failed(ServerError::Unavailable(format!(
                        "Ore couldn’t start downloading it: {err}."
                    )))),
                }
            }
        }
    }

    /// Whether any message shown already waits to be read again.
    fn reads_again(&self) -> bool {
        self.downloads.values().any(Downloads::reads_again)
    }

    /// Of the messages waiting to be read again, only the `shown` go on waiting.
    fn read_again_only(&mut self, shown: &[MessageId]) {
        for downloads in self.downloads.values_mut() {
            downloads.read_again_only(shown);
        }
    }

    /// Takes in what each account's downloads finished, keeping it in `store`, and starts the next.
    fn take_downloads(&mut self, store: &mut MailStore) -> Finished {
        let mut finished = Finished::default();
        let mut over = Vec::new();
        for (&account, downloads) in &mut self.downloads {
            let synced = self.lines.get(&account).and_then(|line| line.syncing.state().synced_at());
            let session = |account: &Account| self.servers.session(account);
            if store.account(account).is_none() {
                over.push((account, ServerError::Refused(REMOVED.to_owned())));
            } else if downloads.poll(store, synced, session, &mut finished).is_err() {
                over.push((account, ServerError::Unavailable(DOWNLOADS_STOPPED.to_owned())));
            }
        }
        for (account, why) in over {
            if let Some(downloads) = self.downloads.remove(&account) {
                downloads.left(&why, &mut finished);
            }
        }
        finished
    }

    /// Keeps each account in `store` up to date that isn't already, from `now`, when Ore reaches its
    /// server; an account gone stops being, its worker ending once it is done with its job. Says in
    /// `problems` what couldn't start.
    fn follow(&mut self, store: &MailStore, now: Timestamp, problems: &mut Vec<String>) {
        let kept = |account: &AccountId| store.account(*account).is_some();
        self.lines.retain(|account, _| kept(account));
        self.searching.follow(kept);
        self.threads.follow(kept);
        self.surveys.follow(kept);
        self.unreached.retain(kept);
        self.stopped.retain(kept);
        for account in store.accounts() {
            let id = account.id;
            if self.lines.contains_key(&id) || self.unreached.contains(&id) || self.stopped.contains(&id) {
                continue;
            }
            problems.extend(self.start(account, Syncing::new(id, now)));
        }
    }

    /// Keeps `account` up to date from where `syncing` stands, by a worker of its own, when Ore
    /// reaches its server. What to tell the person when the worker couldn't start.
    fn start(&mut self, account: &Account, syncing: Syncing) -> Option<String> {
        let id = account.id;
        let Some(session) = self.servers.session(account) else {
            self.unreached.insert(id);
            return None;
        };
        match Line::start(syncing, session, &self.wake) {
            Ok(line) => {
                self.lines.insert(id, line);
                None
            }
            Err(err) => {
                self.stopped.insert(id);
                let title = account.title();
                Some(format!("Ore couldn’t start keeping {title} up to date: {err}. Get Mail tries again."))
            }
        }
    }

    /// Follows the accounts in `store` at once, as the window's next poll would: for a scene that
    /// asks their servers something before the window first polls. What couldn't start.
    pub(crate) fn follow_now(&mut self, store: &MailStore, now: Timestamp) -> Vec<String> {
        let mut problems = Vec::new();
        self.follow(store, now, &mut problems);
        problems
    }

    /// Keeps the calendars of the accounts in `mail` in step at once, as the window's next poll
    /// would: for a scene that asks their calendar services something before the window first
    /// polls. What couldn't start.
    pub(crate) fn follow_calendars_now(
        &mut self,
        mail: &MailStore,
        calendars: &mut CalendarStore,
        now: Timestamp,
    ) -> Vec<String> {
        let mut problems = Vec::new();
        self.calendars.follow(self.servers.as_mut(), mail, calendars, now, &self.wake, &mut problems);
        problems
    }

    /// Get Mail: asks every account's server and calendar service what changed, now, another worker
    /// taking the place of each that stopped.
    fn refresh(&mut self, store: &mut MailStore, calendars: &mut CalendarStore, now: Timestamp) -> Vec<String> {
        let mut problems = Vec::new();
        for account in std::mem::take(&mut self.stopped) {
            problems.extend(self.restart(store, account, now));
        }
        self.surveys.hurry(now);
        problems.extend(self.tell_all(store, Event::Refresh, now));
        problems.extend(self.refresh_calendars(store, calendars, now));
        problems
    }

    /// Get Mail for calendars alone, as Refresh Calendars asks.
    fn refresh_calendars(&mut self, mail: &MailStore, calendars: &mut CalendarStore, now: Timestamp) -> Vec<String> {
        self.calendars.refresh(self.servers.as_mut(), mail, calendars, now, &self.wake)
    }

    /// Has another worker take the place of `account`'s, which stopped. What to tell the person when
    /// it couldn't start.
    fn restart(&mut self, store: &MailStore, account: AccountId, now: Timestamp) -> Option<String> {
        self.start(store.account(account)?, Syncing::restarted(account, now))
    }

    /// The person signed in to `account` again: its server is asked what changed, now, another worker
    /// taking the place of one that stopped.
    fn signed_in(&mut self, store: &mut MailStore, account: AccountId, now: Timestamp) -> Vec<String> {
        if self.stopped.remove(&account) {
            return self.restart(store, account, now).into_iter().collect();
        }
        self.tell(store, account, Event::SignedIn, now)
    }

    /// Moves `account`'s syncing on by `event` at `now`.
    fn tell(&mut self, store: &mut MailStore, account: AccountId, event: Event, now: Timestamp) -> Vec<String> {
        let Some(line) = self.lines.get_mut(&account) else { return Vec::new() };
        match line.handle(store, event, now) {
            Ok(()) => Vec::new(),
            Err(Stopped) => self.stop(store, vec![account], now),
        }
    }

    /// Moves every account's syncing on by `event` at `now`.
    fn tell_all(&mut self, store: &mut MailStore, event: Event, now: Timestamp) -> Vec<String> {
        let mut stopped = Vec::new();
        for (&account, line) in &mut self.lines {
            if line.handle(store, event.clone(), now).is_err() {
                stopped.push(account);
            }
        }
        self.stop(store, stopped, now)
    }

    /// Keeps `accounts`, whose workers stopped at `now`, here alone until Get Mail: what they were
    /// asking their servers for waits to be asked again. What to tell the person.
    fn stop(&mut self, store: &mut MailStore, accounts: Vec<AccountId>, now: Timestamp) -> Vec<String> {
        let mut problems = Vec::with_capacity(accounts.len());
        for account in accounts {
            store.lose_answers(account, now);
            self.lines.remove(&account);
            self.stopped.insert(account);
            let title = title(store, account);
            problems.push(format!(
                "Ore stopped keeping {title} up to date after a problem of its own. Get Mail tries again."
            ));
        }
        problems
    }
}

/// One account kept up to date: its syncing, and the worker doing its jobs.
struct Line {
    syncing: Syncing,
    /// Where its jobs go to the worker.
    jobs: Sender<Job>,
    /// What came of them.
    done: Receiver<Done>,
    /// Whether its server is watched, beside the worker.
    watcher: Watcher,
}

/// An account's worker stopped: it panicked, and with it went the job it was doing.
#[derive(Debug)]
struct Stopped;

impl Line {
    /// An account kept up to date from where `syncing` stands through `session`, held by a worker of
    /// its own, which wakes the window through `wake` each time it is done with a job, and as it ends.
    fn start(syncing: Syncing, session: Box<dyn Session>, wake: &Wake) -> io::Result<Self> {
        #[expect(clippy::redundant_closure, reason = "a boxed session's lifetime doesn't coerce in a bound")]
        let (jobs, done) = serve("ore-sync", session, wake, |session, job| ore_sync::run(session, job))?;
        Ok(Self { syncing, jobs, done, watcher: Watcher::new() })
    }

    /// Takes in what the worker finished, gathering in `taken` what the app is to act on, then what
    /// came due by `now` and what the server told of unasked, handing the worker its next job.
    /// Whether the syncing moved.
    fn poll(&mut self, store: &mut MailStore, now: Timestamp, taken: &mut Taken) -> Result<bool, Stopped> {
        let mut moved = self.take_finished(store, now, taken)?;
        moved |= self.start_due(store, now)?;
        for scope in self.watcher.take_news(self.syncing.state()) {
            self.handle(store, Event::Pushed(scope), now)?;
        }
        Ok(moved)
    }

    /// Takes in what the worker finished by `now`, gathering in `taken` what the app is to act on,
    /// and hands it the job after. Whether it finished anything.
    fn take_finished(&mut self, store: &mut MailStore, now: Timestamp, taken: &mut Taken) -> Result<bool, Stopped> {
        let mut finished = false;
        loop {
            let done = match self.done.try_recv() {
                Ok(done) => done,
                Err(TryRecvError::Empty) => return Ok(finished),
                Err(TryRecvError::Disconnected) => return Err(Stopped),
            };
            finished = true;
            let turn = self.syncing.finished(store, done, now);
            taken.refused.calls.extend(turn.refused);
            taken.refused.drafts.extend(turn.unsaved);
            taken.inserted.extend(turn.inserted);
            taken.arrived.extend(turn.arrived);
            self.hand_over(store, turn.job, now)?;
        }
    }

    /// Hands the worker what came due by `now`. Whether anything did.
    fn start_due(&mut self, store: &mut MailStore, now: Timestamp) -> Result<bool, Stopped> {
        let job = self.syncing.wake(store, now);
        let is_due = job.is_some();
        self.hand_over(store, job, now)?;
        Ok(is_due)
    }

    /// Moves the syncing on by `event` at `now`, handing the worker the job it starts.
    fn handle(&mut self, store: &mut MailStore, event: Event, now: Timestamp) -> Result<(), Stopped> {
        let job = self.syncing.handle(store, event, now);
        self.hand_over(store, job, now)
    }

    /// Hands `job` to the worker. When the worker has stopped, the job fails at once instead, so the
    /// calls it hands over are asked again later.
    fn hand_over(&mut self, store: &mut MailStore, job: Option<Job>, now: Timestamp) -> Result<(), Stopped> {
        let Some(job) = job else { return Ok(()) };
        let Err(SendError(job)) = self.jobs.send(job) else { return Ok(()) };
        let why = ServerError::Unavailable("Ore’s worker for this account stopped.".to_owned());
        self.syncing.finished(store, job.failed(why), now);
        Err(Stopped)
    }
}

/// The name Ore shows for `account`.
fn title(store: &MailStore, account: AccountId) -> &str {
    store.account(account).map_or("an account", Account::title)
}

/// What came of the jobs taken in for the app to act on, each as [`Turn`](ore_sync::Turn) has it.
#[derive(Debug, Default)]
struct Taken {
    inserted: Vec<MessageId>,
    arrived: Vec<MessageId>,
    refused: Refused,
}

/// Whether a server sync last reached at `synced` was reached since it failed at `failed`, as far as `now`, read since
/// both, tells. What the clock was set back from tells nothing: a failure stamped later than `now` is long past, and a
/// sync stamped so may have been before it.
fn reached_since(failed: Timestamp, synced: Option<Timestamp>, now: Timestamp) -> bool {
    failed > now || synced.is_some_and(|synced| failed < synced && synced <= now)
}

impl App {
    /// This app, its accounts' servers reached through `servers`.
    #[cfg(test)]
    pub(crate) fn syncing_with(mut self, servers: Box<dyn Servers>) -> Self {
        self.syncs = Syncs::new(servers, self.wake.clone());
        self
    }

    /// This app with `account` beside its own, kept in step with `server` from now on.
    #[cfg(test)]
    pub(crate) fn served(self, account: ore_core::Account, server: &ore_sync::demo::DemoServer) -> Self {
        let mut app = self.syncing_with(Box::new(Providers::default().serving(account.id, server)));
        app.store.add_account(account, Vec::new()).expect("an account the store hasn't");
        app
    }

    /// Moves each account's syncing on, its mail's and its calendars': takes in what its workers
    /// finished and starts what came due. True when what the window shows changed.
    pub(crate) fn poll_sync(&mut self, tx: &mut Tx) -> bool {
        let at = format::now();
        if self.syncs.reads_again() {
            self.syncs.read_again_only(&reader::shown(self));
        }
        let polled = self.syncs.poll(&mut self.store, at);
        for problem in polled.problems {
            self.tell(problem);
        }
        let read = self.finish_threads();
        if polled.changed || read {
            self.follow_successors();
        }
        let calendared = self.poll_calendars(at, tx);
        // A server's list of the addresses an account sends from may have taken away a composer's,
        // and what it says of its Drafts the draft one writes.
        let followed = polled.changed && (composer::follow_accounts(self) | composer::follow_drafts(self));
        let mut changed = polled.changed | read | calendared | followed;
        for Downloaded { message, body } in polled.downloaded {
            let came = body.as_ref().map(|_| ()).map_err(ToString::to_string);
            self.fetched_for_files(message, came, tx);
            changed |= self.original_downloaded(message, body.is_ok());
            changed |= self.bodies.downloaded(message, body);
        }
        // What couldn't be had for want of its server is asked for again once that is reached.
        let (store, syncs) = (&self.store, &self.syncs);
        changed |= self.bodies.forget_failed(|message, why, failed| {
            let account = store.message(message).map(|message| message.account);
            let synced = account.and_then(|account| syncs.synced_at(account));
            why.stops_all() && reached_since(failed, synced, format::now())
        });
        for sourced in polled.sourced {
            changed |= self.sourced(sourced, tx);
        }
        self.tell_new_mail(polled.arrived, at);
        changed
    }

    /// `message`'s body is here: shown at once. One the reader shows that Ore only knows from what
    /// its server or an earlier Ore made of it is asked for again beside it, for its files and its
    /// page to be as the message has them. True when what the reader shows changed.
    pub(crate) fn body_here(&mut self, message: MessageId, body: Body) -> bool {
        if self.store.may_read_more(message) && reader::shown(self).contains(&message) {
            // It is read already: one that can't be had now is asked for as it is next opened.
            self.syncs.download(&self.store, message, Wanted::Again);
        }
        self.bodies.arrived(message, Some(body))
    }

    /// Wakes the window when the accounts' syncing next has something to do, once all that changes
    /// mail on this poll has: what changed here goes to its server. `now` is the window's clock.
    pub(crate) fn wake_for_sync(&self, now: f64, tx: &mut Tx) {
        match self.syncs.next_wake(&self.store, &self.calendars) {
            Some(due) => tx.wake_at_key(SYNC_DUE, now + format::now().duration_until(due).as_secs_f64().max(0.0)),
            None => tx.cancel_wake(SYNC_DUE),
        }
    }

    /// `message` has no body here: asks its server for it, or shows that it can't be had. True when
    /// what the reader shows changed.
    pub(crate) fn body_missing(&mut self, message: MessageId) -> bool {
        match self.download_whole(message) {
            Asked::Downloading => self.bodies.downloading(message),
            Asked::Failed(why) => self.bodies.downloaded(message, Err(why)),
            Asked::Nowhere => self.bodies.arrived(message, None),
        }
    }

    /// Asks `message`'s server for its source, for the person to save or forward.
    pub(crate) fn download_source(&mut self, message: MessageId) -> Asked {
        self.syncs.download(&self.store, message, Wanted::Source)
    }

    /// Asks `message`'s server for it whole, for a composer that answers it or takes it up: whether
    /// it is on its way.
    pub(crate) fn download_original(&mut self, message: MessageId) -> bool {
        matches!(self.download_whole(message), Asked::Downloading)
    }

    /// Asks `message`'s server for it whole, now: its body and the files it carries. What comes of it
    /// is said to all that wait for it, in [`App::poll_sync`].
    pub(crate) fn download_whole(&mut self, message: MessageId) -> Asked {
        self.syncs.download(&self.store, message, Wanted::Now)
    }

    /// Asks `account`'s server what changed, now: a message it sent went, or was turned away for the
    /// account's credentials, which its syncing checks.
    pub(crate) fn refresh_account(&mut self, account: AccountId) {
        for problem in self.syncs.tell(&mut self.store, account, Event::Refresh, format::now()) {
            self.tell(problem);
        }
    }

    /// The person signed in to `account` again: its mail and its calendars are asked for now, with
    /// what it signs in with from now on.
    pub(crate) fn account_signed_in(&mut self, account: AccountId) {
        let now = format::now();
        let mut problems = self.syncs.signed_in(&mut self.store, account, now);
        let Syncs { servers, calendars, wake, .. } = &mut self.syncs;
        problems.extend(calendars.signed_in(servers.as_mut(), &self.store, &mut self.calendars, account, now, wake));
        for problem in problems {
            self.tell(problem);
        }
    }

    /// Where keeping `account` in step with its server stands; None when it is kept here alone.
    pub(crate) fn account_status(&self, account: AccountId) -> Option<Status> {
        self.syncs.status(account)
    }

    /// Whether Get Mail would ask any server or calendar service anything.
    pub(crate) fn can_get_mail(&self) -> bool {
        self.syncs.can_refresh()
    }

    /// Whether any account's server is being checked for mail now, as Get Mail does.
    pub(crate) fn is_checking_mail(&self) -> bool {
        self.syncs.is_checking()
    }

    /// Asks every account's server and calendar service what changed, now: Get Mail. False when
    /// there is no server to ask.
    pub(crate) fn get_mail(&mut self) -> bool {
        if !self.syncs.can_refresh() {
            return false;
        }
        for problem in self.syncs.refresh(&mut self.store, &mut self.calendars, format::now()) {
            self.tell(problem);
        }
        true
    }
}

#[cfg(test)]
mod opening_tests;
#[cfg(test)]
mod tests;
