//! The sheet that adds an account or renews its sign-in, as one state machine: closed, open on the
//! providers the person chooses among, or open on a form they fill in, which waits while Ore signs in
//! with what they entered, or while the person signs in on their service's page in their browser. The
//! file of a Google client they chose has a state of its own on it ([`ClientFile`]), as Ore reads it
//! while they go on. [`step`] moves the sheet on and returns what the host is to do.

use std::path::PathBuf;

use ore_core::adding::{
    self, Access, Entered, EnteredServer, Failure, Field, GoogleClient, Kind, Offer, Problem, Reconnection, Renewal,
    Service, Trial, Via, WebSignIn,
};
use ore_core::{Account, AccountId, MailStore, Protocol, Secret, Security, Server, Servers};
use rune::TextEdit;

/// The sheet.
#[derive(Clone, Debug, Default)]
pub enum Sheet {
    #[default]
    Closed,
    /// Add Account, before the person has chosen whose mail to add.
    Choosing,
    Open(Box<Form>),
}

impl Sheet {
    pub fn is_open(&self) -> bool {
        !matches!(self, Self::Closed)
    }

    /// The form, if the sheet is open on one.
    pub fn form(&self) -> Option<&Form> {
        match self {
            Self::Open(form) => Some(form),
            Self::Closed | Self::Choosing => None,
        }
    }

    /// The account the sheet signs in again, while it does.
    pub fn renewing(&self) -> Option<AccountId> {
        match &self.form()?.purpose {
            Purpose::Renew { account, .. } => Some(*account),
            Purpose::SignInAgain { renewal, .. } => Some(renewal.account),
            Purpose::Add(_) => None,
        }
    }

    /// The open form's `field`, for its edits to land in; none once the sheet closed.
    pub fn field_mut(&mut self, field: Field) -> Option<&mut TextEdit> {
        match self {
            Self::Open(form) => Some(form.field_mut(field)),
            Self::Closed | Self::Choosing => None,
        }
    }
}

/// What the sheet is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Adding an account of the kind offered.
    Add(Offer),
    /// Giving `account` its password again: what signing in tries is known from it.
    Renew { account: AccountId, trial: Box<Trial> },
    /// Signing an account in again on its service's page, `through` which client.
    SignInAgain { renewal: Renewal, through: Again },
}

/// Which client an account signs in again through, on its service's page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Again {
    /// Ore looks whether it kept the one the account signed in through before.
    Looking,
    /// That one.
    Before,
    /// One the person gives, `via` its page. The one before is there to go back to when it was `kept`.
    Given { via: Via, kept: bool },
}

impl Again {
    /// What the person picks among for an account on `service`: the client before, where it was kept,
    /// which is none of those they give; and each they may give. Nothing, until Ore knows.
    pub fn choices(self, service: Service) -> Vec<Option<Via>> {
        let kept = match self {
            Self::Looking => return Vec::new(),
            Self::Before => true,
            Self::Given { kept, .. } => kept,
        };
        kept.then_some(None).into_iter().chain(Via::to_give(service).iter().copied().map(Some)).collect()
    }

    /// The choice it is ([`Again::choices`]).
    pub fn choice(self) -> Option<Via> {
        match self {
            Self::Looking | Self::Before => None,
            Self::Given { via, .. } => Some(via),
        }
    }
}

/// The file of the person's own Google client, which Google gives them to download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientFile {
    /// None was chosen.
    None,
    /// Ore reads the one at this path.
    Reading(PathBuf),
    /// It is this client's.
    Read(GoogleClient),
    /// It is no client's, or couldn't be read: what to tell the person.
    Unread(String),
}

/// The form: what it is for, what the person entered, and where it stands.
#[derive(Clone, Debug)]
pub struct Form {
    purpose: Purpose,
    name: TextEdit,
    email: TextEdit,
    password: TextEdit,
    imap: ServerFields,
    smtp: ServerFields,
    founder_code: TextEdit,
    client: ClientFile,
    phase: Phase,
}

/// What the person entered for one of another kind's servers.
#[derive(Clone, Debug)]
struct ServerFields {
    host: TextEdit,
    port: TextEdit,
    username: TextEdit,
    security: Security,
}

impl ServerFields {
    fn new(security: Security) -> Self {
        Self { host: TextEdit::default(), port: TextEdit::default(), username: TextEdit::default(), security }
    }

    /// Filled in with where `server` is. Its port is left to its security, and its username to the
    /// address, as the form says.
    fn at(server: &Server) -> Self {
        let mut fields = Self::new(server.security);
        fields.host.replace_text(&server.host);
        fields
    }

    fn entered(&self) -> EnteredServer {
        EnteredServer {
            host: self.host.text.clone(),
            port: self.port.text.clone(),
            security: self.security,
            username: self.username.text.clone(),
        }
    }
}

/// Where the form stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The person fills it in; what the last try came to, when it didn't work.
    Entering(Option<Said>),
    /// Ore signs in with what was entered: the fields wait, and Cancel stops waiting.
    SigningIn,
    /// The person signs in on their service's page, in their browser: Cancel stops waiting.
    InBrowser(Browser),
}

/// Where the service's page stands, while the person signs in on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Browser {
    /// Ore readies the page and has the browser open it.
    Opening,
    /// The browser opened the page at this address, which the person can open again.
    Opened(String),
    /// The browser didn't open the page at `page`, for the reason given: the person opens it.
    Unopened { page: String, why: String },
}

impl Phase {
    /// Whether Ore waits for a sign-in: the form's fields and choices wait with it.
    pub fn is_waiting(&self) -> bool {
        !matches!(self, Self::Entering(_))
    }
}

/// Why the last try didn't work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// A field to put right, before any server was asked.
    Field(Problem),
    /// What signing in came to.
    Servers(Failure),
}

impl Form {
    fn new(purpose: Purpose) -> Self {
        let blank = Entered::new(Kind::Imap);
        Self {
            purpose,
            name: TextEdit::default(),
            email: TextEdit::default(),
            password: TextEdit::default().secure(),
            imap: ServerFields::new(blank.imap.security),
            smtp: ServerFields::new(blank.smtp.security),
            founder_code: TextEdit::default().secure(),
            client: ClientFile::None,
            phase: Phase::Entering(None),
        }
    }

    pub fn purpose(&self) -> &Purpose {
        &self.purpose
    }

    /// What it adds, while it adds an account.
    pub fn offer(&self) -> Option<Offer> {
        match &self.purpose {
            Purpose::Add(offer) => Some(*offer),
            Purpose::Renew { .. } | Purpose::SignInAgain { .. } => None,
        }
    }

    /// The kind of account it adds or renews, when that signs in with a password.
    pub fn kind(&self) -> Option<Kind> {
        match &self.purpose {
            Purpose::Add(Offer::Password(kind)) => Some(*kind),
            Purpose::Renew { trial, .. } => Some(trial.kind),
            Purpose::Add(Offer::Web(_)) | Purpose::SignInAgain { .. } => None,
        }
    }

    /// The servers Ore knows for the address entered, while it adds an account of a provider whose servers
    /// it knows ([`Kind::Preset`]).
    pub fn preset_servers(&self) -> Option<Servers> {
        match &self.purpose {
            Purpose::Add(Offer::Password(Kind::Preset(preset))) => Some(preset.servers(self.email.text.trim())),
            _ => None,
        }
    }

    /// The service whose page the person signs in on, for an account that does.
    pub fn service(&self) -> Option<Service> {
        match &self.purpose {
            Purpose::Add(Offer::Web(via)) => Some(via.service()),
            Purpose::SignInAgain { renewal, .. } => Some(renewal.service),
            Purpose::Add(Offer::Password(_)) | Purpose::Renew { .. } => None,
        }
    }

    /// The client the person gives Ore to sign in through on the service's page, when they give one.
    fn given(&self) -> Option<Via> {
        match &self.purpose {
            Purpose::Add(Offer::Web(via)) | Purpose::SignInAgain { through: Again::Given { via, .. }, .. } => {
                Some(*via)
            }
            _ => None,
        }
    }

    /// The file of the person's own Google client.
    pub fn client(&self) -> &ClientFile {
        &self.client
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    /// What the last try came to that `field` is to put right, if anything.
    pub fn problem(&self, field: Field) -> Option<&str> {
        match &self.phase {
            Phase::Entering(Some(Said::Field(problem))) if problem.field == field => Some(&problem.why),
            _ => None,
        }
    }

    /// What signing in last came to, when its servers turned it down or couldn't be reached.
    pub fn servers_said(&self) -> Option<&Failure> {
        match &self.phase {
            Phase::Entering(Some(Said::Servers(failure))) => Some(failure),
            _ => None,
        }
    }

    pub fn field(&self, field: Field) -> &TextEdit {
        match field {
            Field::Name => &self.name,
            Field::Email => &self.email,
            Field::Password => &self.password,
            Field::Host(protocol) => &self.server(protocol).host,
            Field::Port(protocol) => &self.server(protocol).port,
            Field::Username(protocol) => &self.server(protocol).username,
            Field::FounderCode => &self.founder_code,
        }
    }

    fn field_mut(&mut self, field: Field) -> &mut TextEdit {
        match field {
            Field::Name => &mut self.name,
            Field::Email => &mut self.email,
            Field::Password => &mut self.password,
            Field::Host(protocol) => &mut self.server_mut(protocol).host,
            Field::Port(protocol) => &mut self.server_mut(protocol).port,
            Field::Username(protocol) => &mut self.server_mut(protocol).username,
            Field::FounderCode => &mut self.founder_code,
        }
    }

    /// How a connection to its server of `protocol` is made private.
    pub fn security(&self, protocol: Protocol) -> Security {
        self.server(protocol).security
    }

    fn server(&self, protocol: Protocol) -> &ServerFields {
        match protocol {
            Protocol::Imap => &self.imap,
            Protocol::Smtp => &self.smtp,
        }
    }

    fn server_mut(&mut self, protocol: Protocol) -> &mut ServerFields {
        match protocol {
            Protocol::Imap => &mut self.imap,
            Protocol::Smtp => &mut self.smtp,
        }
    }

    /// Whether the person may go back from it to the providers: while they add an account, and Ore
    /// doesn't sign in to it.
    pub fn goes_back(&self) -> bool {
        matches!(self.purpose, Purpose::Add(_)) && !self.phase.is_waiting()
    }

    /// Whether Ore can try what was entered: it waits for the person, and every field a sign-in
    /// can't do without has something in it. What they hold is read once the person tries. A
    /// sign-in on a service's page asks for no more than the client the person gives for it.
    pub fn can_submit(&self) -> bool {
        if self.phase.is_waiting() {
            return false;
        }
        let filled = |edit: &TextEdit| !edit.text.trim().is_empty();
        let password = |kind: Kind| !kind.password(&self.password.text).is_empty();
        match &self.purpose {
            Purpose::Add(Offer::Password(kind)) => {
                let named = *kind != Kind::Imap || filled(&self.imap.host) && filled(&self.smtp.host);
                password(*kind) && self.email.text.contains('@') && named
            }
            Purpose::Renew { trial, .. } => password(trial.kind),
            Purpose::Add(Offer::Web(via)) | Purpose::SignInAgain { through: Again::Given { via, .. }, .. } => match via
            {
                Via::Microsoft => true,
                Via::OwnGoogle => matches!(self.client, ClientFile::Read(_)),
                Via::FounderGoogle => filled(&self.founder_code),
            },
            Purpose::SignInAgain { through: Again::Before, .. } => true,
            Purpose::SignInAgain { through: Again::Looking, .. } => false,
        }
    }

    /// The address of the service's page the person signs in on, once the browser was asked to
    /// open it.
    pub fn page(&self) -> Option<&str> {
        match &self.phase {
            Phase::InBrowser(Browser::Opened(page) | Browser::Unopened { page, .. }) => Some(page),
            _ => None,
        }
    }

    /// What signing in with what the person entered tries, or what to put right. `store` holds the
    /// accounts Ore has, which a new one mustn't repeat.
    pub fn read(&self, store: &MailStore) -> Result<Attempt, Said> {
        match &self.purpose {
            Purpose::Add(Offer::Password(kind)) => {
                let entered = Entered {
                    kind: *kind,
                    name: self.name.text.clone(),
                    email: self.email.text.clone(),
                    password: Secret::new(self.password.text.as_str()),
                    imap: self.imap.entered(),
                    smtp: self.smtp.entered(),
                };
                let trial = adding::read(&entered, store).map_err(Said::Field)?;
                let password = adding::password(*kind, entered.password.expose()).map_err(Said::Field)?;
                Ok(Attempt::Password { trial: Box::new(trial), password, renewing: None })
            }
            Purpose::Renew { account, trial } => {
                let password = adding::password(trial.kind, &self.password.text).map_err(Said::Field)?;
                Ok(Attempt::Password { trial: trial.clone(), password, renewing: Some(*account) })
            }
            Purpose::Add(Offer::Web(via)) => Ok(Attempt::Web(WebSignIn::Add(self.access(*via)?))),
            Purpose::SignInAgain { renewal, .. } => {
                let given = self.given().map(|via| self.access(via)).transpose()?;
                Ok(Attempt::Web(WebSignIn::Renew(renewal.clone(), given)))
            }
        }
    }

    /// What the person gave to sign in `via` its page, or what to put right.
    fn access(&self, via: Via) -> Result<Access, Said> {
        match (via, &self.client) {
            (Via::Microsoft, _) => Ok(Access::Microsoft),
            (Via::OwnGoogle, ClientFile::Read(client)) => Ok(Access::OwnGoogle(client.clone())),
            (Via::OwnGoogle, _) => Err(Said::Servers("Choose your client file first.".to_owned().into())),
            (Via::FounderGoogle, _) => {
                adding::founder_code(&self.founder_code.text).map(Access::FounderGoogle).map_err(Said::Field)
            }
        }
    }
}

/// A sign-in for the host to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Attempt {
    /// Signing in to the servers `trial` tries with the password the person gave: for an account
    /// to add, or to renew the password of the account `renewing`.
    Password { trial: Box<Trial>, password: Secret, renewing: Option<AccountId> },
    /// The person signing in on their service's page.
    Web(WebSignIn),
}

/// What happens to the sheet.
#[derive(Clone, Debug)]
pub enum Event<'a> {
    /// Add Account, or Back on one of its forms: the sheet shows the providers to choose among.
    Choose,
    /// What to add was chosen: the sheet opens on its form.
    Add(Offer),
    /// Reconnect…: the sheet opens on what `account` signs in with.
    Renew(&'a Account),
    /// Another way to add the same mail was picked, while one is added: Gmail on Google's page rather
    /// than with an app password, say ([`Offer::turns_to`]).
    Turn(Offer),
    /// The person is to name the servers of a provider themselves, starting from those Ore knows.
    EditServers,
    /// Whether Ore kept the client `account` signed in through before.
    ClientKept { account: AccountId, kept: bool },
    /// Which client to sign in again through was picked: one the person gives, or none for the one
    /// before.
    PickAgain(Option<Via>),
    /// The person chose the file of their own Google client.
    ChoseClient(PathBuf),
    /// What the `file` they chose reads as, or what to tell them.
    ClientRead { file: PathBuf, read: Result<GoogleClient, String> },
    /// Another way of making a server's connections private was picked.
    Secure(Protocol, Security),
    /// The person changed what a field holds.
    Edited,
    /// Sign In or Save, or Return in a field: what the fields read as ([`Form::read`]).
    Submitted(Result<Box<Attempt>, Said>),
    /// The browser was asked to open the service's page at `page`: it did, or why it didn't.
    PageOpened { page: String, opened: Result<(), String> },
    /// Cancel, Escape, or the close button.
    Cancel,
    /// The sign-in under way ended: it was taken, or what to tell the person.
    SignedIn(Result<(), Failure>),
}

/// What a step asks of the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Nothing more.
    None,
    /// Sign in as `attempt` says, and answer with [`Event::SignedIn`]; for a sign-in on a
    /// service's page, with [`Event::PageOpened`] first.
    SignIn(Box<Attempt>),
    /// Look whether Ore kept the client this account signed in through before, and answer with
    /// [`Event::ClientKept`].
    FindClient(AccountId),
    /// Read the file of the person's own Google client, and answer with [`Event::ClientRead`].
    ReadClient(PathBuf),
    /// Stop waiting for the sign-in under way: what it comes to changes nothing on the sheet.
    StopSigningIn,
}

/// Moves the sheet on by `event`.
pub fn step(sheet: &mut Sheet, event: Event<'_>) -> Effect {
    match (&mut *sheet, event) {
        (Sheet::Closed, Event::Choose) => {
            *sheet = Sheet::Choosing;
            Effect::None
        }
        (Sheet::Open(form), Event::Choose) if form.goes_back() => {
            *sheet = Sheet::Choosing;
            Effect::None
        }
        (Sheet::Choosing, Event::Cancel) => {
            *sheet = Sheet::Closed;
            Effect::None
        }
        (Sheet::Closed | Sheet::Choosing, Event::Add(offer)) => open(sheet, Purpose::Add(offer)),
        (Sheet::Closed, Event::Renew(account)) => match renewal(account) {
            Some(purpose) => open(sheet, purpose),
            None => Effect::None,
        },
        (Sheet::Open(form), Event::Cancel) => {
            let waiting = form.phase.is_waiting();
            *sheet = Sheet::Closed;
            if waiting { Effect::StopSigningIn } else { Effect::None }
        }
        (Sheet::Open(form), Event::SignedIn(signed_in)) if form.phase.is_waiting() => {
            match signed_in {
                Ok(()) => *sheet = Sheet::Closed,
                Err(failure) => form.phase = Phase::Entering(Some(Said::Servers(failure))),
            }
            Effect::None
        }
        (Sheet::Open(form), Event::PageOpened { page, opened }) => {
            if form.phase == Phase::InBrowser(Browser::Opening) {
                form.phase = Phase::InBrowser(match opened {
                    Ok(()) => Browser::Opened(page),
                    Err(why) => Browser::Unopened { page, why },
                });
            }
            Effect::None
        }
        // Whatever else the person went on to meanwhile.
        (Sheet::Open(form), Event::ClientRead { file, read }) => {
            if form.client == ClientFile::Reading(file) {
                form.client = match read {
                    Ok(client) => ClientFile::Read(client),
                    Err(why) => ClientFile::Unread(why),
                };
            }
            Effect::None
        }
        (Sheet::Open(form), event) if !form.phase.is_waiting() => enter(form, event),
        _ => Effect::None,
    }
}

/// What signing `account` in again asks for: its password, or a sign-in on its service's page,
/// through the client it signed in through before where there is no other, and otherwise once Ore
/// knows whether it kept that. None for an account that signs in with neither.
fn renewal(account: &Account) -> Option<Purpose> {
    Some(match Reconnection::of(account)? {
        Reconnection::Password(trial) => Purpose::Renew { account: account.id, trial },
        Reconnection::Web(renewal) => {
            let through = if Via::to_give(renewal.service).is_empty() { Again::Before } else { Again::Looking };
            Purpose::SignInAgain { renewal, through }
        }
    })
}

fn open(sheet: &mut Sheet, purpose: Purpose) -> Effect {
    let effect = match &purpose {
        Purpose::SignInAgain { renewal, through: Again::Looking } => Effect::FindClient(renewal.account),
        _ => Effect::None,
    };
    *sheet = Sheet::Open(Box::new(Form::new(purpose)));
    effect
}

/// Moves on a form the person is filling in.
fn enter(form: &mut Form, event: Event<'_>) -> Effect {
    match event {
        Event::Turn(way) => {
            if let Purpose::Add(added) = form.purpose
                && added.turns_to(way)
            {
                form.purpose = Purpose::Add(way);
                form.phase = Phase::Entering(None);
            }
        }
        Event::EditServers => {
            if let Some(Servers { imap, smtp }) = form.preset_servers() {
                form.imap = ServerFields::at(&imap);
                form.smtp = ServerFields::at(&smtp);
                form.purpose = Purpose::Add(Offer::OTHER);
                form.phase = Phase::Entering(None);
            }
        }
        Event::ClientKept { account, kept } => {
            if let Purpose::SignInAgain { renewal, through: through @ Again::Looking } = &mut form.purpose
                && renewal.account == account
            {
                *through = match Via::to_give(renewal.service) {
                    [first, ..] if !kept => Again::Given { via: *first, kept },
                    _ => Again::Before,
                };
            }
        }
        Event::PickAgain(picked) => {
            if let Purpose::SignInAgain { renewal, through } = &mut form.purpose
                && picked != through.choice()
                && through.choices(renewal.service).contains(&picked)
            {
                let kept = through.choices(renewal.service).contains(&None);
                *through = picked.map_or(Again::Before, |via| Again::Given { via, kept });
                form.phase = Phase::Entering(None);
            }
        }
        Event::ChoseClient(file) => {
            form.client = ClientFile::Reading(file.clone());
            form.phase = Phase::Entering(None);
            return Effect::ReadClient(file);
        }
        Event::Secure(protocol, security) => {
            form.server_mut(protocol).security = security;
            form.phase = Phase::Entering(None);
        }
        Event::Edited => form.phase = Phase::Entering(None),
        Event::Submitted(read) if form.can_submit() => match read {
            Ok(attempt) => {
                form.phase = match *attempt {
                    Attempt::Password { .. } => Phase::SigningIn,
                    Attempt::Web(_) => Phase::InBrowser(Browser::Opening),
                };
                return Effect::SignIn(attempt);
            }
            Err(said) => form.phase = Phase::Entering(Some(said)),
        },
        _ => {}
    }
    Effect::None
}

#[cfg(test)]
mod tests;
