//! What Ore reaches outside its window, handed to it as it starts: where the person's preferences
//! are kept, the accounts' servers and passwords, what signs in to an account being added, with a
//! password or on its service's page, the web, where senders' logos come from, the folders files
//! are saved in, and the system's notifications. A run that must leave the person's own alone (the
//! demo, the scenes, tests) keeps its preferences, passwords and notifications in memory, for the
//! run alone, reaches no server but the demo's, and draws its logos itself.
//!
//! The client Ore is at Google is configuration, not code: `ORE_GOOGLE_CLIENT_ID` and, for a client
//! Google gave a secret, `ORE_GOOGLE_CLIENT_SECRET`, as Ore was built or as it starts, the latter
//! first. A copy given none doesn't offer Gmail, and keeps any Gmail account it has here alone.

use std::sync::Arc;

use ore_keychain::{Keychain, MemoryKeychain, SystemKeychain};
use ore_net::{Fetch, Web};
use ore_oauth::Client;
use rune::prefs::Prefs;

use super::avatars::{DemoLogos, LogoSource, WebLogos};
use super::notify::{MemoryNotifier, Notifier, SystemNotifier};
use super::signing_in::{Browser, Network, Nowhere, OnWeb, SignIn};
use super::sync::{Providers, Servers};
use super::{APP_ID, Folders};

pub(crate) struct Outside {
    pub(crate) prefs: Prefs,
    pub(crate) servers: Box<dyn Servers>,
    pub(crate) keychain: Arc<dyn Keychain>,
    pub(crate) sign_in: Arc<dyn SignIn>,
    pub(crate) on_web: Arc<dyn OnWeb>,
    pub(crate) web: Arc<dyn Fetch>,
    pub(crate) logos: Arc<dyn LogoSource>,
    pub(crate) folders: Option<Folders>,
    pub(crate) notifier: Arc<dyn Notifier>,
}

impl Outside {
    /// The person's own preferences, their accounts' servers, Google's API among them, through
    /// `web`, their system's credential store, where Ore keeps what signs its accounts in under its
    /// app id, the servers of accounts being added, over the network, and the services' pages in
    /// the person's browser, logos from `web`, and the system's notifications. None is reached
    /// before it is needed.
    pub(crate) fn own(web: Arc<Web>, folders: Option<Folders>) -> Self {
        let keychain: Arc<dyn Keychain> = Arc::new(SystemKeychain::new(format!("{APP_ID}.accounts")));
        let google = google();
        Self {
            prefs: Prefs::open(APP_ID),
            servers: Box::new(Providers::reaching(keychain.clone(), google.clone(), web.clone())),
            keychain,
            sign_in: Arc::new(Network),
            on_web: Arc::new(Browser::new(google, web.clone())),
            logos: Arc::new(WebLogos::new(web.clone())),
            web,
            folders,
            notifier: Arc::new(SystemNotifier),
        }
    }

    /// Preferences, passwords and notifications that last as long as the run, the demo's servers
    /// alone, no server or service to sign in to, and the demo companies' logos.
    pub(crate) fn memory(web: Arc<dyn Fetch>, folders: Option<Folders>) -> Self {
        Self {
            prefs: Prefs::memory(),
            servers: Box::<Providers>::default(),
            keychain: Arc::new(MemoryKeychain::new()),
            sign_in: Arc::new(Nowhere),
            on_web: Arc::new(Nowhere),
            web,
            logos: Arc::new(DemoLogos),
            folders,
            notifier: Arc::new(MemoryNotifier::new()),
        }
    }
}

/// The client Ore is at Google, as this copy was configured; none when it wasn't.
fn google() -> Option<Client> {
    let id = configured("ORE_GOOGLE_CLIENT_ID", option_env!("ORE_GOOGLE_CLIENT_ID"))?;
    let secret = configured("ORE_GOOGLE_CLIENT_SECRET", option_env!("ORE_GOOGLE_CLIENT_SECRET"));
    Some(ore_sync::gmail::client(id, secret))
}

/// The value of the environment variable `name` as Ore starts, else as it was `built`; none when
/// neither has one.
fn configured(name: &str, built: Option<&str>) -> Option<String> {
    let started = rune::env::var(name);
    started.or_else(|| built.map(str::to_owned)).map(|value| value.trim().to_owned()).filter(|value| !value.is_empty())
}
