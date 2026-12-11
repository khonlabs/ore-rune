//! Accounts the person signs in to on their service's own page, in their browser: Ore never asks
//! for their password, and the service says who signed in.

use crate::address::same_email;
use crate::{Account, AccountId, MailStore, Organization, Provider, single_line};

use super::{Kind, local_part};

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

/// A sign-in on a service's page, and what it is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebSignIn {
    /// Adding the account someone signs in to.
    Add(Service),
    /// Renewing an account Ore has: whoever signs in must sign in to it.
    Renew(Renewal),
}

impl WebSignIn {
    pub fn service(&self) -> Service {
        match self {
            Self::Add(service) => *service,
            Self::Renew(renewal) => renewal.service,
        }
    }

    /// The address the service's page offers first: the account's own, when one is renewed.
    pub fn hint(&self) -> Option<&str> {
        match self {
            Self::Add(_) => None,
            Self::Renew(renewal) => Some(&renewal.email),
        }
    }

    /// Why someone signed in as `email` can't do what the sign-in is for: they signed in to
    /// another account than the one renewed. None when they can.
    pub fn mismatch(&self, email: &str) -> Option<String> {
        match self {
            Self::Add(_) => None,
            Self::Renew(renewal) => renewal.mismatch(email),
        }
    }
}

/// What Add Account offers to add: an account that signs in to its servers with a password, or one
/// that signs in on its service's page. Gmail is offered either way: on Google's page, or with an
/// app password where Ore can't sign in there or the person would rather not ([`Offer::instead`]).
///
/// Gmail comes first, and is the offer Ore starts from ([`Offer::default`]): it is the mail most
/// people add.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Offer {
    Password(Kind),
    Web(Service),
}

impl Offer {
    /// Everything offered, in the order the person is offered it: Gmail, then the others.
    pub const ALL: [Self; 4] = [
        Self::Web(Service::Google),
        Self::Password(Kind::Icloud),
        Self::Web(Service::Microsoft),
        Self::Password(Kind::Imap),
    ];

    /// What the person knows it by: a service's mail, rather than the service.
    pub fn name(self) -> &'static str {
        match self {
            Self::Password(kind) => kind.name(),
            Self::Web(Service::Google) => "Gmail",
            Self::Web(Service::Microsoft) => "Outlook",
        }
    }

    /// The other way to add the same mail, when it has one: Gmail on Google's page, or with an
    /// app password.
    pub fn instead(self) -> Option<Self> {
        match self {
            Self::Web(Service::Google) => Some(Self::Password(Kind::Gmail)),
            Self::Password(Kind::Gmail) => Some(Self::Web(Service::Google)),
            Self::Web(Service::Microsoft) | Self::Password(Kind::Icloud | Kind::Imap) => None,
        }
    }
}

impl Default for Offer {
    /// Gmail, signed in to on Google's page; where Ore can't sign in there, its app password is
    /// the way in ([`Offer::instead`]).
    fn default() -> Self {
        Self::Web(Service::Google)
    }
}

#[cfg(test)]
mod tests;
