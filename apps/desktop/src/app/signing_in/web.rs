//! Signing in on a service's page, in the person's browser: Ore opens the way back to it on this
//! computer, the browser opens the page, and the service sends the browser back with a code Ore
//! trades for what keeps them signed in, and learns who signed in.

use std::sync::Arc;
use std::time::Duration;

use ore_core::adding::{Service, WebSignIn};
use ore_core::{Secret, ServerError};
use ore_net::Http;
use ore_oauth::{Granted, Identity, Purpose, SignIn, SignedIn};
use ore_sync::{Timer, graph};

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
    /// Whether people can sign in on `service`'s page.
    fn offers(&self, service: Service) -> bool;

    /// Signs someone in as `web` says, on its service's page: hands `ready` the page, then waits for
    /// them to come back from it. Who signed in, as the service says, and what keeps them signed in;
    /// or what to tell the person.
    fn sign_in(&self, web: &WebSignIn, ready: &mut dyn FnMut(Page)) -> Result<SignedIn, String>;
}

/// The services' own pages, in the person's browser, with the clients this copy of Ore is at them.
pub(crate) struct Browser {
    clients: Clients,
    /// Where codes are traded for tokens, and services asked who signed in.
    http: Arc<dyn Http>,
    /// What a sign-in waits by, on its worker, before it asks a service again.
    timer: Arc<dyn Timer>,
}

impl Browser {
    pub(crate) fn new(clients: Clients, http: Arc<dyn Http>, timer: Arc<dyn Timer>) -> Self {
        Self { clients, http, timer }
    }
}

impl OnWeb for Browser {
    fn offers(&self, service: Service) -> bool {
        self.clients.of(service).is_some()
    }

    fn sign_in(&self, web: &WebSignIn, ready: &mut dyn FnMut(Page)) -> Result<SignedIn, String> {
        let service = web.service();
        let Some(client) = self.clients.of(service) else {
            return Err(format!("This copy of Ore wasn’t given a way to sign in to {}.", service.name()));
        };
        let purpose = match web {
            WebSignIn::Add(_) => Purpose::Add,
            WebSignIn::Renew(renewal) => Purpose::Renew(&renewal.email),
        };
        let sign_in = SignIn::begin(client.clone(), purpose).map_err(|err| err.to_string())?;
        let stopper = sign_in.stopper();
        ready(Page { address: sign_in.page().to_owned(), stop: Arc::new(move || stopper.stop()) });
        let granted = sign_in.finish(&*self.http).map_err(|err| err.to_string())?;
        signed_in(service, &*self.http, &*self.timer, granted)
    }
}

/// What the sign-in `granted` comes to: whoever signed in, as `service` says. Google's ID token
/// says it; Microsoft's names a work account by its sign-in name, which needn't be its mail
/// address, so Graph is asked through `http`, waiting by `timer` when it can't say yet.
fn signed_in(service: Service, http: &dyn Http, timer: &dyn Timer, granted: Granted) -> Result<SignedIn, String> {
    let identity = match service {
        Service::Google => granted.identity.clone(),
        Service::Microsoft => who(http, timer, &granted.access).map_err(|err| err.to_string())?,
    };
    granted.signed_in(identity).map_err(|err| err.to_string())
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
    fn offers(&self, _: Service) -> bool {
        true
    }

    fn sign_in(&self, web: &WebSignIn, _: &mut dyn FnMut(Page)) -> Result<SignedIn, String> {
        let service = web.service().name();
        Err(format!("This run of Ore doesn’t reach {service}: its accounts last as long as it does."))
    }
}

#[cfg(test)]
mod tests;
