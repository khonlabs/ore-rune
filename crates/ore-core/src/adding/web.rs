//! Accounts the person signs in to on their service's own page, in their browser: Ore never asks
//! for their password, and the service says who signed in.
//!
//! A service's page lets an app in as a client registered there ([`Via`]). Microsoft's knows Ore as a
//! client of its own. Google holds a client that reads mail to a hundred people, each warned of it,
//! until it passes a security assessment every year, so Ore is none there: the person signs in through
//! a client they made in Google Cloud themselves, or through the one of Ore's founder, for those given
//! its code ([`Access`]). Either is kept with the account, which signs in again through it.

use crate::address::same_email;
use crate::{Account, AccountId, MailStore, Organization, Provider, Secret, single_line};

use super::{Field, Kind, Preset, Problem, local_part};

/// A service whose accounts sign in on its own page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Service {
    /// Gmail and Google Workspace.
    Google,
    /// Outlook.com and Microsoft 365.
    Microsoft,
}

impl Service {
    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Microsoft => "Microsoft",
        }
    }

    /// The service an account of `provider` signs in on; none for one that signs in with a
    /// password, or not at all.
    pub fn of(provider: &Provider) -> Option<Self> {
        match provider {
            Provider::Gmail => Some(Self::Google),
            Provider::Microsoft(_) => Some(Self::Microsoft),
            Provider::Demo | Provider::Icloud(_) | Provider::Imap(_) | Provider::GmailImap(_) => None,
        }
    }
}

/// The account a sign-in on its service's page adds under `id`, of `provider`: who signed in, as
/// the service says, named by the part of their address before the `@` where it gives no name.
/// Gmail files mail in labels.
pub fn signed_in(id: AccountId, provider: Provider, email: &str, name: Option<&str>) -> Account {
    let name = name.map(|name| single_line(name.trim())).filter(|name| !name.is_empty());
    let name = name.unwrap_or_else(|| local_part(email).to_owned());
    let organization = if provider == Provider::Gmail { Organization::Labels } else { Organization::Folders };
    Account::new(id, provider, email, name).with_organization(organization)
}

/// Why the account someone signed in to on a service's page can't be added: Ore has it already,
/// and its mail would come in twice. None when it can.
pub fn already_in(store: &MailStore, email: &str) -> Option<String> {
    let known = store.accounts().iter().any(|account| same_email(&account.email, email));
    known.then(|| format!("{email} is in Ore already."))
}

/// An account Ore has that is to sign in again on its service's page: the sign-in that renews it
/// must be the account's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Renewal {
    pub service: Service,
    pub account: AccountId,
    pub email: String,
}

impl Renewal {
    /// The renewal of `account`, which signs in on its service's page; none for one that signs
    /// in otherwise.
    pub fn of(account: &Account) -> Option<Self> {
        let service = Service::of(&account.provider)?;
        Some(Self { service, account: account.id, email: account.email.clone() })
    }

    /// Why someone signed in as `email` can't renew it: they signed in to another account. None
    /// when they signed in to this one.
    pub fn mismatch(&self, email: &str) -> Option<String> {
        (!same_email(&self.email, email)).then(|| {
            format!(
                "You signed in to {} as {email}. Sign in as {} to keep its mail in step.",
                self.service.name(),
                self.email
            )
        })
    }
}

/// Whose client a service's page lets Ore in as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Via {
    /// Ore's own at Microsoft.
    Microsoft,
    /// One the person made at Google themselves.
    OwnGoogle,
    /// That of Ore's founder at Google, for the people who were given its code.
    FounderGoogle,
}

impl Via {
    /// The service whose page it is.
    pub fn service(self) -> Service {
        match self {
            Self::Microsoft => Service::Microsoft,
            Self::OwnGoogle | Self::FounderGoogle => Service::Google,
        }
    }

    /// What the person may give for an account on `service` to sign in through, the one asked for first
    /// before those they may turn to from it. Microsoft's is the same for all.
    pub fn to_give(service: Service) -> &'static [Self] {
        match service {
            Service::Google => &[Self::OwnGoogle, Self::FounderGoogle],
            Service::Microsoft => &[],
        }
    }
}

/// A client registered at Google as a desktop app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoogleClient {
    pub id: String,
    pub secret: Secret,
    /// The Google Cloud project it is kept in, where its file says.
    pub project: Option<String>,
}

/// What lets Ore in on a service's page, by whose client it is ([`Via`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Access {
    Microsoft,
    /// The person's own client.
    OwnGoogle(GoogleClient),
    /// The code that opens the founder's.
    FounderGoogle(Secret),
}

impl Access {
    pub fn via(&self) -> Via {
        match self {
            Self::Microsoft => Via::Microsoft,
            Self::OwnGoogle(_) => Via::OwnGoogle,
            Self::FounderGoogle(_) => Via::FounderGoogle,
        }
    }
}

/// The code to the founder's client, from what the person typed: without the spaces or line break it
/// was copied with. Or, when that is nothing, the field to fill in.
pub fn founder_code(typed: &str) -> Result<Secret, Problem> {
    match typed.trim() {
        "" => Err(Problem::new(Field::FounderCode, "Enter your invite code.")),
        code => Ok(Secret::new(code)),
    }
}

/// A sign-in on a service's page, what it is for, and the client it goes through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebSignIn {
    /// Adding the account someone signs in to.
    Add(Access),
    /// Renewing an account Ore has: whoever signs in must sign in to it. Through the client it signed
    /// in through before, unless the person gave another.
    Renew(Renewal, Option<Access>),
}

impl WebSignIn {
    pub fn service(&self) -> Service {
        match self {
            Self::Add(access) => access.via().service(),
            Self::Renew(renewal, _) => renewal.service,
        }
    }

    /// Why someone signed in as `email` can't do what the sign-in is for: they signed in to
    /// another account than the one renewed. None when they can.
    pub fn mismatch(&self, email: &str) -> Option<String> {
        match self {
            Self::Add(_) => None,
            Self::Renew(renewal, _) => renewal.mismatch(email),
        }
    }
}

/// Why a sign-in didn't work, as the person is told it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// What happened, in a sentence or two.
    pub why: String,
    /// The page where they put it right, when there is one.
    pub remedy: Option<Remedy>,
}

/// A page where the person puts right what kept a sign-in from working.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remedy {
    /// What they do there, as a link says it: “Turn On the Gmail API…”.
    pub does: String,
    pub page: String,
}

impl From<String> for Failure {
    fn from(why: String) -> Self {
        Self { why, remedy: None }
    }
}

/// A way to add an account: one that signs in to its servers with a password, or one that signs in on
/// its service's page. Gmail is offered either way ([`Offer::ways`]).
///
/// Gmail comes first ([`Offer::default`]): it is the mail most people add.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Offer {
    Password(Kind),
    Web(Via),
}

impl Offer {
    /// The mail most people have, in the order they are offered it, each the way it starts from.
    pub const LEADING: [Self; 3] =
        [Self::Password(Kind::Gmail), Self::Password(Kind::Icloud), Self::Web(Via::Microsoft)];
    /// Mail anywhere else, on servers the person names.
    pub const OTHER: Self = Self::Password(Kind::Imap);

    /// The other providers whose servers Ore knows, in the order the person is offered them.
    pub fn presets() -> impl Iterator<Item = Self> {
        Preset::ALL.into_iter().map(|preset| Self::Password(Kind::Preset(preset)))
    }

    /// What the person knows it by: a service's mail, rather than the service.
    pub fn name(self) -> &'static str {
        match self {
            Self::Password(kind) => kind.name(),
            Self::Web(Via::OwnGoogle | Via::FounderGoogle) => Kind::Gmail.name(),
            Self::Web(Via::Microsoft) => "Outlook",
        }
    }

    /// The ways to add the same mail the person picks among, in order; none where there is one alone.
    /// Gmail has two: with an app password, which takes nothing but the account; and, for an account
    /// Google gives none (a school's or a workplace's) or a person who would rather not, on Google's
    /// page, through a client of their own; or, for the few with its code, the founder's, which they
    /// turn to from there ([`Via::to_give`]).
    pub fn ways(self) -> &'static [Self] {
        match self {
            Self::Password(Kind::Gmail) | Self::Web(Via::OwnGoogle | Via::FounderGoogle) => {
                &[Self::Password(Kind::Gmail), Self::Web(Via::OwnGoogle)]
            }
            Self::Password(_) | Self::Web(Via::Microsoft) => &[],
        }
    }

    /// Whether the person may turn from this way to `other`, which adds the same mail.
    pub fn turns_to(self, other: Self) -> bool {
        self != other && self.name() == other.name()
    }
}

impl Default for Offer {
    /// Gmail, with an app password.
    fn default() -> Self {
        Self::Password(Kind::Gmail)
    }
}

#[cfg(test)]
mod tests;
