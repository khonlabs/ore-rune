//! Signing in on a service's page, in the person's browser: Ore opens the way back to it on this
//! computer, the browser opens the page, and the service sends the browser back with a code Ore
//! trades for what keeps them signed in, and learns who signed in.

use std::sync::Arc;

use ore_core::adding::{Service, WebSignIn};
use ore_net::Http;
use ore_oauth::{Granted, Purpose, SignIn, SignedIn};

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
}

impl Browser {
    pub(crate) fn new(clients: Clients, http: Arc<dyn Http>) -> Self {
        Self { clients, http }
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
        signed_in(service, &*self.http, granted)
    }
}

/// What the sign-in `granted` comes to: whoever signed in, as `service` says. Google's ID token
/// says it; Microsoft's names a work account by its sign-in name, which needn't be its mail
/// address, so Graph is asked through `http`.
fn signed_in(service: Service, http: &dyn Http, granted: Granted) -> Result<SignedIn, String> {
    let identity = match service {
        Service::Google => granted.identity.clone(),
        Service::Microsoft => ore_sync::graph::who(http, &granted.access).map_err(|err| err.to_string())?,
    };
    granted.signed_in(identity).map_err(|err| err.to_string())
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
