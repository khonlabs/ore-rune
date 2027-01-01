//! Signing in on a service's page, in the person's browser: Ore opens the way back to it on this
//! computer, the browser opens the page, and the service sends the browser back with a code Ore
//! trades for what keeps them signed in, and learns who signed in. The page lets Ore in through one
//! client or another ([`Through`]): at Microsoft Ore's own, at Google one the person gave, or the one
//! the account signed in through before.

use std::sync::Arc;
use std::time::Duration;

use ore_core::adding::{Access, Failure, GoogleClient, Remedy, Renewal, Service, Via, WebSignIn};
use ore_core::{Directory, Provider, Secret, ServerError};
use ore_keychain::Keychain;
use ore_net::Http;
use ore_oauth::{Client, Granted, Identity, Purpose, SignIn, SignedIn};
use ore_sync::google::{self, ShutOut};
use ore_sync::{Timer, gmail, graph};

use super::Nowhere;
use crate::app::outside::Clients;

/// The page a sign-in waits on: its address, for the person's browser to open, and what stops the
/// sign-in waiting for them.
pub(crate) struct Page {
    pub(crate) address: String,
    pub(crate) stop: Stop,
}

/// Stops a sign-in waiting for the person; once is enough, and more do nothing. It reaches the way
/// back to Ore on this computer, so it is run off the window's thread.
pub(crate) type Stop = Arc<dyn Fn() + Send + Sync>;

/// What signs people in on a service's page.
pub(crate) trait OnWeb: Send + Sync {
    /// Whether people can sign in `via` its service's page.
    fn offers(&self, via: Via) -> bool;

    /// Signs someone in as `web` says, on its service's page: hands `ready` the page, then waits for
    /// them to come back from it. Who signed in, as the service says, and what keeps them signed in;
    /// or what to tell the person.
    fn sign_in(&self, web: &WebSignIn, ready: &mut dyn FnMut(Page)) -> Result<Entered, Failure>;
}

/// Someone signed in on a service's page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entered {
    /// The provider of the account they signed in to.
    pub(crate) provider: Provider,
    pub(crate) email: String,
    /// Their name there, when the service gave one.
    pub(crate) name: Option<String>,
    /// What keeps the account signed in, as Ore keeps it.
    pub(crate) keep: Secret,
}

/// The client a page lets Ore in through.
enum Through {
    Microsoft(Client),
    Google(GoogleClient),
}

impl Through {
    /// What the service knows it as.
    fn client(&self) -> Client {
        match self {
            Self::Microsoft(client) => client.clone(),
            Self::Google(registered) => google::client(registered),
        }
    }
}

/// The services' own pages, in the person's browser.
pub(crate) struct Browser {
    clients: Clients,
    /// Where the client an account signed in through before is kept with it.
    keychain: Arc<dyn Keychain>,
    /// Where codes are traded for tokens, and services asked who signed in.
    http: Arc<dyn Http>,
    /// What a sign-in waits by, on its worker, before it asks a service again.
    timer: Arc<dyn Timer>,
}

impl Browser {
    pub(crate) fn new(
        clients: Clients,
        keychain: Arc<dyn Keychain>,
        http: Arc<dyn Http>,
        timer: Arc<dyn Timer>,
    ) -> Self {
        Self { clients, keychain, http, timer }
    }

    /// The client `web` goes through, or why there is none.
    fn through(&self, web: &WebSignIn) -> Result<Through, String> {
        match web {
            WebSignIn::Add(access) | WebSignIn::Renew(_, Some(access)) => match access {
                Access::Microsoft => self.microsoft(),
                Access::OwnGoogle(registered) => Ok(Through::Google(registered.clone())),
                Access::FounderGoogle(code) => self.founder(code),
            },
            WebSignIn::Renew(renewal, None) => self.before(renewal),
        }
    }

    fn microsoft(&self) -> Result<Through, String> {
        let client = self.clients.microsoft.clone();
        client
            .map(Through::Microsoft)
            .ok_or_else(|| "This copy of Ore wasn’t given a way to sign in to Microsoft.".into())
    }

    /// The founder's client, opened with `code`. That takes a good part of a second, by design.
    fn founder(&self, code: &Secret) -> Result<Through, String> {
        let sealed =
            self.clients.founder.as_ref().ok_or("This copy of Ore came without its founder’s Google client.")?;
        let file = sealed.open(code).ok_or("That isn’t a code Ore knows. Check it with whoever gave it to you.")?;
        google::read_client(file.expose().as_bytes()).map(Through::Google)
    }

    /// The client the account of `renewal` signed in through before.
    fn before(&self, renewal: &Renewal) -> Result<Through, String> {
        match renewal.service {
            Service::Microsoft => self.microsoft(),
            Service::Google => google::kept_client(&*self.keychain, renewal.account)
                .map_err(|error| error.to_string())?
                .map(Through::Google)
                .ok_or_else(|| "Ore no longer has the client this account signed in through. Choose another.".into()),
        }
    }
}

impl OnWeb for Browser {
    fn offers(&self, via: Via) -> bool {
        match via {
            Via::Microsoft => self.clients.microsoft.is_some(),
            Via::OwnGoogle => true,
            Via::FounderGoogle => self.clients.founder.is_some(),
        }
    }

    fn sign_in(&self, web: &WebSignIn, ready: &mut dyn FnMut(Page)) -> Result<Entered, Failure> {
        let through = self.through(web)?;
        let purpose = match web {
            WebSignIn::Add(_) => Purpose::Add,
            WebSignIn::Renew(renewal, _) => Purpose::Renew(&renewal.email),
        };
        let sign_in = SignIn::begin(through.client(), purpose).map_err(|err| err.to_string())?;
        let stopper = sign_in.stopper();
        ready(Page { address: sign_in.page().to_owned(), stop: Arc::new(move || stopper.stop()) });
        let granted = sign_in.finish(&*self.http).map_err(|err| err.to_string())?;
        entered(&through, &*self.http, &*self.timer, granted)
    }
}

/// What the sign-in `granted` comes to: whoever signed in, as the service they signed in `through` says.
/// Google's ID token says it; but a client that isn't Ore's own may not be let at the mail at all, so
/// that is asked before anything is kept. Microsoft's names a work account by its sign-in name, which
/// needn't be its mail address, so Graph is asked, waiting by `timer` when it can't say yet.
fn entered(through: &Through, http: &dyn Http, timer: &dyn Timer, granted: Granted) -> Result<Entered, Failure> {
    let signed_in = |granted: Granted, identity| granted.signed_in(identity).map_err(|err| err.to_string());
    match through {
        Through::Google(registered) => {
            let barred = gmail::shut_out(http, &granted.access);
            let identity = granted.identity.clone();
            let SignedIn { email, name, refresh, .. } = signed_in(granted, identity)?;
            match barred {
                Some(shut_out) => Err(shut_out_of(&email, shut_out, registered)),
                None => {
                    let keep = google::keep(registered, &refresh);
                    Ok(Entered { provider: Provider::Gmail, email, name, keep })
                }
            }
        }
        Through::Microsoft(_) => {
            let identity = who(http, timer, &granted.access).map_err(|err| err.to_string())?;
            let SignedIn { email, name, tenant, refresh } = signed_in(granted, identity)?;
            let provider = Provider::Microsoft(Directory::of_tenant(tenant.as_deref()));
            Ok(Entered { provider, email, name, keep: refresh })
        }
    }
}

/// What to tell the person who signed in as `email` of what shuts Ore out of their mail, and where it is
/// put right, when that is theirs to do.
pub(crate) fn shut_out_of(email: &str, shut_out: ShutOut, registered: &GoogleClient) -> Failure {
    match shut_out {
        ShutOut::Barred => Failure::from(format!(
            "The administrator of {email} doesn’t let this client at its mail. Ask them to trust it in the Google \
             Admin console, by its id: {}.",
            registered.id
        )),
        ShutOut::SwitchedOff => Failure {
            why:
                "You’re signed in, but the Gmail API is off in this client’s Google Cloud project. Turn it on, wait a \
                  minute, then sign in again. For your calendars, turn on the Google Calendar API too."
                    .to_owned(),
            remedy: Some(Remedy {
                does: "Turn On the Gmail API…".to_owned(),
                page: google::gmail_api_page(registered),
            }),
        },
    }
}

/// How long a sign-in waits before it asks again who signed in, each time it couldn't be told for
/// now: long enough in all for a network to come up, and little to someone watching the sheet.
const ASKED_AGAIN_AFTER: [Duration; 4] =
    [Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(4), Duration::from_secs(8)];

/// Who let Ore in with `access`, as Graph says, asked again while it can't say for now. The person
/// has done their part by then, and the code they came back with is good for one trade: given up at
/// the first failure, all they did on the page would be to do again.
fn who(http: &dyn Http, timer: &dyn Timer, access: &Secret) -> Result<Identity, ServerError> {
    for wait in ASKED_AGAIN_AFTER {
        match graph::who(http, access) {
            Err(ServerError::Unavailable(_) | ServerError::RateLimited(_)) => timer.wait(wait),
            said => return said,
        }
    }
    graph::who(http, access)
}

/// No service at all, though each is offered, so the sheet shows what it would: signing in says
/// that this run reaches none.
impl OnWeb for Nowhere {
    fn offers(&self, _: Via) -> bool {
        true
    }

    fn sign_in(&self, web: &WebSignIn, _: &mut dyn FnMut(Page)) -> Result<Entered, Failure> {
        let service = web.service().name();
        Err(format!("This run of Ore doesn’t reach {service}: its accounts last as long as it does.").into())
    }
}

#[cfg(test)]
mod tests;
