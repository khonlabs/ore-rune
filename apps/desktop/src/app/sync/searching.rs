//! Searching the accounts' servers, beside the store's own search: mail a sync never brought in is
//! found only on its server. Each account a search reaches is asked for its pages by a worker and a
//! session of its own, as its downloads are, so a search never waits behind a long sync. The worker
//! hands back each part of a page as its server gives it, which the store keeps at once. How the
//! search stands, account by account, is ore-core's state machine ([`Search`]).
//!
//! An answer to an earlier search moves no search on, but the mail it lists is kept all the same:
//! it is the account's mail, whatever search found it.
//!
//! The same worker asks the account's server for the rest of a conversation the person opens or
//! files ([`threads`](super::threads)), so that a server is searched over one connection of Ore's.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::io;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};

use ore_core::server_search::{self, Ask, Event, Search};
use ore_core::{
    AccountId, ChangeSet, Cursors, MailStore, MessageId, Scope, SearchHits, SearchPage, SearchQuery, SearchToken,
    ServerError, ServerSearch, ThreadId, ThreadSearch, Timestamp,
};
use ore_sync::Session;
use ore_ui::format;

use super::{STOPPED, Syncs};
use crate::App;
use crate::app::serving::stream;
use crate::app::wake::Wake;

/// Why an account's server isn't searched once the worker searching it stopped.
const SEARCH_STOPPED: &str = "Ore stopped searching this account’s server after a problem of its own.";

/// The search on the servers, and the workers asking them.
#[derive(Default)]
pub(super) struct Searching {
    /// The search the list last asked for; none before, or once it was stopped.
    search: Option<Search>,
    /// The number the last search took: each takes the next, which tells its answers apart.
    numbered: u64,
    /// Each account's worker, from its first job.
    workers: BTreeMap<AccountId, Searcher>,
}

/// One account's worker for searching its server.
struct Searcher {
    jobs: Sender<Job>,
    answers: Receiver<Answer>,
    /// How many jobs it was handed that haven't ended.
    working: usize,
}

/// What a worker is to ask its server.
pub(super) enum Job {
    /// A page of search `number`, as its session takes it.
    Page { number: u64, page: ServerSearch },
    /// The rest of conversation `thread`, opened at `message`, as its session takes it.
    Thread { thread: ThreadId, message: MessageId, search: ThreadSearch },
}

/// What a worker hands back of a job, as its server gives it.
pub(super) enum Answer {
    /// What came of a page of search `number`.
    Page { number: u64, part: Part },
    /// What the server has of conversation `thread`, opened at `message`, asked while sync had read
    /// its account up to `cursors`, or why it couldn't say.
    Thread { thread: ThreadId, message: MessageId, cursors: Cursors, found: Result<Vec<ChangeSet>, ServerError> },
}

/// What came of a page, a piece at a time.
pub(super) enum Part {
    /// A part of it, asked while sync had read its account up to `cursors`.
    Found { cursors: Cursors, hits: SearchHits },
    /// It ended, or couldn't be read.
    Ended(Result<SearchPage, ServerError>),
}

impl Searching {
    /// Whether no worker is at a job.
    pub(super) fn is_idle(&self) -> bool {
        self.workers.values().all(|searcher| searcher.working == 0)
    }

    /// Forgets the accounts that aren't `kept`: their workers end once done with their job, and
    /// their parts of the search go.
    pub(super) fn follow(&mut self, kept: impl Fn(&AccountId) -> bool) {
        self.workers.retain(|account, _| kept(account));
        let Some(search) = &mut self.search else { return };
        let gone: Vec<AccountId> = search.accounts().filter(|account| !kept(account)).collect();
        for account in gone {
            server_search::step(search, Event::Gone(account));
        }
    }

    /// Moves the search on by `event`, which asks no page: only the person asks for more.
    fn step(&mut self, event: Event) {
        if let Some(search) = &mut self.search {
            let asks = server_search::step(search, event);
            debug_assert!(asks.is_empty(), "only the person asks for more");
        }
    }

    /// Moves the search on by `event`, when it is search `number`'s: an answer to an earlier one
    /// moves none on.
    fn hear(&mut self, number: u64, event: Event) {
        if self.search.as_ref().is_some_and(|search| search.number() == number) {
            self.step(event);
        }
    }
}

impl Searcher {
    /// Searches through `session`, held by a worker of its own, which wakes the window through
    /// `wake` with each piece of what comes of a job.
    fn start(session: Box<dyn Session>, wake: &Wake) -> io::Result<Self> {
        let (jobs, answers) = stream("ore-search", session, wake, |session, job, tell| work(session, job, tell))?;
        Ok(Self { jobs, answers, working: 0 })
    }

    /// Hands the worker `job`. False once the worker has stopped.
    fn ask(&mut self, job: Job) -> bool {
        let sent = self.jobs.send(job).is_ok();
        self.working += usize::from(sent);
        sent
    }
}

/// Does `job` through `session`, telling what comes of it as its server gives it: each part of a
/// page then how the page ended, or what the server has of a conversation.
fn work(session: &mut dyn Session, job: Job, tell: &mut dyn FnMut(Answer)) {
    match job {
        Job::Page { number, page } => {
            let found = |hits| Part::Found { cursors: page.cursors.clone(), hits };
            let ended = session.search(&page, &mut |hits| tell(Answer::Page { number, part: found(hits) }));
            tell(Answer::Page { number, part: Part::Ended(ended) });
        }
        Job::Thread { thread, message, search } => {
            let found = session.search_thread(&search);
            tell(Answer::Thread { thread, message, cursors: search.cursors, found });
        }
    }
}

impl Syncs {
    /// Asks the servers of the accounts kept up to date what `query` finds from `scope`, at `now`,
    /// in place of any search of them before; with none, stops searching them. An account whose
    /// server has nowhere to look for it isn't asked.
    fn search_servers(&mut self, store: &MailStore, search: Option<(SearchQuery, Scope)>, now: Timestamp) {
        let Some((query, scope)) = search else {
            self.searching.search = None;
            return;
        };
        self.searching.numbered += 1;
        let reached: Vec<AccountId> =
            self.lines.keys().copied().filter(|&account| store.search_area(account, &query, scope).is_some()).collect();
        let (search, asks) = Search::start(self.searching.numbered, query, scope, reached);
        self.searching.search = Some(search);
        self.ask(store, asks, now);
    }

    /// Asks each server with more results for its next page at `now`: `again`, each whose page
    /// failed too.
    fn more_results(&mut self, store: &MailStore, again: bool, now: Timestamp) {
        let Some(search) = &mut self.searching.search else { return };
        let asks = server_search::step(search, Event::More { again });
        self.ask(store, asks, now);
    }

    /// Hands each page `asks` names to its account's worker, started with its first. A page that
    /// can't be asked for fails at once.
    fn ask(&mut self, store: &MailStore, asks: Vec<Ask>, now: Timestamp) {
        for Ask { account, after } in asks {
            if let Some(event) = self.ask_page(store, account, after, now) {
                self.searching.step(event);
            }
        }
    }

    /// Hands the page of the search that starts `after` to `account`'s worker. What becomes of the
    /// account's part when it can't be: it fails for why, or is gone, as its server has nowhere to
    /// look any more.
    fn ask_page(
        &mut self,
        store: &MailStore,
        account: AccountId,
        after: Option<SearchToken>,
        now: Timestamp,
    ) -> Option<Event> {
        let search = self.searching.search.as_ref()?;
        let failed = |why: ServerError| Some(Event::Failed { account, why });
        let Some(line) = self.lines.get(&account) else { return failed(ServerError::Unavailable(STOPPED.to_owned())) };
        // A try wouldn't change that, and its server would hold it against the account.
        if let Some(why) = line.syncing.state().waits_for_sign_in() {
            return failed(why);
        }
        let Some(page) = store.server_search(account, search.query(), search.scope(), after, now, &format::zone())
        else {
            return Some(Event::Gone(account));
        };
        let job = Job::Page { number: search.number(), page };
        match self.hand(store, account, job) {
            Ok(()) => None,
            Err(why) => failed(why),
        }
    }

    /// Hands `job` to `account`'s search worker, started with its first: or why it couldn't be.
    pub(super) fn hand(&mut self, store: &MailStore, account: AccountId, job: Job) -> Result<(), ServerError> {
        let searcher = match self.searching.workers.entry(account) {
            Entry::Occupied(started) => started.into_mut(),
            Entry::Vacant(unstarted) => {
                let session = store
                    .account(account)
                    .and_then(|account| self.servers.session(account))
                    .ok_or_else(|| ServerError::Unavailable("Ore can’t reach its server.".to_owned()))?;
                let searcher = Searcher::start(session, &self.wake)
                    .map_err(|err| ServerError::Unavailable(format!("Ore couldn’t start searching it: {err}.")))?;
                unstarted.insert(searcher)
            }
        };
        if searcher.ask(job) {
            return Ok(());
        }
        self.searcher_stopped(account);
        Err(ServerError::Unavailable(SEARCH_STOPPED.to_owned()))
    }

    /// `account`'s search worker stopped on its own: what it was at fails, and the next job starts
    /// another.
    fn searcher_stopped(&mut self, account: AccountId) {
        self.searching.workers.remove(&account);
        self.threads.stopped(account);
        let why = ServerError::Unavailable(SEARCH_STOPPED.to_owned());
        self.searching.step(Event::Failed { account, why });
    }

    /// Takes in what each account's search worker handed back: keeps the mail each part of a page
    /// lists in `store`, and moves the search on by what is its own; keeps what each server has of
    /// a conversation. Whether anything came.
    pub(super) fn take_search_answers(&mut self, store: &mut MailStore) -> bool {
        let mut answers = Vec::new();
        let mut stopped = Vec::new();
        for (&account, searcher) in &mut self.searching.workers {
            loop {
                match searcher.answers.try_recv() {
                    Ok(answer) => {
                        if matches!(answer, Answer::Page { part: Part::Ended(_), .. } | Answer::Thread { .. }) {
                            searcher.working = searcher.working.saturating_sub(1);
                        }
                        answers.push((account, answer));
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        stopped.push(account);
                        break;
                    }
                }
            }
        }
        let came = !answers.is_empty() || !stopped.is_empty();
        for (account, answer) in answers {
            match answer {
                Answer::Page { number, part } => self.searching.hear(number, taken(store, account, part)),
                Answer::Thread { thread, message, cursors, found } => {
                    let said = found.is_ok_and(|found| store.take_thread(account, &cursors, found).is_ok());
                    self.threads.answered(store, thread, message, said);
                }
            }
        }
        for account in stopped {
            self.searcher_stopped(account);
        }
        came
    }
}

/// Keeps in `store` the mail `account`'s `part` of a page lists: what that moves its search on by.
fn taken(store: &mut MailStore, account: AccountId, part: Part) -> Event {
    match part {
        Part::Found { cursors, hits } => match store.take_hits(account, &cursors, hits) {
            Ok(hits) => Event::Found { account, hits },
            Err(err) => Event::Failed { account, why: ServerError::Garbled(err.to_string()) },
        },
        Part::Ended(Ok(page)) => {
            let frontier = store.search_frontier(account, &page.frontier);
            Event::Ended { account, next: page.next, frontier }
        }
        Part::Ended(Err(why)) => Event::Failed { account, why },
    }
}

impl App {
    /// The search on the servers the list last asked for, and how it stands.
    pub(crate) fn server_search(&self) -> Option<&Search> {
        self.syncs.searching.search.as_ref()
    }

    /// Whether any account is kept in step with a server, for a search to ask.
    pub(crate) fn can_search_servers(&self) -> bool {
        !self.syncs.lines.is_empty()
    }

    /// Asks the servers what a search for a query from a scope finds, in place of any search of
    /// them before; with none, stops searching them.
    pub(crate) fn search_servers(&mut self, search: Option<(SearchQuery, Scope)>) {
        self.syncs.search_servers(&self.store, search, format::now());
    }

    /// Asks each server with more results for its next page: `again`, each whose page failed too.
    pub(crate) fn more_results(&mut self, again: bool) {
        self.syncs.more_results(&self.store, again, format::now());
    }
}

#[cfg(test)]
mod tests;
