//! Adding an account: what the person enters for it ([`Entered`]), read into what signing in to
//! its servers tries ([`Trial`]) or into what to put right ([`Problem`]); and, once its servers
//! took it, the account itself. Renewing the password of an account Ore has tries the servers it
//! already signs in to, as they took it ([`Trial::renewing`]); how any account Ore has signs in
//! again is its [`Reconnection`].
//!
//! Which servers a provider has and which usernames each may take are known here, for Gmail, iCloud
//! Mail and the providers in [`Preset`]; reaching them is the app's. iCloud Mail's IMAP server usually
//! takes the name before the `@` and its SMTP server the whole address, so each is tried both ways,
//! its usual form first. Gmail's take the whole address.
//!
//! An account of a service that signs people in on its own page asks for no address and no password:
//! the service says who signed in ([`web`]). What Add Account offers is either ([`Offer`]).

mod preset;
mod web;

pub use preset::{Passcode, Preset};
pub use web::{
    Access, Failure, GoogleClient, Offer, Remedy, Renewal, Service, Via, WebSignIn, already_in, founder_code, signed_in,
};

use std::net::IpAddr;

use crate::account::names_a_mailbox;
use crate::address::{self, same_email};
use crate::{
    Account, AccountId, MailStore, Organization, Protocol, Provider, Secret, Security, Server, ServerError, Servers,
    single_line,
};

/// The domains of the addresses iCloud Mail signs in with. An Apple Account's own address at
/// another domain, or an iCloud+ custom domain, is no IMAP login.
const ICLOUD_DOMAINS: [&str; 3] = ["icloud.com", "me.com", "mac.com"];

/// Which kind of account that signs in to its servers with a password is added.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Gmail and Google Workspace, without Google's page: its servers are known, and Ore signs in
    /// with an app password.
    Gmail,
    /// iCloud Mail: its servers are known, and Ore signs in with an app-specific password.
    Icloud,
    /// A provider whose servers are known: an IMAP account like any other once it is added.
    Preset(Preset),
    /// Any other server that keeps mail on IMAP and sends it through SMTP: the person says where
    /// they are.
    Imap,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Gmail => "Gmail",
            Self::Icloud => "iCloud Mail",
            Self::Preset(preset) => preset.name(),
            Self::Imap => "Other Mail Server",
        }
    }

    /// What its servers take for a password.
    pub fn passcode(self) -> Passcode {
        match self {
            Self::Gmail => Passcode::AppPassword,
            Self::Icloud => Passcode::AppSpecificPassword,
            Self::Preset(preset) => preset.passcode(),
            Self::Imap => Passcode::Password,
        }
    }

    /// The password as its servers take it, from what the person typed: one the provider made, pasted
    /// with the spaces or line break it was shown with, loses them. The account's own is taken as
    /// typed, spaces and all.
    pub fn password(self, typed: &str) -> Secret {
        if !self.passcode().is_made() {
            return Secret::new(typed);
        }
        // Room for all of it from the start: a buffer that grew would leave its old copy behind.
        let mut kept = String::with_capacity(typed.len());
        kept.extend(typed.chars().filter(|c| !c.is_whitespace()));
        Secret::new(kept)
    }
}

/// What the person entered to add an account, as typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entered {
    pub kind: Kind,
    /// The name recipients see on mail from the account; empty for the address's local part.
    pub name: String,
    pub email: String,
    pub password: Secret,
    /// Where the servers of [`Kind::Imap`] are; any other kind's are known.
    pub imap: EnteredServer,
    pub smtp: EnteredServer,
}

impl Entered {
    /// Nothing entered yet for an account of `kind`: its servers made private from the first byte
    /// for IMAP, and with STARTTLS on the port every submission server listens on for SMTP.
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            name: String::new(),
            email: String::new(),
            password: Secret::default(),
            imap: EnteredServer::new(Security::Tls),
            smtp: EnteredServer::new(Security::StartTls),
        }
    }
}

/// A server as the person describes it, each field as typed. An empty port is the one its
/// security usually takes, an empty username the account's address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnteredServer {
    pub host: String,
    pub port: String,
    pub security: Security,
    pub username: String,
}

impl EnteredServer {
    pub fn new(security: Security) -> Self {
        Self { host: String::new(), port: String::new(), security, username: String::new() }
    }
}

/// What the person entered that can't be signed in with: the field to put right, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub field: Field,
    /// A sentence or two.
    pub why: String,
}

impl Problem {
    fn new(field: Field, why: impl Into<String>) -> Self {
        Self { field, why: why.into() }
    }
}

/// One of the fields the person fills in to add an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Name,
    Email,
    Password,
    Host(Protocol),
    Port(Protocol),
    Username(Protocol),
    /// The code to the Google client of Ore's founder.
    FounderCode,
}

/// What signing in to an account tries: its address and the name it sends under, and each of its
/// servers with the usernames to try on it, in turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trial {
    pub kind: Kind,
    pub email: String,
    pub name: String,
    pub imap: Tries,
    pub smtp: Tries,
}

/// A server, and the usernames to try on it in turn: the first that signs in is the one the
/// account keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tries {
    server: Server,
    usernames: Vec<String>,
}

impl Tries {
    /// `server`, signed in to as `usernames` in turn; as its own username when there are none.
    fn new(server: Server, usernames: Vec<String>) -> Self {
        let usernames = if usernames.is_empty() { vec![server.username.clone()] } else { usernames };
        Self { server, usernames }
    }

    /// The server as each username signs in to it, in the order they are tried.
    pub fn each(&self) -> impl Iterator<Item = Server> + '_ {
        self.usernames.iter().map(|username| Server { username: username.clone(), ..self.server.clone() })
    }

    pub fn host(&self) -> &str {
        &self.server.host
    }
}

/// Why signing in to a trial's servers didn't work: what its server of `protocol` said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotSignedIn {
    pub protocol: Protocol,
    pub error: ServerError,
}

/// What the person entered, read into what signing in tries; or the first field to put right, in
/// the order the fields are filled in. An address already in Ore, under any kind of account, is
/// refused: its mail would come in twice.
pub fn read(entered: &Entered, store: &MailStore) -> Result<Trial, Problem> {
    let kind = entered.kind;
    let email = entered.email.trim();
    if !names_a_mailbox(email) {
        return Err(Problem::new(Field::Email, "Enter a full email address, such as name@example.com."));
    }
    if kind == Kind::Icloud && !is_icloud_mail(email) {
        return Err(Problem::new(
            Field::Email,
            "Use your iCloud Mail address (name@icloud.com), not your Apple Account’s email. If you don’t have \
             one yet, turn on iCloud Mail in your Apple Account’s iCloud settings.",
        ));
    }
    if store.accounts().iter().any(|account| same_email(&account.email, email)) {
        return Err(Problem::new(Field::Email, format!("{email} is in Ore already.")));
    }
    password(kind, entered.password.expose())?;
    let (imap, smtp) = match kind {
        Kind::Icloud => icloud(email),
        Kind::Gmail => {
            let Servers { imap, smtp } = Servers::gmail(email);
            (Tries::new(imap, Vec::new()), Tries::new(smtp, Vec::new()))
        }
        Kind::Preset(preset) => {
            let Servers { imap, smtp } = preset.servers(email);
            (Tries::new(imap, preset.usernames(email)), Tries::new(smtp, preset.usernames(email)))
        }
        Kind::Imap => (
            Tries::new(server(&entered.imap, Protocol::Imap, email)?, Vec::new()),
            Tries::new(server(&entered.smtp, Protocol::Smtp, email)?, Vec::new()),
        ),
    };
    let name = single_line(entered.name.trim());
    let name = if name.is_empty() { local_part(email).to_owned() } else { name };
    Ok(Trial { kind, email: email.to_owned(), name, imap, smtp })
}

/// The password an account of `kind` signs in with, from what the person typed
/// ([`Kind::password`]); or, when that is nothing, the field to fill in.
pub fn password(kind: Kind, typed: &str) -> Result<Secret, Problem> {
    let password = kind.password(typed);
    if password.is_empty() {
        let passcode = kind.passcode();
        let for_ore = if passcode.is_made() { " for Ore" } else { "" };
        return Err(Problem::new(Field::Password, format!("Enter {}{for_ore}.", passcode.in_words())));
    }
    Ok(password)
}

/// How an account Ore has signs in again, once its servers no longer let Ore in or the person
/// changed how they sign in: the one place that says so, for every way the person reconnects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reconnection {
    /// With a new password, tried on the servers it signs in to ([`Trial::renewing`]).
    Password(Box<Trial>),
    /// On its service's page, in the person's browser.
    Web(Renewal),
}

impl Reconnection {
    /// How `account` signs in again; none for one that signs in with nothing Ore keeps.
    pub fn of(account: &Account) -> Option<Self> {
        match Trial::renewing(account) {
            Some(trial) => Some(Self::Password(Box::new(trial))),
            None => Renewal::of(account).map(Self::Web),
        }
    }
}

impl Trial {
    /// What renewing `account`'s password tries: the servers it signs in to, as they took it. None
    /// for an account that signs in to no server with a password.
    pub fn renewing(account: &Account) -> Option<Self> {
        let (kind, servers) = match &account.provider {
            Provider::Icloud(servers) => (Kind::Icloud, servers),
            Provider::GmailImap(servers) => (Kind::Gmail, servers),
            Provider::Imap(servers) => (Preset::of(servers).map_or(Kind::Imap, Kind::Preset), servers),
            Provider::Demo | Provider::Gmail | Provider::Microsoft(_) => return None,
        };
        Some(Self {
            kind,
            email: account.email.clone(),
            name: account.display_name.clone(),
            imap: Tries::new(servers.imap.clone(), Vec::new()),
            smtp: Tries::new(servers.smtp.clone(), Vec::new()),
        })
    }

    /// What to tell the person when signing in didn't work, in a sentence or two. A password iCloud
    /// Mail or Gmail turns down is most often the account's own, which no mail app may sign in
    /// with; Gmail's is also turned down where a work or school has IMAP off.
    pub fn why_not(&self, not: &NotSignedIn) -> String {
        let host = match not.protocol {
            Protocol::Imap => self.imap.host(),
            Protocol::Smtp => self.smtp.host(),
        };
        match (&not.error, self.kind) {
            (ServerError::SignInRefused(_), Kind::Icloud) => "iCloud Mail turned down the address or password. Ore \
                 signs in with an app-specific password made for it in your Apple Account, not with the Apple \
                 Account’s own password."
                .to_owned(),
            (ServerError::SignInRefused(_), Kind::Gmail) => "Google turned down the address or password. Ore signs \
                 in with an app password made for it in your Google Account, not with the account’s own password. \
                 A work or school account’s administrator may also have turned IMAP off."
                .to_owned(),
            (ServerError::SignInRefused(said), Kind::Preset(preset)) => {
                let name = preset.name();
                let takes = match preset.passcode() {
                    Passcode::Password => String::new(),
                    made => format!(" It takes {}, not the account’s own password.", made.in_words()),
                };
                format!(
                    "{name} turned down the address or password.{takes} IMAP may also be off in {name}’s settings. \
                     {said}"
                )
            }
            (ServerError::SignInRefused(said), Kind::Imap) => {
                format!("{host} turned down the {} username or password. {said}", not.protocol.name())
            }
            (error, _) => format!("Ore couldn’t sign in to {host}. {error}"),
        }
    }

    /// The account, under `id`, its servers signed in to as `servers` say. Gmail files mail in
    /// labels.
    pub fn account(&self, id: AccountId, servers: Servers) -> Account {
        let (provider, organization) = match self.kind {
            Kind::Icloud => (Provider::Icloud(servers), Organization::Folders),
            Kind::Gmail => (Provider::GmailImap(servers), Organization::Labels),
            Kind::Preset(_) | Kind::Imap => (Provider::Imap(servers), Organization::Folders),
        };
        Account::new(id, provider, self.email.clone(), self.name.clone()).with_organization(organization)
    }
}

/// iCloud Mail's servers for `email`: IMAP takes the name before the `@` first, SMTP the whole
/// address first.
fn icloud(email: &str) -> (Tries, Tries) {
    let local = local_part(email).to_owned();
    let Servers { imap, smtp } = Servers::icloud(local.clone(), email);
    let imap = Tries::new(imap, vec![local.clone(), email.to_owned()]);
    let smtp = Tries::new(smtp, vec![email.to_owned(), local]);
    (imap, smtp)
}

/// The server of `protocol` the person described in `entered`, signed in to as `email` when they
/// named no one else.
fn server(entered: &EnteredServer, protocol: Protocol, email: &str) -> Result<Server, Problem> {
    let host = host(entered.host.trim(), protocol)?;
    let port = entered.port.trim();
    let port = if port.is_empty() {
        entered.security.usual_port(protocol)
    } else {
        match port.parse::<u16>() {
            Ok(port) if port > 0 => port,
            _ => {
                let why = format!("The {} port is a number from 1 to 65535.", protocol.name());
                return Err(Problem::new(Field::Port(protocol), why));
            }
        }
    };
    let username = entered.username.trim();
    let username = if username.is_empty() { email } else { username };
    Ok(Server::new(host, port, entered.security, username))
}

/// The server of `protocol` the person typed as `typed`, by the name it is looked up by and its
/// certificate names it by: in ASCII, a name in letters of any other script as its A-labels (RFC
/// 9525 §2.3), and an address without the brackets one of IPv6 is written in beside a port.
fn host(typed: &str, protocol: Protocol) -> Result<String, Problem> {
    let problem = |why: String| Problem::new(Field::Host(protocol), why);
    let (name, example) = (protocol.name(), example_host(protocol));
    if typed.is_empty() {
        return Err(problem(format!("Enter the {name} server, such as {example}.")));
    }
    let bare = typed.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')).unwrap_or(typed);
    if let Ok(address) = bare.parse::<IpAddr>() {
        return Ok(address.to_string());
    }
    if typed.contains(':') && !typed.contains('/') {
        return Err(problem("Enter the port in its own field.".to_owned()));
    }
    // One in ASCII is the network's to judge: a name on it may hold what a domain's may not.
    let ascii = if typed.is_ascii() { Some(typed.to_owned()) } else { address::to_ascii(typed) };
    ascii
        .filter(|host| !host.contains(|c: char| c.is_whitespace() || matches!(c, '/' | '[' | ']')))
        .ok_or_else(|| problem(format!("Enter only the server’s name, such as {example}.")))
}

fn example_host(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Imap => "imap.example.com",
        Protocol::Smtp => "smtp.example.com",
    }
}

/// Whether `email` is an iCloud Mail address.
fn is_icloud_mail(email: &str) -> bool {
    email.rsplit_once('@').is_some_and(|(_, domain)| ICLOUD_DOMAINS.iter().any(|d| domain.eq_ignore_ascii_case(d)))
}

/// What comes before the last `@` of `email`.
fn local_part(email: &str) -> &str {
    email.rsplit_once('@').map_or(email, |(local, _)| local)
}

#[cfg(test)]
mod tests;
