//! What reaches each account's server, by its provider: a demo account's in Ore's memory
//! ([`super::demo`]), an iCloud, Gmail or other IMAP account's over the network, signed in to with
//! the password kept for it in the system's credential store, and a Gmail or Outlook account's
//! through Google's or Microsoft's API, with the refresh token kept for it there, as the client it was
//! given to: for a Google account the one kept with it, for an Outlook account Ore's own. A Google account's
//! requests keep to the quota each of Google's APIs gives it, waiting on the worker that asks
//! ([`WorkerTimer`]). And what ends Ore's access to an account at its provider, where Ore can end it
//! itself, once the person removes the account and asks for that too ([`Servers::revoker`]).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ore_core::{Account, AccountId, Provider, Secret, ServerError};
use ore_keychain::Keychain;
use ore_net::Http;
use ore_oauth::{AccessTokens, Client, Keep};
use ore_sync::demo::{DemoCalendar, DemoServer};
use ore_sync::gmail::GmailAccount;
use ore_sync::google::{self, GoogleGrant};
use ore_sync::google_calendar::GoogleCalendarAccount;
use ore_sync::graph::GraphAccount;
use ore_sync::imap::{
    GmailImapSession, GmailImapTransport, GmailImapWatch, ImapServer, ImapSession, ImapTransport, ImapWatch, Way,
};
use ore_sync::smtp::SmtpServer;
use ore_sync::{CalendarSession, Credentials, RefreshToken, Session, Timer, Transport, Watch};
use ore_ui::format;

use super::demo;

/// Ends Ore's access to an account at its provider, handed the secret kept for it: one call to the
/// provider, made off the window's thread.
pub(crate) type Revoker = Box<dyn FnOnce(&Secret) -> Result<(), ServerError> + Send>;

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

    /// What ends Ore's access to `account` at its provider, where Ore can end it itself
    /// ([`ore_core::Revocation::OnRequest`]). Making it does no work. None for any other account, and in a
    /// run that reaches no provider.
    fn revoker(&self, account: &Account) -> Option<Revoker>;

    /// Lets go of the connections kept for the next request of any account, which may be dead: the
    /// way to the servers closed and opened again. Those in use go on.
    fn let_go(&self) {}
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
    /// What reaches the accounts over the network. None in a run that reaches no such account.
    network: Option<Network>,
    /// Each Google account, from its first session on.
    google_accounts: BTreeMap<AccountId, GoogleAccount>,
    /// Each Outlook account, from its first session on, as each Gmail account.
    outlook: BTreeMap<AccountId, GraphAccount>,
    /// The way every IMAP account's server is reached.
    way: Way,
}

/// What reaches the accounts over the network.
struct Network {
    /// Where each account keeps what signs it in: its password, or its refresh token.
    keychain: Arc<dyn Keychain>,
    /// What the requests to the services' APIs go through.
    http: Arc<dyn Http>,
    /// The client Ore is at Microsoft, when this copy is one there.
    microsoft: Option<Client>,
}

impl Network {
    /// The access tokens of an account, traded for what `keep` keeps for it.
    fn tokens(&self, keep: impl Keep + 'static) -> Arc<AccessTokens> {
        Arc::new(AccessTokens::new(self.http.clone(), keep, Arc::new(format::now)))
    }
}

/// A Google account, as Ore reaches it: its mail through Gmail, its calendars through Google
/// Calendar. Every session, transport and watch of it carries one access token, and spends from one
/// allowance of each API's quota.
struct GoogleAccount {
    gmail: GmailAccount,
    calendar: GoogleCalendarAccount,
}

/// What times an account's requests to an API that gives it a quota, or that wait for its service to
/// do better, and how long ago a watch asked, by a clock no one sets, and waits on the worker that asks.
pub(crate) struct WorkerTimer {
    started: Instant,
}

impl WorkerTimer {
    pub(crate) fn start() -> Self {
        Self { started: rune::time::now() }
    }
}

impl Timer for WorkerTimer {
    fn elapsed(&self) -> Duration {
        rune::time::now().saturating_duration_since(self.started)
    }

    fn wait(&self, how_long: Duration) {
        thread::sleep(how_long);
    }
}

impl Providers {
    /// Providers that reach every server Ore can, each account's signed in to with what `keychain`
    /// keeps for it, the services' APIs through `http`, Microsoft's where this copy is a client there.
    pub(crate) fn reaching(keychain: Arc<dyn Keychain>, microsoft: Option<Client>, http: Arc<dyn Http>) -> Self {
        Self { network: Some(Network { keychain, http, microsoft }), ..Self::default() }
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
                let keychain = self.network.as_ref()?.keychain.clone();
                Some(Reached::Imap(MailServers::new(servers, keychain, account.id, &self.way)))
            }
            Provider::GmailImap(servers) => {
                let keychain = self.network.as_ref()?.keychain.clone();
                Some(Reached::GmailImap(MailServers::new(servers, keychain, account.id, &self.way)))
            }
            Provider::Gmail => Some(Reached::Gmail(&self.google(account)?.gmail)),
            Provider::Microsoft(_) => {
                let network = self.network.as_ref()?;
                let microsoft = network.microsoft.clone()?;
                let outlook = self.outlook.entry(account.id).or_insert_with(|| {
                    let tokens = network.tokens(RefreshToken::new(microsoft, network.keychain.clone(), account.id));
                    GraphAccount::new(network.http.clone(), tokens, Arc::new(WorkerTimer::start()))
                });
                Some(Reached::Outlook(outlook))
            }
        }
    }

    /// `account`, a Google account, the same one from the first time it is asked for: None in a run
    /// that reaches no such account.
    fn google(&mut self, account: &Account) -> Option<&GoogleAccount> {
        let network = self.network.as_ref()?;
        let reached = self.google_accounts.entry(account.id).or_insert_with(|| {
            let tokens = network.tokens(GoogleGrant::new(network.keychain.clone(), account.id));
            let timer: Arc<dyn Timer> = Arc::new(WorkerTimer::start());
            let gmail = GmailAccount::new(network.http.clone(), tokens.clone(), timer.clone(), account.email.clone());
            let calendar = GoogleCalendarAccount::new(network.http.clone(), tokens, timer);
            GoogleAccount { gmail, calendar }
        });
        Some(reached)
    }
}

/// An account's server, as Ore reaches it.
enum Reached<'a> {
    /// A demo account's, in Ore's memory.
    Demo(&'a DemoServer),
    /// An IMAP account's, over the network.
    Imap(MailServers),
    /// A Gmail account over IMAP and SMTP, signed in to with an app password: its labels read and
    /// changed through Gmail's own words for them.
    GmailImap(MailServers),
    /// A Gmail account, through Google's API.
    Gmail(&'a GmailAccount),
    /// An Outlook account, through Microsoft Graph.
    Outlook(&'a GraphAccount),
}

/// The servers of an account that keeps its mail on one and sends it through another, each signed
/// in to with the password kept for it.
struct MailServers {
    imap: ImapServer,
    smtp: SmtpServer,
}

impl MailServers {
    fn new(servers: &ore_core::Servers, keychain: Arc<dyn Keychain>, account: AccountId, way: &Way) -> Self {
        let credentials = Credentials::new(keychain, account);
        Self {
            imap: ImapServer::new(servers.imap.clone(), credentials.clone()).over(way),
            smtp: SmtpServer::new(servers.smtp.clone(), credentials),
        }
    }
}

impl Servers for Providers {
    fn session(&mut self, account: &Account) -> Option<Box<dyn Session>> {
        let session: Box<dyn Session> = match self.reach(account)? {
            Reached::Demo(server) => Box::new(server.session()),
            Reached::Imap(servers) => Box::new(ImapSession::new(servers.imap)),
            Reached::GmailImap(servers) => Box::new(GmailImapSession::new(servers.imap)),
            Reached::Gmail(account) => Box::new(account.session()),
            Reached::Outlook(account) => Box::new(account.session()),
        };
        Some(session)
    }

    fn transport(&mut self, account: &Account) -> Option<Box<dyn Transport>> {
        let transport: Box<dyn Transport> = match self.reach(account)? {
            Reached::Demo(server) => Box::new(server.transport()),
            Reached::Imap(servers) => Box::new(ImapTransport::new(servers.smtp, servers.imap)),
            Reached::GmailImap(servers) => Box::new(GmailImapTransport::new(servers.smtp, servers.imap)),
            Reached::Gmail(account) => Box::new(account.transport()),
            Reached::Outlook(account) => Box::new(account.transport()),
        };
        Some(transport)
    }

    fn watch(&mut self, account: &Account) -> Option<Box<dyn Watch>> {
        let watch: Box<dyn Watch> = match self.reach(account)? {
            Reached::Demo(server) => Box::new(server.watch()),
            Reached::Imap(servers) => Box::new(ImapWatch::new(servers.imap, Arc::new(WorkerTimer::start()))),
            Reached::GmailImap(servers) => Box::new(GmailImapWatch::new(servers.imap, Arc::new(WorkerTimer::start()))),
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
            Provider::Gmail => Box::new(self.google(account)?.calendar.session()),
            // Outlook's calendars, iCloud's and other servers' aren't kept yet, nor Gmail's without
            // a sign-in on Google's page: an app password reaches no calendar.
            Provider::Microsoft(_) | Provider::Icloud(_) | Provider::Imap(_) | Provider::GmailImap(_) => return None,
        };
        Some(session)
    }

    fn revoker(&self, account: &Account) -> Option<Revoker> {
        match account.provider {
            Provider::Gmail => {
                let http = self.network.as_ref()?.http.clone();
                Some(Box::new(move |secret: &Secret| google::revoke(&*http, secret)))
            }
            // Microsoft ends a grant on the person's own page alone, and a password is no grant of Ore's.
            Provider::Microsoft(_)
            | Provider::Demo
            | Provider::Icloud(_)
            | Provider::Imap(_)
            | Provider::GmailImap(_) => None,
        }
    }

    fn let_go(&self) {
        self.way.reopened();
        if let Some(network) = &self.network {
            network.http.let_go();
        }
    }
}
