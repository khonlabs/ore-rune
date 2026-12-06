//! What Ore reaches outside its window, handed to it as it starts: where the person's preferences
//! are kept, the accounts' servers and passwords, what signs in to an account being added, the web,
//! where senders' logos come from, the folders files are saved in, and the system's
//! notifications. A run that must leave the person's own alone (the demo, the scenes, tests) keeps
//! its preferences, passwords and notifications in memory, for the run alone, reaches no server
//! but the demo's, and draws its logos itself.

use std::sync::Arc;

use ore_keychain::{Keychain, MemoryKeychain, SystemKeychain};
use ore_net::Fetch;
use rune::prefs::Prefs;

use super::avatars::{DemoLogos, LogoSource, WebLogos};
use super::notify::{MemoryNotifier, Notifier, SystemNotifier};
use super::signing_in::{Network, Nowhere, SignIn};
use super::sync::{Providers, Servers};
use super::{APP_ID, Folders};

pub(crate) struct Outside {
    pub(crate) prefs: Prefs,
    pub(crate) servers: Box<dyn Servers>,
    pub(crate) keychain: Arc<dyn Keychain>,
    pub(crate) sign_in: Arc<dyn SignIn>,
    pub(crate) web: Arc<dyn Fetch>,
    pub(crate) logos: Arc<dyn LogoSource>,
    pub(crate) folders: Option<Folders>,
    pub(crate) notifier: Arc<dyn Notifier>,
}

impl Outside {
    /// The person's own preferences, their accounts' servers, their system's credential store,
    /// where Ore keeps its accounts' passwords under its app id, the servers of accounts being
    /// added, over the network, logos from the web, and the system's notifications. None is
    /// reached before it is needed.
    pub(crate) fn own(web: Arc<dyn Fetch>, folders: Option<Folders>) -> Self {
        let keychain: Arc<dyn Keychain> = Arc::new(SystemKeychain::new(format!("{APP_ID}.accounts")));
        Self {
            prefs: Prefs::open(APP_ID),
            servers: Box::new(Providers::reaching(keychain.clone())),
            keychain,
            sign_in: Arc::new(Network),
            logos: Arc::new(WebLogos::new(web.clone())),
            web,
            folders,
            notifier: Arc::new(SystemNotifier),
        }
    }

    /// Preferences, passwords and notifications that last as long as the run, the demo's servers
    /// alone, no server to sign in to, and the demo companies' logos.
    pub(crate) fn memory(web: Arc<dyn Fetch>, folders: Option<Folders>) -> Self {
        Self {
            prefs: Prefs::memory(),
            servers: Box::<Providers>::default(),
            keychain: Arc::new(MemoryKeychain::new()),
            sign_in: Arc::new(Nowhere),
            web,
            logos: Arc::new(DemoLogos),
            folders,
            notifier: Arc::new(MemoryNotifier::new()),
        }
    }
}
