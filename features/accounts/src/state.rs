//! The sheet that adds an account or renews its password, as one state machine: closed, or open on
//! a form the person fills in, which waits while Ore signs in with what they entered. [`step`]
//! moves it on and returns what the host is to do.

use ore_core::adding::{self, Entered, EnteredServer, Field, Kind, Problem, Trial};
use ore_core::{Account, AccountId, MailStore, Protocol, Secret, Security};
use rune::TextEdit;

/// The sheet, and where an edit lands that arrives once it has closed.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    state: State,
    nowhere: TextEdit,
}

/// Where the sheet stands.
#[derive(Clone, Debug, Default)]
pub enum State {
    #[default]
    Closed,
    Open(Box<Form>),
}

impl Sheet {
    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn is_open(&self) -> bool {
        matches!(self.state, State::Open(_))
    }

    /// The form open, if the sheet is.
    pub fn form(&self) -> Option<&Form> {
        match &self.state {
            State::Open(form) => Some(form),
            State::Closed => None,
        }
    }

    /// The account whose password the sheet asks for, while it does.
    pub fn renewing(&self) -> Option<AccountId> {
        match self.form()?.purpose {
            Purpose::Renew { account, .. } => Some(account),
            Purpose::Add(_) => None,
        }
    }

    /// The open form's `field`, for its edits to land in; one nothing reads once the sheet closed.
    pub fn field_mut(&mut self, field: Field) -> &mut TextEdit {
        match &mut self.state {
            State::Open(form) => form.field_mut(field),
            State::Closed => {
                self.nowhere = TextEdit::default();
                &mut self.nowhere
            }
        }
    }
}

/// What the sheet is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Adding an account of this kind.
    Add(Kind),
    /// Giving `account` its password again: what signing in tries is known from it.
    Renew { account: AccountId, trial: Box<Trial> },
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
}

/// Why the last try didn't work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// A field to put right, before any server was asked.
    Field(Problem),
    /// What signing in came to, in a sentence or two.
    Servers(String),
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
            phase: Phase::Entering(None),
        }
    }

    pub fn purpose(&self) -> &Purpose {
        &self.purpose
    }

    /// The kind of account it adds or renews.
    pub fn kind(&self) -> Kind {
        match &self.purpose {
            Purpose::Add(kind) => *kind,
            Purpose::Renew { trial, .. } => trial.kind,
        }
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
    pub fn servers_said(&self) -> Option<&str> {
        match &self.phase {
            Phase::Entering(Some(Said::Servers(why))) => Some(why),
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

    /// Whether Ore can try what was entered: it waits for the person, and every field a sign-in
    /// can't do without has something in it. What they hold is read once the person tries.
    pub fn can_submit(&self) -> bool {
        if self.phase == Phase::SigningIn || self.kind().password(&self.password.text).is_empty() {
            return false;
        }
        let filled = |edit: &TextEdit| !edit.text.trim().is_empty();
        match &self.purpose {
            Purpose::Renew { .. } => true,
            Purpose::Add(Kind::Icloud) => self.email.text.contains('@'),
            Purpose::Add(Kind::Imap) => {
                self.email.text.contains('@') && filled(&self.imap.host) && filled(&self.smtp.host)
            }
        }
    }

    /// What signing in with what the person entered tries, or the field to put right. `store`
    /// holds the accounts Ore has, which a new one mustn't repeat.
    pub fn read(&self, store: &MailStore) -> Result<Attempt, Problem> {
        match &self.purpose {
            Purpose::Add(kind) => {
                let entered = Entered {
                    kind: *kind,
                    name: self.name.text.clone(),
                    email: self.email.text.clone(),
                    password: Secret::new(self.password.text.as_str()),
                    imap: self.imap.entered(),
                    smtp: self.smtp.entered(),
                };
                let trial = adding::read(&entered, store)?;
                let password = adding::password(*kind, entered.password.expose())?;
                Ok(Attempt { trial, password, renewing: None })
            }
            Purpose::Renew { account, trial } => {
                let password = adding::password(trial.kind, &self.password.text)?;
                Ok(Attempt { trial: (**trial).clone(), password, renewing: Some(*account) })
            }
        }
    }
}

/// A sign-in for the host to run: what it tries, with the password the person gave, and the
/// account whose password it renews (none for an account to add).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub trial: Trial,
    pub password: Secret,
    pub renewing: Option<AccountId>,
}

/// What happens to the sheet.
#[derive(Clone, Debug)]
pub enum Event<'a> {
    /// Add Account: the sheet opens on the form for `kind`.
    Add(Kind),
    /// Update Password: the sheet opens on `account`'s password.
    Renew(&'a Account),
    /// Another kind of account was picked, while one is added.
    Pick(Kind),
    /// Another way of making a server's connections private was picked.
    Secure(Protocol, Security),
    /// The person changed what a field holds.
    Edited,
    /// Sign In or Save, or Return in a field: what the fields read as ([`Form::read`]).
    Submitted(Result<Box<Attempt>, Problem>),
    /// Cancel, Escape, or the close button.
    Cancel,
    /// The sign-in under way ended: its servers took it, or what to tell the person.
    SignedIn(Result<(), String>),
}

/// What a step asks of the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Nothing more.
    None,
    /// Sign in as `attempt` says, and answer with [`Event::SignedIn`].
    SignIn(Box<Attempt>),
    /// Stop waiting for the sign-in under way: what it comes to changes nothing on the sheet.
    StopSigningIn,
}

/// Moves the sheet on by `event`.
pub fn step(sheet: &mut Sheet, event: Event<'_>) -> Effect {
    let state = &mut sheet.state;
    match (&mut *state, event) {
        (State::Closed, Event::Add(kind)) => open(state, Purpose::Add(kind)),
        (State::Closed, Event::Renew(account)) => match Trial::renewing(account) {
            Some(trial) => open(state, Purpose::Renew { account: account.id, trial: Box::new(trial) }),
            None => Effect::None,
        },
        (State::Open(form), Event::Cancel) => {
            let signing_in = form.phase == Phase::SigningIn;
            *state = State::Closed;
            if signing_in { Effect::StopSigningIn } else { Effect::None }
        }
        (State::Open(form), Event::SignedIn(signed_in)) if form.phase == Phase::SigningIn => {
            match signed_in {
                Ok(()) => *state = State::Closed,
                Err(why) => form.phase = Phase::Entering(Some(Said::Servers(why))),
            }
            Effect::None
        }
        (State::Open(form), event) if matches!(form.phase, Phase::Entering(_)) => enter(form, event),
        _ => Effect::None,
    }
}

fn open(state: &mut State, purpose: Purpose) -> Effect {
    *state = State::Open(Box::new(Form::new(purpose)));
    Effect::None
}

/// Moves on a form the person is filling in.
fn enter(form: &mut Form, event: Event<'_>) -> Effect {
    match event {
        Event::Pick(kind) if matches!(form.purpose, Purpose::Add(_)) => {
            form.purpose = Purpose::Add(kind);
            form.phase = Phase::Entering(None);
        }
        Event::Secure(protocol, security) => {
            form.server_mut(protocol).security = security;
            form.phase = Phase::Entering(None);
        }
        Event::Edited => form.phase = Phase::Entering(None),
        Event::Submitted(read) if form.can_submit() => match read {
            Ok(attempt) => {
                form.phase = Phase::SigningIn;
                return Effect::SignIn(attempt);
            }
            Err(problem) => form.phase = Phase::Entering(Some(Said::Field(problem))),
        },
        _ => {}
    }
    Effect::None
}

#[cfg(test)]
mod tests;
