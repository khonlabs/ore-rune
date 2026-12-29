//! What Ore keeps of each account in step with a server, by a worker of its own: its mail, and beside
//! that its calendars, each a [`Kind`] with [`Lines`] of its own. The worker holds the account's
//! session and does one job at a time. The account's syncing ([`Kept`]) runs here, on the window's
//! thread, between that worker and the store.
//!
//! A worker ends once its account is gone. One that stops on its own has met a problem of Ore's: the
//! person is told, and Get Mail has another go on from there. An account whose server Ore can't reach
//! yet is kept here alone.

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use ore_core::sync::{Event, State};
use ore_core::{Account, AccountId, MailStore, ServerError, Timestamp};
use ore_sync::{Kept, Turn};

use super::{Servers, title};
use crate::app::serving::{Stopped, Worker, serve};
use crate::app::wake::Wake;

/// Something of an account kept in step with a server: its mail, or its calendars.
pub(super) trait Kind: Kept {
    /// What its workers are called.
    const WORKER: &'static str;
    /// Why a server is asked nothing once its worker stopped.
    const STOPPED: &'static str;

    /// What asks `account`'s server, its worker's to hold: none when Ore doesn't reach it.
    fn session(servers: &mut dyn Servers, account: &Account) -> Option<Box<Self::Session>>;

    /// What is kept of the account called `title`, within a sentence.
    fn named(title: &str) -> String;
}

/// Each account's syncing, of one kind, and the workers doing their jobs.
pub(super) struct Lines<K: Kind> {
    /// The accounts whose servers Ore reaches.
    lines: BTreeMap<AccountId, Line<K>>,
    /// The accounts whose servers it doesn't, kept here alone.
    unreached: BTreeSet<AccountId>,
    /// What went wrong with an account's worker, until the person is told.
    problems: Vec<(AccountId, Problem)>,
    wake: Wake,
}

/// One account's syncing, and the worker doing its jobs: none once it stopped or couldn't start, the
/// account being kept here alone until Get Mail.
struct Line<K: Kind> {
    syncing: K,
    worker: Option<Worker<K::Job, K::Done>>,
}

/// What went wrong with a worker.
enum Problem {
    NotStarted(io::Error),
    Stopped,
}

impl<K: Kind> Lines<K> {
    pub(super) fn new(wake: Wake) -> Self {
        Self { lines: BTreeMap::new(), unreached: BTreeSet::new(), problems: Vec::new(), wake }
    }

    /// The syncing of each account kept up to date.
    pub(super) fn kept(&self) -> impl Iterator<Item = (AccountId, &K)> {
        let kept = self.lines.iter().filter(|(_, line)| line.worker.is_some());
        kept.map(|(&account, line)| (account, &line.syncing))
    }

    /// `account`'s syncing, when it is kept up to date.
    pub(super) fn get(&self, account: AccountId) -> Option<&K> {
        self.lines.get(&account).filter(|line| line.worker.is_some()).map(|line| &line.syncing)
    }

    /// Every account's syncing, those whose workers stopped among them: what the person asked of one
    /// ended with its worker.
    pub(super) fn all_mut(&mut self) -> impl Iterator<Item = (AccountId, &mut K)> {
        self.lines.iter_mut().map(|(&account, line)| (account, &mut line.syncing))
    }

    /// Whether `account`'s worker stopped or couldn't start, and Get Mail would try another.
    pub(super) fn is_stopped(&self, account: AccountId) -> bool {
        self.lines.get(&account).is_some_and(|line| line.worker.is_none())
    }

    /// Whether Get Mail would ask any server anything.
    pub(super) fn can_refresh(&self) -> bool {
        !self.lines.is_empty()
    }

    /// Whether no account's worker is at a job.
    pub(super) fn is_idle(&self) -> bool {
        !self.kept().any(|(_, syncing)| syncing.state().is_at_work())
    }

    /// The accounts a failure has paused.
    pub(super) fn paused(&self) -> Vec<AccountId> {
        let paused = self.kept().filter(|(_, syncing)| matches!(syncing.state(), State::Paused { .. }));
        paused.map(|(account, _)| account).collect()
    }

    /// When an account's syncing next has something to do on its own.
    pub(super) fn next_wake(&self, store: &K::Store) -> Option<Timestamp> {
        self.kept().filter_map(|(_, syncing)| syncing.next_wake(store)).min()
    }

    /// Keeps each account in `mail` up to date that isn't already, from `now`, when Ore reaches its
    /// server through `servers`; an account gone stops being.
    pub(super) fn follow(&mut self, servers: &mut dyn Servers, mail: &MailStore, now: Timestamp) {
        let is_there = |account: &AccountId| mail.account(*account).is_some();
        self.lines.retain(|account, _| is_there(account));
        self.unreached.retain(is_there);
        for account in mail.accounts() {
            if !self.lines.contains_key(&account.id) && !self.unreached.contains(&account.id) {
                self.start(servers, account, K::new(account.id, now));
            }
        }
    }

    /// Has another worker go on with `account`, when the one it had stopped.
    pub(super) fn restart(&mut self, servers: &mut dyn Servers, account: &Account) {
        if self.is_stopped(account.id)
            && let Some(line) = self.lines.remove(&account.id)
        {
            self.start(servers, account, line.syncing);
        }
    }

    /// Keeps `account` up to date from where `syncing` stands, by a worker of its own, when Ore
    /// reaches its server through `servers`.
    fn start(&mut self, servers: &mut dyn Servers, account: &Account, syncing: K) {
        let id = account.id;
        let Some(session) = K::session(servers, account) else {
            self.unreached.insert(id);
            return;
        };
        let started = serve(K::WORKER, session, &self.wake, K::run);
        let worker = started.map_err(|error| self.went_wrong(id, Problem::NotStarted(error))).ok();
        self.lines.insert(id, Line { syncing, worker });
    }

    /// Moves `account`'s syncing on by `event` at `now`, when it is kept up to date.
    pub(super) fn tell(&mut self, store: &mut K::Store, account: AccountId, event: Event<K::Task>, now: Timestamp) {
        self.step(store, account, now, |syncing, store| syncing.handle(store, event, now));
    }

    /// Moves every account's syncing on by `event` at `now`.
    pub(super) fn tell_all(&mut self, store: &mut K::Store, event: &Event<K::Task>, now: Timestamp) {
        self.step_each(store, now, |syncing, store| syncing.handle(store, event.clone(), now));
    }

    /// Moves `account`'s syncing on by `step` at `now`, handing its worker the job that starts. False
    /// when it isn't kept up to date.
    pub(super) fn step(
        &mut self,
        store: &mut K::Store,
        account: AccountId,
        now: Timestamp,
        step: impl FnOnce(&mut K, &mut K::Store) -> Option<K::Job>,
    ) -> bool {
        self.with_line(store, account, now, |syncing, worker, store| match step(syncing, store) {
            Some(job) => worker.hand(job),
            None => Ok(()),
        })
    }

    /// Moves each account's syncing on by `step` at `now`, handing its worker the job that starts.
    pub(super) fn step_each(
        &mut self,
        store: &mut K::Store,
        now: Timestamp,
        mut step: impl FnMut(&mut K, &mut K::Store) -> Option<K::Job>,
    ) {
        for account in self.accounts() {
            self.step(store, account, now, &mut step);
        }
    }

    /// Takes in what the workers finished by `now`, handing each its next job: what came of each job,
    /// in turn.
    pub(super) fn take_finished(&mut self, store: &mut K::Store, now: Timestamp) -> Vec<(AccountId, K::News)> {
        let mut came = Vec::new();
        for account in self.accounts() {
            self.with_line(store, account, now, |syncing, worker, store| {
                while let Some(done) = worker.take()? {
                    let Turn { job, news } = syncing.finished(store, done, now);
                    came.push((account, news));
                    if let Some(job) = job {
                        worker.hand(job)?;
                    }
                }
                Ok(())
            });
        }
        came
    }

    /// Hands the workers what came due by `now`. Whether anything did.
    pub(super) fn start_due(&mut self, store: &mut K::Store, now: Timestamp) -> bool {
        let mut is_due = false;
        self.step_each(store, now, |syncing, store| {
            let job = syncing.wake(store, now);
            is_due |= job.is_some();
            job
        });
        is_due
    }

    /// Has `work` move `account`'s syncing on at `now`, with its worker, when it is kept up to date:
    /// whether it is. One whose worker is found stopped is kept here alone from then on.
    fn with_line(
        &mut self,
        store: &mut K::Store,
        account: AccountId,
        now: Timestamp,
        work: impl FnOnce(&mut K, &Worker<K::Job, K::Done>, &mut K::Store) -> Result<(), Stopped>,
    ) -> bool {
        let Some(Line { syncing, worker: held }) = self.lines.get_mut(&account) else { return false };
        let Some(worker) = held else { return false };
        if let Err(Stopped) = work(syncing, worker, store) {
            *held = None;
            syncing.lost_worker(store, ServerError::Unavailable(K::STOPPED.to_owned()), now);
            self.went_wrong(account, Problem::Stopped);
        }
        true
    }

    /// The accounts kept up to date.
    pub(super) fn accounts(&self) -> Vec<AccountId> {
        self.kept().map(|(account, _)| account).collect()
    }

    /// The accounts whose servers Ore can't reach.
    #[cfg(test)]
    pub(super) fn unreached(&self) -> &BTreeSet<AccountId> {
        &self.unreached
    }

    /// `problem` stopped `account`'s worker: the window looks again, and tells the person.
    fn went_wrong(&mut self, account: AccountId, problem: Problem) {
        self.problems.push((account, problem));
        self.wake.wake();
    }

    /// What to tell the person of what went wrong since this was last asked, the accounts being those
    /// in `mail`.
    pub(super) fn take_problems(&mut self, mail: &MailStore) -> Vec<String> {
        let told = |(account, problem)| {
            let kept = K::named(title(mail, account));
            match problem {
                Problem::NotStarted(error) => {
                    format!("Ore couldn’t start keeping {kept} up to date: {error}. Get Mail tries again.")
                }
                Problem::Stopped => {
                    format!("Ore stopped keeping {kept} up to date after a problem of its own. Get Mail tries again.")
                }
            }
        };
        self.problems.drain(..).map(told).collect()
    }
}
