//! Keeping each account up to date with its server. Its mail is one thing kept so, by a worker of its
//! own, and its calendars another, beside it ([`lines`], [`calendars`]); every account's timers share
//! one wake.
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
//! An iCloud or other IMAP account is reached over the network, signed in to with the password kept
//! for it in the system's credential store, and a Gmail or Outlook account through Google's or
//! Microsoft's API, with the refresh token kept for it there ([`providers`]). A demo account keeps
//! in step with a server in Ore's memory ([`demo`]).
//!
//! As the computer wakes or its network changes, each server is reached anew ([`reconnecting`]).

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use ore_calendar::CalendarStore;
use ore_core::sync::{Event, Status};
use ore_core::{Account, AccountId, Body, MailStore, MessageId, Scope, ServerError, Timestamp};
use ore_feature_composer as composer;
use ore_feature_reader as reader;
use ore_sync::{Kept, Pace, Session, Syncing, Transport};
use ore_ui::format;
use rune::Tx;

use super::wake::Wake;
use crate::App;
use calendars::CalendarSyncs;
pub(crate) use downloads::Sourced;
use downloads::{Downloaded, Downloads, Finished, Wanted, worth_fetching};
use lines::{Kind, Lines};
use searching::Searching;
use surveys::Surveys;
use threads::Threads;
use watching::Watchers;

mod calendars;
pub(crate) mod demo;
mod downloads;
mod leaving;
mod lines;
pub(crate) mod nearby;
mod older;
mod providers;
mod reconnecting;
mod refused;
mod searching;
mod shown;
mod surveys;
mod threads;
mod watching;

pub(crate) use providers::{Providers, Revoker, Servers, WorkerTimer};

/// Why a message the reader waits for didn't download, once the worker downloading it stopped.
const DOWNLOADS_STOPPED: &str = "Ore stopped downloading this account’s mail after a problem of its own.";

/// Why a message of an account removed meanwhile never came.
const REMOVED: &str = "Its account was removed.";

/// Each account's syncing, and the workers doing its jobs.
pub(crate) struct Syncs {
    servers: Box<dyn Servers>,
    /// Each account's mail kept up to date with its server.
    mail: Lines<Syncing>,
    /// Each account's downloads, from the first message it downloads.
    downloads: BTreeMap<AccountId, Downloads>,
    /// The search on the servers, and each account's worker asking them.
    searching: Searching,
    /// The conversations whose servers were asked for the rest of them.
    threads: Threads,
    /// Asking each account's server how all its mail stands.
    surveys: Surveys,
    /// Hearing from each account's server unasked.
    watchers: Watchers,
    /// Each account's calendars kept up to date with its calendar service.
    calendars: CalendarSyncs,
    /// How often a watch that has to ask its server does.
    pace: Pace,
    wake: Wake,
}

/// What moving the accounts' syncing on came to.
#[derive(Debug, Default)]
struct Polled {
    /// Whether any server answered, though nothing it said may show: what Ore knows of its copies, or
    /// how far it was read, moved on.
    answered: bool,
    /// Whether what the window shows changed ([`shown`]).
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
            mail: Lines::new(wake.clone()),
            downloads: BTreeMap::new(),
            searching: Searching::default(),
            threads: Threads::default(),
            surveys: Surveys::default(),
            watchers: Watchers::default(),
            calendars: CalendarSyncs::new(wake.clone()),
            pace: Pace::EASY,
            wake,
        }
    }

    /// Whether Get Mail would ask any server or calendar service anything.
    pub(crate) fn can_refresh(&self) -> bool {
        self.mail.can_refresh() || self.calendars.lines.can_refresh()
    }

    /// Whether any account's server is being checked whole: a full pass, the person's or Ore's own.
    fn is_checking(&self) -> bool {
        self.mail.kept().any(|(_, syncing)| syncing.state().status() == Status::Checking)
    }

    /// Where keeping `account` in step stands; None when Ore can't reach its server.
    fn status(&self, account: AccountId) -> Option<Status> {
        let kept = self.mail.get(account).map(|syncing| syncing.state().status());
        kept.or_else(|| self.mail.is_stopped(account).then(|| Status::Failed(stopped())))
    }

    /// What sends `account`'s mail now, or why nothing does: the account waits for the person to
    /// sign in again, which a try wouldn't change and its server would hold against it, or Ore
    /// can't send from that kind of account yet.
    pub(crate) fn transport(&mut self, account: &Account) -> Result<Box<dyn Transport>, ServerError> {
        let waiting = self.mail.get(account.id).and_then(|syncing| syncing.state().waits_for_sign_in());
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
    /// ([`synced_at`](ore_core::sync::State::synced_at)).
    fn synced_at(&self, account: AccountId) -> Option<Timestamp> {
        self.mail.get(account)?.state().synced_at()
    }

    /// Whether any account has been kept up to date with its server since Ore opened, and stands
    /// where that left it.
    pub(crate) fn has_synced(&self) -> bool {
        self.mail.kept().any(|(_, syncing)| syncing.state().synced_at().is_some())
    }

    /// Whether no account's worker is at a job, nor any message downloading, nor any server
    /// searching or saying how its mail stands, nor any calendar service read.
    pub(crate) fn is_idle(&self) -> bool {
        self.mail.is_idle()
            && self.downloads.values().all(Downloads::is_idle)
            && self.searching.is_idle()
            && self.surveys.is_idle()
            && self.calendars.lines.is_idle()
    }

    /// When an account's mail, in `store`, or its calendars, in `calendars`, next have something to
    /// do on their own.
    pub(super) fn next_wake(&self, store: &MailStore, calendars: &CalendarStore) -> Option<Timestamp> {
        self.mail.next_wake(store).into_iter().chain(self.calendars.lines.next_wake(calendars)).min()
    }

    /// Follows the accounts in `store`, then takes in what their workers finished and starts what
    /// came due by `now`, the window's list showing `open`.
    fn poll(&mut self, store: &mut MailStore, open: Scope, now: Timestamp) -> Polled {
        let mut polled = Polled::default();
        let before = self.shown(store, open);
        self.follow(store, now);
        // Before each account's syncing moves on: it reads again what a survey found in doubt.
        self.take_surveys(store, now);
        let came = self.mail.take_finished(store, now);
        polled.answered = !came.is_empty();
        self.mail.start_due(store, now);
        self.follow_watches(store, now);
        for (account, news) in came {
            polled.problems.extend(refused::told(title(store, account), &news));
            for message in worth_fetching(store, &news.inserted) {
                self.download(store, message, Wanted::Ahead);
            }
            if !news.arrived.is_empty() {
                polled.arrived.push((account, news.arrived));
            }
        }
        polled.problems.extend(self.mail.take_problems(store));
        let finished = self.take_downloads(store);
        (polled.downloaded, polled.sourced) = (finished.downloaded, finished.sourced);
        let searched = self.take_search_answers(store);
        self.ask_surveys(store, now);
        polled.changed = searched || self.shown(store, open) != before;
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
        let Some(syncing) = self.mail.get(account) else {
            return Err(if self.mail.is_stopped(account) { Asked::Failed(stopped()) } else { Asked::Nowhere });
        };
        if let Some(why) = syncing.state().waits_for_sign_in() {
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
            let synced = self.mail.get(account).and_then(|syncing| syncing.state().synced_at());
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

    /// Keeps each account in `store` up to date from `now`, when Ore reaches its server; what was
    /// asked of the server of one gone is forgotten.
    pub(crate) fn follow(&mut self, store: &MailStore, now: Timestamp) {
        self.mail.follow(self.servers.as_mut(), store, now);
        let kept = |account: &AccountId| store.account(*account).is_some();
        self.searching.follow(kept);
        self.threads.follow(kept);
        self.surveys.follow(kept);
    }

    /// Keeps the calendars of each account in `mail` up to date from `now`, when Ore reaches its
    /// calendar service; those of an account gone leave `calendars`.
    pub(crate) fn follow_calendars(&mut self, mail: &MailStore, calendars: &mut CalendarStore, now: Timestamp) {
        self.calendars.lines.follow(self.servers.as_mut(), mail, now);
        for gone in calendars.accounts().into_iter().filter(|account| mail.account(*account).is_none()) {
            calendars.remove_account(gone);
        }
    }

    /// Get Mail: asks every account's server and calendar service what changed, now, another worker
    /// taking the place of each that stopped.
    fn refresh(&mut self, store: &mut MailStore, calendars: &mut CalendarStore, now: Timestamp) {
        for account in store.accounts() {
            self.mail.restart(self.servers.as_mut(), account);
        }
        self.surveys.hurry(now);
        self.mail.tell_all(store, &Event::Refresh, now);
        self.refresh_calendars(store, calendars, now);
    }

    /// Get Mail for calendars alone, as Refresh Calendars asks.
    fn refresh_calendars(&mut self, mail: &MailStore, calendars: &mut CalendarStore, now: Timestamp) {
        for account in mail.accounts() {
            self.calendars.lines.restart(self.servers.as_mut(), account);
        }
        self.calendars.lines.tell_all(calendars, &Event::Refresh, now);
    }

    /// The person signed in to `account` again: its server and its calendar service are asked what
    /// changed, now, another worker taking the place of one that stopped.
    fn signed_in(&mut self, store: &mut MailStore, calendars: &mut CalendarStore, account: AccountId, now: Timestamp) {
        if let Some(account) = store.account(account) {
            self.mail.restart(self.servers.as_mut(), account);
            self.calendars.lines.restart(self.servers.as_mut(), account);
        }
        self.mail.tell(store, account, Event::SignedIn, now);
        self.calendars.lines.tell(calendars, account, Event::SignedIn, now);
    }
}

impl Kind for Syncing {
    const WORKER: &'static str = "ore-sync";
    const STOPPED: &'static str =
        "Ore stopped keeping this account up to date after a problem of its own. Get Mail tries again.";

    fn session(servers: &mut dyn Servers, account: &Account) -> Option<Box<dyn Session>> {
        servers.session(account)
    }

    fn named(title: &str) -> String {
        title.to_owned()
    }
}

/// Why nothing is asked of an account's server until Get Mail: its worker stopped.
fn stopped() -> ServerError {
    ServerError::Unavailable(Syncing::STOPPED.to_owned())
}

/// The name Ore shows for `account`.
fn title(store: &MailStore, account: AccountId) -> &str {
    store.account(account).map_or("an account", Account::title)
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
        let polled = self.syncs.poll(&mut self.store, self.scope, at);
        self.tell_all(polled.problems);
        let read = self.finish_threads();
        let moved = polled.changed || polled.answered;
        if moved || read {
            self.follow_successors();
        }
        let calendared = self.poll_calendars(at, tx);
        // A server's list of an account's mailboxes may bring the Drafts a composer waits to be kept in,
        // and what it says of its Drafts take the draft one writes.
        let followed = moved && (composer::follow_accounts(self) | composer::follow_drafts(self));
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
        self.syncs.mail.tell(&mut self.store, account, Event::Refresh, format::now());
    }

    /// The person signed in to `account` again: its mail and its calendars are asked for now, with
    /// what it signs in with from now on, and what waits to be sent from it is due.
    pub(crate) fn account_signed_in(&mut self, account: AccountId) {
        self.syncs.signed_in(&mut self.store, &mut self.calendars, account, format::now());
        self.store.hurry_outbox(account, format::now());
        self.tell_let_in(account);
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
        self.syncs.refresh(&mut self.store, &mut self.calendars, format::now());
        true
    }
}

#[cfg(test)]
mod opening_tests;
#[cfg(test)]
mod tests;
