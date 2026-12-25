//! What reaches each account's server, by its provider: a demo account's in Ore's memory
//! ([`super::demo`]), an iCloud, Gmail or other IMAP account's over the network, signed in to with
//! the password kept for it in the system's credential store, and a Gmail or Outlook account's
//! through Google's or Microsoft's API, with the refresh token kept for it there. A Google account's
//! requests keep to the quota each of Google's APIs gives it, waiting on the worker that asks
//! ([`WorkerTimer`]). And what ends Ore's access to an account at its provider, where Ore can end it
//! itself, once the person removes the account and asks for that too ([`Servers::revoker`]).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ore_core::{Account, AccountId, Provider, Revocation, Secret, ServerError};
use ore_keychain::Keychain;
use ore_net::Http;
use ore_oauth::{AccessTokens, Client};
use ore_sync::demo::{DemoCalendar, DemoServer};
use ore_sync::gmail::GmailAccount;
use ore_sync::google_calendar::GoogleCalendarAccount;
use ore_sync::graph::GraphAccount;
use ore_sync::imap::{
    GmailImapSession, GmailImapTransport, GmailImapWatch, ImapServer, ImapSession, ImapTransport, ImapWatch, Way,
};
use ore_sync::smtp::SmtpServer;
use ore_sync::{CalendarSession, Credentials, RefreshToken, Session, Timer, Transport, Watch};
use ore_ui::format;

use super::demo;
use crate::app::outside::Clients;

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
    /// ([`Revocation::OnRequest`]). Making it does no work. None for any other account, and in a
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
    /// The way every IMAP account's server is reached.
    way: Way,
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
/// Calendar. Every session, transport and watch of it carries one access token, and spends from one
/// allowance of each API's quota.
struct GoogleAccount {
    gmail: GmailAccount,
    calendar: GoogleCalendarAccount,
}

/// What times an account's requests to an API that gives it a quota, or that wait for its service to
/// do better, by a clock no one sets, and waits on the worker that asks.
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
            way: Way::default(),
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
                Some(Reached::Imap(MailServers::new(servers, keychain, account.id, &self.way)))
            }
            Provider::GmailImap(servers) => {
                let keychain = self.keychain.clone()?;
                Some(Reached::GmailImap(MailServers::new(servers, keychain, account.id, &self.way)))
            }
            Provider::Gmail => Some(Reached::Gmail(&self.google(account)?.gmail)),
            Provider::Microsoft(_) => {
                let (keychain, microsoft) = (self.keychain.clone()?, self.microsoft.as_ref()?);
                let outlook = self.outlook.entry(account.id).or_insert_with(|| {
                    let tokens = microsoft.tokens(keychain, account.id);
                    GraphAccount::new(microsoft.http.clone(), tokens, Arc::new(WorkerTimer::start()))
                });
                Some(Reached::Outlook(outlook))
            }
        }
    }

    /// The service a Gmail or Outlook account is reached through, when this copy of Ore is a client
    /// there; none for any other account.
    fn service(&self, provider: &Provider) -> Option<&WebService> {
        match provider {
            Provider::Gmail => self.google.as_ref(),
            Provider::Microsoft(_) => self.microsoft.as_ref(),
            Provider::Demo | Provider::Icloud(_) | Provider::Imap(_) | Provider::GmailImap(_) => None,
        }
    }

    /// `account`, a Google account, the same one from the first time it is asked for: None in a run
    /// that reaches no such account, or when this copy of Ore isn't a client at Google.
    fn google(&mut self, account: &Account) -> Option<&GoogleAccount> {
        let (keychain, google) = (self.keychain.clone()?, self.google.as_ref()?);
        let reached = self.google_accounts.entry(account.id).or_insert_with(|| {
            let tokens = google.tokens(keychain, account.id);
            let timer: Arc<dyn Timer> = Arc::new(WorkerTimer::start());
            let gmail = GmailAccount::new(google.http.clone(), tokens.clone(), timer.clone(), account.email.clone());
            let calendar = GoogleCalendarAccount::new(google.http.clone(), tokens, timer);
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
            Reached::Imap(servers) => Box::new(ImapWatch::new(servers.imap)),
            Reached::GmailImap(servers) => Box::new(GmailImapWatch::new(servers.imap)),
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
        if account.provider.revocation() != Revocation::OnRequest {
            return None;
        }
        let service = self.service(&account.provider)?;
        let (client, http) = (service.client.clone(), service.http.clone());
        Some(Box::new(move |secret: &Secret| ore_oauth::revoke(&*http, &client, secret)))
    }

    fn let_go(&self) {
        self.way.reopened();
        for service in self.google.iter().chain(&self.microsoft) {
            service.http.let_go();
        }
    }
}
