//! Keeping each account up to date with its server. An account whose server Ore reaches has a
//! worker of its own, which holds the account's session and does one job at a time
//! ([`ore_sync::run`]). The account's syncing ([`Syncing`]) runs here, on the window's thread,
//! between that worker and the store, and every account's timers share one wake. An account whose
//! server Ore can't reach yet is kept here alone.
//!
//! Each account's messages download from its server beside its syncing ([`downloads`]): the
//! bodies the reader shows that aren't here, and those of new mail, fetched ahead. Its server is
//! watched beside it too ([`watching`]), so that what changes there is read as it changes.
//!
//! Older mail than the store holds is read back from the servers that hold it as the person asks
//! ([`older`]), and a search asks the servers for what they find, each account's beside its
//! syncing ([`searching`]).
//!
//! Each account's mail is sent through its server's own transport ([`Servers::transport`]), handed
//! out here so that no message is tried while its account waits for the person to sign in again.
//!
//! A Google or demo account's calendars are kept in step with its calendar service beside its mail,
//! by a worker of their own ([`calendars`]).
//!
//! An iCloud or other IMAP account is reached over the network, signed in to with the password kept
//! for it in the system's credential store, and a Gmail or Outlook account through Google's or
//! Microsoft's API, with the refresh token kept for it there ([`Providers`]). A demo account keeps
//! in step with a server in Ore's memory ([`demo`]).
//!
//! A worker ends once its account is gone. One that stops on its own has met a problem of Ore's:
//! the person is told, and Get Mail starts another.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SendError, Sender, TryRecvError};

use ore_calendar::CalendarStore;
use ore_core::sync::{Event, State, Status};
use ore_core::{Account, AccountId, Call, DraftSave, MailStore, MessageId, Provider, ServerError, Timestamp, Work};
use ore_keychain::Keychain;
use ore_net::Http;
use ore_oauth::{AccessTokens, Client};
use ore_sync::demo::{DemoCalendar, DemoServer};
use ore_sync::gmail::GmailAccount;
use ore_sync::google_calendar::GoogleCalendarSession;
use ore_sync::graph::GraphAccount;
use ore_sync::imap::{ImapServer, ImapSession, ImapTransport, ImapWatch};
use ore_sync::smtp::SmtpServer;
use ore_sync::{CalendarSession, Credentials, Done, Job, RefreshToken, Session, Syncing, Transport, Watch};
use ore_ui::format;
use rune::{PowerEvent, Tx, WakeKey};

use super::outside::Clients;
use super::serving::serve;
use super::wake::Wake;
use crate::App;
use calendars::CalendarSyncs;
use downloads::{Downloaded, Downloads, Wanted, worth_fetching};
use searching::Searching;
use watching::Watcher;

mod calendars;
pub(crate) mod demo;
mod downloads;
pub(crate) mod nearby;
mod older;
mod searching;
mod watching;

/// Why an account whose worker stopped is kept here alone, until Get Mail.
const STOPPED: &str = "Ore stopped keeping this account up to date after a problem of its own. Get Mail tries again.";

/// Why a message the reader waits for didn't download, once the worker downloading it stopped.
const DOWNLOADS_STOPPED: &str = "Ore stopped downloading this account’s mail after a problem of its own.";

/// The wake that moves the accounts' syncing on when a pass or a request comes due, or a pause ends.
const SYNC_DUE: WakeKey = WakeKey::new(4);

/// What reaches each account's server.
pub(crate) trait Servers {
    /// A session with `account`'s server. Making it does no work: it connects once its worker hands
    /// it a job. None when Ore can't reach that kind of server yet.
    fn session(&mut self, account: &Account) -> Option<Box<dyn Session>>;

    /// What sends `account`'s mail. Making it does no work: it connects with its first message.
    /// None when Ore can't send from that kind of account yet.
    fn transport(&mut self, account: &Account) -> Option<Box<dyn Transport>>;

    /// A watch of `account`'s server. Making it does no work: it connects once it starts. None when
    /// Ore can't watch that kind of server.
    fn watch(&mut self, account: &Account) -> Option<Box<dyn Watch>>;

    /// A session with `account`'s calendar service. Making it does no work: it connects once its
    /// worker hands it a job. None when Ore doesn't keep that kind of account's calendars.
    fn calendar(&mut self, account: &Account) -> Option<Box<dyn CalendarSession>>;
}

/// Each account's own server, by its provider: a demo account's in Ore's memory, an iCloud or other
/// IMAP account's over the network, a Gmail or Outlook account's through Google's or Microsoft's
/// API. A run that must leave the person's servers alone (the demo, the scenes, tests) reaches the
/// demo's alone. Calendars are kept for Google and demo accounts.
#[derive(Default)]
pub(crate) struct Providers {
    /// The server each demo account keeps in step with, from its first session on.
    demo: BTreeMap<AccountId, DemoServer>,
    /// The calendar service each demo account keeps its calendars in step with, from its first
    /// calendar session on.
    demo_calendars: BTreeMap<AccountId, DemoCalendar>,
    /// Where each account over the network keeps what signs it in: its password, or its refresh
    /// token. None in a run that reaches no such account.
    keychain: Option<Arc<dyn Keychain>>,
    /// Google's API, when this copy of Ore is a client there.
    google: Option<WebService>,
    /// Microsoft's, when this copy of Ore is a client there.
    microsoft: Option<WebService>,
    /// Each Google account, from its first session on.
    google_accounts: BTreeMap<AccountId, GoogleAccount>,
    /// Each Outlook account, from its first session on, as each Gmail account.
    outlook: BTreeMap<AccountId, GraphAccount>,
}

/// A service whose API Ore reaches as a client there, signed in to with a refresh token.
struct WebService {
    /// The client Ore is at the service.
    client: Client,
    /// What its requests go through.
    http: Arc<dyn Http>,
}

impl WebService {
    /// The access tokens of `account`, traded for the refresh token `keychain` keeps for it.
    fn tokens(&self, keychain: Arc<dyn Keychain>, account: AccountId) -> Arc<AccessTokens> {
        let refresh = RefreshToken::new(keychain, account);
        Arc::new(AccessTokens::new(self.client.clone(), self.http.clone(), refresh, Arc::new(format::now)))
    }
}

/// A Google account, as Ore reaches it: its mail through Gmail, its calendars through Google
/// Calendar. Every session, transport and watch of it carries one access token.
struct GoogleAccount {
    gmail: GmailAccount,
    /// What its calendar sessions' requests go through, and the tokens they carry.
    http: Arc<dyn Http>,
    tokens: Arc<AccessTokens>,
}

impl GoogleAccount {
    fn calendar(&self) -> GoogleCalendarSession {
        GoogleCalendarSession::new(self.http.clone(), self.tokens.clone())
    }
}

impl Providers {
    /// Providers that reach every server Ore can, each account's signed in to with what `keychain`
    /// keeps for it, the services this copy is a client of (`clients`) through `http`.
    pub(crate) fn reaching(keychain: Arc<dyn Keychain>, clients: Clients, http: Arc<dyn Http>) -> Self {
        let service = |client: Option<Client>| client.map(|client| WebService { client, http: http.clone() });
        Self {
            demo: BTreeMap::new(),
            demo_calendars: BTreeMap::new(),
            keychain: Some(keychain),
            google: service(clients.google),
            microsoft: service(clients.microsoft),
            google_accounts: BTreeMap::new(),
            outlook: BTreeMap::new(),
        }
    }

    /// These providers, `server` being the demo `account`'s.
    pub(crate) fn serving(mut self, account: AccountId, server: &DemoServer) -> Self {
        self.demo.insert(account, server.clone());
        self
    }

    /// Where `account`'s mail is kept and sent through, when Ore reaches it. A demo account's
    /// server, and a Gmail or Outlook account, is the same one from the first time it is asked for.
    fn reach<'a>(&'a mut self, account: &'a Account) -> Option<Reached<'a>> {
        match &account.provider {
            Provider::Demo => Some(Reached::Demo(self.demo.entry(account.id).or_insert_with(|| demo::server(account)))),
            Provider::Icloud(servers) | Provider::Imap(servers) => {
                let keychain = self.keychain.clone()?;
                Some(Reached::Imap(servers, Credentials::new(keychain, account.id)))
            }
            Provider::Gmail => Some(Reached::Gmail(&self.google(account)?.gmail)),
            Provider::Microsoft => {
                let (keychain, microsoft) = (self.keychain.clone()?, self.microsoft.as_ref()?);
                let outlook = self.outlook.entry(account.id).or_insert_with(|| {
                    GraphAccount::new(microsoft.http.clone(), microsoft.tokens(keychain, account.id))
                });
                Some(Reached::Outlook(outlook))
            }
        }
    }

    /// `account`, a Google account, the same one from the first time it is asked for: None in a run
    /// that reaches no such account, or when this copy of Ore isn't a client at Google.
    fn google(&mut self, account: &Account) -> Option<&GoogleAccount> {
        let (keychain, google) = (self.keychain.clone()?, self.google.as_ref()?);
        let reached = self.google_accounts.entry(account.id).or_insert_with(|| {
            let tokens = google.tokens(keychain, account.id);
            let gmail = GmailAccount::new(google.http.clone(), tokens.clone(), account.email.clone());
            GoogleAccount { gmail, http: google.http.clone(), tokens }
        });
        Some(reached)
    }
}

/// An account's server, as Ore reaches it.
enum Reached<'a> {
    /// A demo account's, in Ore's memory.
    Demo(&'a DemoServer),
    /// An IMAP account's, over the network: its mail kept on one server and sent through another,
    /// each signed in to with the password its credentials keep.
    Imap(&'a ore_core::Servers, Credentials),
    /// A Gmail account, through Google's API.
    Gmail(&'a GmailAccount),
    /// An Outlook account, through Microsoft Graph.
    Outlook(&'a GraphAccount),
}

impl Servers for Providers {
    fn session(&mut self, account: &Account) -> Option<Box<dyn Session>> {
        let session: Box<dyn Session> = match self.reach(account)? {
            Reached::Demo(server) => Box::new(server.session()),
            Reached::Imap(servers, credentials) => {
                Box::new(ImapSession::new(ImapServer::new(servers.imap.clone(), credentials)))
            }
            Reached::Gmail(account) => Box::new(account.session()),
            Reached::Outlook(account) => Box::new(account.session()),
        };
        Some(session)
    }

    fn transport(&mut self, account: &Account) -> Option<Box<dyn Transport>> {
        let transport: Box<dyn Transport> = match self.reach(account)? {
            Reached::Demo(server) => Box::new(server.transport()),
            Reached::Imap(servers, credentials) => {
                let submission = SmtpServer::new(servers.smtp.clone(), credentials.clone());
                Box::new(ImapTransport::new(submission, ImapServer::new(servers.imap.clone(), credentials)))
            }
            Reached::Gmail(account) => Box::new(account.transport()),
            Reached::Outlook(account) => Box::new(account.transport()),
        };
        Some(transport)
    }

    fn watch(&mut self, account: &Account) -> Option<Box<dyn Watch>> {
        let watch: Box<dyn Watch> = match self.reach(account)? {
            Reached::Demo(server) => Box::new(server.watch()),
            Reached::Imap(servers, credentials) => {
                Box::new(ImapWatch::new(ImapServer::new(servers.imap.clone(), credentials)))
            }
            Reached::Gmail(account) => Box::new(account.watch()),
            Reached::Outlook(account) => Box::new(account.watch()),
        };
        Some(watch)
    }

    fn calendar(&mut self, account: &Account) -> Option<Box<dyn CalendarSession>> {
        let session: Box<dyn CalendarSession> = match &account.provider {
            Provider::Demo => {
                Box::new(self.demo_calendars.entry(account.id).or_insert_with(|| demo::calendar(account)).session())
            }
            Provider::Gmail => Box::new(self.google(account)?.calendar()),
            // Outlook's calendars, iCloud's and other servers' aren't kept yet.
            Provider::Microsoft | Provider::Icloud(_) | Provider::Imap(_) => return None,
        };
        Some(session)
    }
}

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
    /// Each account's calendars kept up to date with its calendar service.
    calendars: CalendarSyncs,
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
    /// The mail that arrived in each account whose pass has ended, to tell of.
    arrived: Vec<(AccountId, Vec<MessageId>)>,
}

/// What came of asking for a message's body from its server.
pub(crate) enum Asked {
    /// It is on its way.
    Downloading,
    /// It can't be had for now, for this reason.
    Failed(String),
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
            calendars: CalendarSyncs::default(),
            wake,
        }
    }

    /// Whether Get Mail would ask any server or calendar service anything.
    pub(crate) fn can_refresh(&self) -> bool {
        !self.lines.is_empty() || !self.stopped.is_empty() || self.calendars.can_refresh()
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

    /// Whether any account has been kept up to date with its server since Ore opened, and stands
    /// where that left it.
    pub(crate) fn has_synced(&self) -> bool {
        self.lines.values().any(|line| line.syncing.state().synced_at().is_some())
    }

    /// Whether no account's worker is at a job, nor any message downloading, nor any server
    /// searching, nor any calendar service read.
    pub(crate) fn is_idle(&self) -> bool {
        self.lines.values().all(|line| !matches!(line.syncing.state(), State::Working(_)))
            && self.downloads.values().all(Downloads::is_idle)
            && self.searching.is_idle()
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
        let mut stopped = Vec::new();
        let mut ahead = Vec::new();
        for (&account, line) in &mut self.lines {
            let mut refused = Refused::default();
            match line.poll(store, now, &mut refused) {
                Ok(moved) => {
                    polled.changed |= moved;
                    let watch = || store.account(account).and_then(|account| self.servers.watch(account));
                    line.watcher.follow(line.syncing.state(), watch, &self.wake);
                }
                Err(Stopped) => stopped.push(account),
            }
            polled.problems.extend(refused.told(title(store, account)));
            ahead.extend(line.take_ahead(store));
            let arrived = line.take_arrived();
            if !arrived.is_empty() {
                polled.arrived.push((account, arrived));
            }
        }
        polled.changed |= !stopped.is_empty();
        polled.problems.extend(self.stop(store, stopped));
        for message in ahead {
            self.download(store, message, Wanted::Ahead);
        }
        polled.downloaded = self.take_downloads(store);
        polled.changed |= self.take_search_answers(store);
        polled
    }

    /// Asks `message`'s server for its body, as `wanted`.
    fn download(&mut self, store: &MailStore, message: MessageId, wanted: Wanted) -> Asked {
        let synced = store.message(message).filter(|_| store.server_copy(message).is_some());
        let Some(account) = synced.map(|message| message.account) else { return Asked::Nowhere };
        let Some(line) = self.lines.get(&account) else {
            return if self.stopped.contains(&account) { Asked::Failed(STOPPED.to_owned()) } else { Asked::Nowhere };
        };
        if let Some(why) = line.syncing.state().waits_for_sign_in() {
            return Asked::Failed(why.to_string());
        }
        let downloads = match self.downloads.entry(account) {
            Entry::Occupied(started) => started.into_mut(),
            Entry::Vacant(unstarted) => {
                let Some(session) = store.account(account).and_then(|account| self.servers.session(account)) else {
                    return Asked::Nowhere;
                };
                match Downloads::start(session, &self.wake) {
                    Ok(downloads) => unstarted.insert(downloads),
                    Err(err) => return Asked::Failed(format!("Ore couldn’t start downloading it: {err}.")),
                }
            }
        };
        downloads.want(message, wanted);
        Asked::Downloading
    }

    /// Takes in what each account's downloads finished, keeping it in `store`, and starts the next.
    /// For each message downloaded or left undone: its body, or why it couldn't be had.
    fn take_downloads(&mut self, store: &mut MailStore) -> Vec<Downloaded> {
        let mut downloaded = Vec::new();
        let mut stopped = Vec::new();
        for (&account, downloads) in &mut self.downloads {
            match downloads.poll(store) {
                Ok(done) => downloaded.extend(done),
                Err(Stopped) => stopped.push(account),
            }
        }
        for account in stopped {
            let left = self.downloads.remove(&account).into_iter().flat_map(Downloads::left);
            downloaded.extend(left.map(|message| Downloaded { message, body: Err(DOWNLOADS_STOPPED.to_owned()) }));
        }
        downloaded
    }

    /// Keeps each account in `store` up to date that isn't already, from `now`, when Ore reaches its
    /// server; an account gone stops being, its worker ending once it is done with its job. Says in
    /// `problems` what couldn't start.
    fn follow(&mut self, store: &MailStore, now: Timestamp, problems: &mut Vec<String>) {
        let kept = |account: &AccountId| store.account(*account).is_some();
        self.lines.retain(|account, _| kept(account));
        self.downloads.retain(|account, _| kept(account));
        self.searching.follow(kept);
        self.unreached.retain(kept);
        self.stopped.retain(kept);
        for account in store.accounts() {
            let id = account.id;
            if self.lines.contains_key(&id) || self.unreached.contains(&id) || self.stopped.contains(&id) {
                continue;
            }
            let Some(session) = self.servers.session(account) else {
                self.unreached.insert(id);
                continue;
            };
            match Line::start(id, session, now, &self.wake) {
                Ok(line) => {
                    self.lines.insert(id, line);
                }
                Err(err) => {
                    self.stopped.insert(id);
                    let title = account.title();
                    let why = format!("Ore couldn’t start keeping {title} up to date: {err}. Get Mail tries again.");
                    problems.push(why);
                }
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

    /// Get Mail: asks every account's server and calendar service what changed, now. Accounts whose
    /// workers stopped start again from the next poll.
    fn refresh(&mut self, store: &mut MailStore, calendars: &mut CalendarStore, now: Timestamp) -> Vec<String> {
        self.stopped.clear();
        let mut problems = self.tell_all(store, Event::Refresh, now);
        problems.extend(self.calendars.refresh(store, calendars, now));
        problems
    }

    /// The way to each server and calendar service may be open again: the machine woke from sleep.
    fn reconnect(&mut self, store: &mut MailStore, calendars: &mut CalendarStore, now: Timestamp) -> Vec<String> {
        let mut problems = self.tell_all(store, Event::Reconnect, now);
        problems.extend(self.calendars.tell_all(store, calendars, &ore_calendar::sync::Event::Reconnect, now));
        problems
    }

    /// Asks `account`'s server what changed, now: a message it sent went, or was turned away for the
    /// account's credentials, which its syncing checks.
    fn refresh_account(&mut self, store: &mut MailStore, account: AccountId, now: Timestamp) -> Vec<String> {
        let Some(line) = self.lines.get_mut(&account) else { return Vec::new() };
        match line.handle(store, Event::Refresh, now) {
            Ok(()) => Vec::new(),
            Err(Stopped) => self.stop(store, vec![account]),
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
        self.stop(store, stopped)
    }

    /// Keeps `accounts`, whose workers stopped, here alone until Get Mail: what to tell the person.
    fn stop(&mut self, store: &MailStore, accounts: Vec<AccountId>) -> Vec<String> {
        let mut problems = Vec::with_capacity(accounts.len());
        for account in accounts {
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
    /// The mail new to Ore in the pass under way, some fetched ahead once it ends.
    inserted: Vec<MessageId>,
    /// The mail that arrived in the pass under way, told of once it ends.
    arrived: Vec<MessageId>,
    /// Whether its server is watched, beside the worker.
    watcher: Watcher,
}

/// An account's worker stopped: it panicked, and with it went the job it was doing.
#[derive(Debug)]
struct Stopped;

impl Line {
    /// `account` kept up to date from `now` through `session`, held by a worker of its own, which
    /// wakes the window through `wake` each time it is done with a job, and as it ends.
    fn start(account: AccountId, session: Box<dyn Session>, now: Timestamp, wake: &Wake) -> io::Result<Self> {
        #[expect(clippy::redundant_closure, reason = "a boxed session's lifetime doesn't coerce in a bound")]
        let (jobs, done) = serve("ore-sync", session, wake, |session, job| ore_sync::run(session, job))?;
        let syncing = Syncing::new(account, now);
        Ok(Self { syncing, jobs, done, inserted: Vec::new(), arrived: Vec::new(), watcher: Watcher::new() })
    }

    /// Takes in what the worker finished, gathering what the server refused in `refused`, then what
    /// came due by `now` and what the server told of unasked, handing the worker its next job.
    /// Whether the syncing moved.
    fn poll(&mut self, store: &mut MailStore, now: Timestamp, refused: &mut Refused) -> Result<bool, Stopped> {
        let mut moved = false;
        loop {
            let done = match self.done.try_recv() {
                Ok(done) => done,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Err(Stopped),
            };
            moved = true;
            let turn = self.syncing.finished(store, done, now);
            refused.calls.extend(turn.refused);
            refused.drafts.extend(turn.unsaved);
            self.inserted.extend(turn.inserted);
            self.arrived.extend(turn.arrived);
            self.hand_over(store, turn.job, now)?;
        }
        let job = self.syncing.wake(store, now);
        moved |= job.is_some();
        self.hand_over(store, job, now)?;
        for scope in self.watcher.take_news(self.syncing.state()) {
            self.handle(store, Event::Pushed(scope), now)?;
        }
        Ok(moved)
    }

    /// Once a pass has ended, the mail new to Ore in it worth fetching ahead: none when it ended
    /// short, as its server would give none of it either.
    fn take_ahead(&mut self, store: &MailStore) -> Vec<MessageId> {
        match self.syncing.state() {
            State::Working(_) => Vec::new(),
            State::Resting { .. } => worth_fetching(store, &std::mem::take(&mut self.inserted)),
            State::Paused { .. } | State::SignedOut => {
                self.inserted.clear();
                Vec::new()
            }
        }
    }

    /// Once a pass has ended, however it ended, the mail that arrived in it: here now, whatever
    /// came of the rest.
    fn take_arrived(&mut self) -> Vec<MessageId> {
        match self.syncing.state() {
            State::Working(_) => Vec::new(),
            State::Resting { .. } | State::Paused { .. } | State::SignedOut => std::mem::take(&mut self.arrived),
        }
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

/// What an account's server refused in the jobs taken in.
#[derive(Debug, Default)]
struct Refused {
    /// The calls, each with why: what they did is undone here.
    calls: Vec<(Call, ServerError)>,
    /// The drafts it wouldn't keep, each with why: they stay here as saved.
    drafts: Vec<(DraftSave, ServerError)>,
}

impl Refused {
    /// What to tell the person of it, `account` being the account's name: none when the server
    /// refused nothing.
    fn told(&self, account: &str) -> impl Iterator<Item = String> + use<> {
        refusal(account, &self.calls).into_iter().chain(unkept(account, &self.drafts))
    }
}

/// What to tell the person when `account`'s server refused the calls in `refused`, each with why:
/// what they did is undone here. None when it refused nothing.
fn refusal(account: &str, refused: &[(Call, ServerError)]) -> Option<String> {
    let (_, why) = refused.first()?;
    let count: usize = refused.iter().map(|(call, _)| call.references.len()).sum();
    let deleting = refused.iter().all(|(call, _)| call.work == Work::DeleteForever);
    Some(match (deleting, count) {
        (true, 1) => format!("{account} refused to delete a message for good, so it’s back. {why}"),
        (true, count) => format!("{account} refused to delete {count} messages for good, so they’re back. {why}"),
        (false, 1) => format!("{account} refused your change to a message, so it’s undone. {why}"),
        (false, count) => format!("{account} refused your changes to {count} messages, so they’re undone. {why}"),
    })
}

/// What to tell the person when `account`'s server refused to keep the drafts in `unkept`, each
/// with why: they stay here as saved. None when it kept every one.
fn unkept(account: &str, unkept: &[(DraftSave, ServerError)]) -> Option<String> {
    let (save, why) = unkept.first()?;
    let kept_here = "saved on this computer only";
    Some(match (unkept.len(), save.copy.subject.trim()) {
        (1, "") => format!("{account} refused to keep your draft, so it’s {kept_here}. {why}"),
        (1, subject) => format!("{account} refused to keep your draft “{subject}”, so it’s {kept_here}. {why}"),
        (count, _) => format!("{account} refused to keep {count} of your drafts, so they’re {kept_here}. {why}"),
    })
}

impl App {
    /// This app, its accounts' servers reached through `servers`.
    #[cfg(test)]
    pub(crate) fn syncing_with(mut self, servers: Box<dyn Servers>) -> Self {
        self.syncs = Syncs::new(servers, self.wake.clone());
        self
    }

    /// Moves each account's syncing on, its mail's and its calendars': takes in what its workers
    /// finished and starts what came due, then wakes the window when the next is due. `now` is the window's clock. True when what the
    /// window shows changed.
    pub(crate) fn poll_sync(&mut self, now: f64, tx: &mut Tx) -> bool {
        let at = format::now();
        let polled = self.syncs.poll(&mut self.store, at);
        for problem in polled.problems {
            self.tell(problem);
        }
        let calendared = self.poll_calendars(at);
        match self.syncs.next_wake(&self.store, &self.calendars) {
            Some(due) => tx.wake_at_key(SYNC_DUE, now + at.duration_until(due).as_secs_f64().max(0.0)),
            None => tx.cancel_wake(SYNC_DUE),
        }
        let mut changed = polled.changed | calendared;
        for Downloaded { message, body } in polled.downloaded {
            changed |= self.original_downloaded(message, body.is_ok());
            changed |= self.bodies.downloaded(message, body);
        }
        self.tell_new_mail(polled.arrived, at);
        changed
    }

    /// `message` has no body here: asks its server for it, or shows that it can't be had. True when
    /// what the reader shows changed.
    pub(crate) fn body_missing(&mut self, message: MessageId) -> bool {
        match self.syncs.download(&self.store, message, Wanted::Now) {
            Asked::Downloading => self.bodies.downloading(message),
            Asked::Failed(why) => self.bodies.downloaded(message, Err(why)),
            Asked::Nowhere => self.bodies.arrived(message, None),
        }
    }

    /// Asks `message`'s server for it whole, for a composer that answers it or takes it up: whether
    /// it is on its way.
    pub(crate) fn download_original(&mut self, message: MessageId) -> bool {
        matches!(self.syncs.download(&self.store, message, Wanted::Now), Asked::Downloading)
    }

    /// Asks `account`'s server what changed, now: a message it sent went, or was turned away for the
    /// account's credentials.
    pub(crate) fn refresh_account(&mut self, account: AccountId) {
        for problem in self.syncs.refresh_account(&mut self.store, account, format::now()) {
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

    /// The machine woke from sleep: the way to each server and calendar service may be open again.
    pub(crate) fn power(&mut self, event: PowerEvent, _: &mut Tx) {
        if let PowerEvent::DidWake { .. } = event {
            for problem in self.syncs.reconnect(&mut self.store, &mut self.calendars, format::now()) {
                self.tell(problem);
            }
        }
    }
}

#[cfg(test)]
mod tests;
