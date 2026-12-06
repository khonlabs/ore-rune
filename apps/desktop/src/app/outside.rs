//! What Ore reaches outside its window, handed to it as it starts: where the person's preferences
//! are kept, the accounts' servers and passwords, the web, and the folders files are saved in. A
//! run that must leave the person's own alone (the demo, the scenes, tests) keeps its preferences
//! and passwords in memory, for the run alone.

use std::sync::Arc;

use ore_keychain::{Keychain, MemoryKeychain, SystemKeychain};
use ore_net::Fetch;
use rune::prefs::Prefs;

use super::sync::{Providers, Servers};
use super::{APP_ID, Folders};

pub(crate) struct Outside {
    pub(crate) prefs: Prefs,
    pub(crate) servers: Box<dyn Servers>,
    pub(crate) keychain: Arc<dyn Keychain>,
    pub(crate) web: Arc<dyn Fetch>,
    pub(crate) folders: Option<Folders>,
}

impl Outside {
    /// The person's own preferences, and their system's credential store, where Ore keeps its
    /// accounts' passwords under its app id. Neither is reached before it is needed.
    pub(crate) fn own(web: Arc<dyn Fetch>, folders: Option<Folders>) -> Self {
        Self {
            prefs: Prefs::open(APP_ID),
            servers: Box::<Providers>::default(),
            keychain: Arc::new(SystemKeychain::new(format!("{APP_ID}.accounts"))),
            web,
            folders,
        }
    }

    /// Preferences and passwords that last as long as the run.
    pub(crate) fn memory(web: Arc<dyn Fetch>, folders: Option<Folders>) -> Self {
        Self {
            prefs: Prefs::memory(),
            servers: Box::<Providers>::default(),
            keychain: Arc::new(MemoryKeychain::new()),
            web,
            folders,
        }
    }
}
