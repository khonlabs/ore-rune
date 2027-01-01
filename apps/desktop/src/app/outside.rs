//! What Ore reaches outside its window, handed to it as it starts: where the person's preferences
//! are kept, the accounts' servers and passwords, what signs in to an account being added, with a
//! password or on its service's page, the web, where senders' logos come from, the folders files
//! are saved in, the system's notifications, the app that makes calls, the accent the person
//! chose, the AI providers and their keys, and the system's web views. A run that must leave the
//! person's own alone (the demo, the scenes, tests) keeps its preferences, passwords, keys,
//! notifications and calls in memory, for the run alone, reaches no server but the demo's and no AI
//! provider, draws its logos itself, keeps Ore's own accent and, but for the demo and the scenes, opens
//! no web view.
//!
//! The clients Ore comes with are configuration, not code: `ORE_MICROSOFT_CLIENT_ID`, Ore's own at
//! Microsoft; and `ORE_FOUNDER_CLIENT`, its founder's at Google, sealed so that only their code opens it
//! (`ore_seal`); each as Ore starts, else as it was built. A copy given neither offers neither, and
//! keeps any Outlook account it has here alone. Google takes the person's own client in any copy.

use std::sync::Arc;

use ore_ai::Language;
use ore_keychain::{Keychain, MemoryKeychain, SystemKeychain, Vault};
use ore_net::{Fetch, Http, Web};
use ore_oauth::Client;
use ore_seal::Sealed;
use rune::prefs::Prefs;

use super::accent::{self, AccentSetting};
use super::assistant::Offline;
use super::avatars::{DemoLogos, LogoSource, WebLogos};
use super::notify::{MemoryNotifier, Notifier, SystemNotifier};
use super::phone::{Dialer, MemoryDialer, SystemDialer};
use super::signing_in::{Browser, Network, Nowhere, OnWeb, SignIn};
use super::sync::{Providers, Servers, WorkerTimer};
use super::updates::data_dir;
use super::web_pages::{self, Views};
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
    pub(crate) dialer: Arc<dyn Dialer>,
    /// Where the accent the person chose is asked; none where the system isn't.
    pub(crate) accent: Option<Arc<dyn AccentSetting>>,
    /// What reaches web services: the AI providers, and the lists a person leaves.
    pub(crate) http: Arc<dyn Http>,
    /// Where the keys to the AI providers are kept.
    pub(crate) ai_keys: Arc<dyn Vault>,
    /// The language the system reads in, of those the assistant knows.
    pub(crate) system_language: Option<Language>,
    /// What opens the pages the person has a web view show; none where the system has nothing to.
    pub(crate) web_views: Option<Box<dyn Views>>,
}

impl Outside {
    /// The person's own preferences, their accounts' servers, Google's and Microsoft's APIs among
    /// them, through `web`, their system's credential store, where Ore keeps what signs its
    /// accounts in under its app id, the servers of accounts being added, over the network, and the
    /// services' pages in the person's browser, logos from `web`, the system's notifications, its
    /// app for calls and its accent, the AI providers through `web`, their keys in the credential
    /// store under an id of their own, and the system's web views, which keep what they run on beside
    /// the person's mail. None is reached before it is needed.
    pub(crate) fn own(web: Arc<Web>, folders: Option<Folders>) -> Self {
        let keychain: Arc<dyn Keychain> = Arc::new(SystemKeychain::new(format!("{APP_ID}.accounts")));
        let clients = Clients::configured();
        Self {
            prefs: Prefs::open(APP_ID),
            servers: Box::new(Providers::reaching(keychain.clone(), clients.microsoft.clone(), web.clone())),
            sign_in: Arc::new(Network),
            on_web: Arc::new(Browser::new(clients, keychain.clone(), web.clone(), Arc::new(WorkerTimer::start()))),
            keychain,
            logos: Arc::new(WebLogos::new(web.clone())),
            web: web.clone(),
            folders,
            notifier: Arc::new(SystemNotifier),
            dialer: Arc::new(SystemDialer),
            accent: accent::system(),
            http: web,
            ai_keys: Arc::new(SystemKeychain::new(format!("{APP_ID}.ai"))),
            system_language: rune::system_languages().iter().find_map(|locale| Language::of_locale(locale)),
            web_views: web_pages::system(data_dir().map(|dir| dir.join("web-views"))),
        }
    }

    /// Preferences, passwords, keys, notifications and calls that last as long as the run, the
    /// demo's servers alone, no server or service to sign in to and no AI provider, the demo
    /// companies' logos, Ore's own accent, no language of the system's and no web views: the same
    /// on every machine.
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
            dialer: Arc::new(MemoryDialer::default()),
            accent: None,
            http: Arc::new(Offline),
            ai_keys: Arc::new(MemoryKeychain::new()),
            system_language: None,
            web_views: None,
        }
    }
}

/// The clients this copy of Ore came with at the services people sign in to; none it wasn't given.
#[derive(Clone, Debug, Default)]
pub(crate) struct Clients {
    /// Ore's own at Microsoft.
    pub(crate) microsoft: Option<Client>,
    /// Its founder's at Google: the file Google gave for it, which the founder's code opens.
    pub(crate) founder: Option<Sealed>,
}

impl Clients {
    /// As this copy was configured: see the module's description. A founder's client that reads as
    /// none sealed opens with no code, so it is as good as not given.
    fn configured() -> Self {
        let microsoft = configured("ORE_MICROSOFT_CLIENT_ID", option_env!("ORE_MICROSOFT_CLIENT_ID"));
        let founder = configured("ORE_FOUNDER_CLIENT", option_env!("ORE_FOUNDER_CLIENT"));
        Self {
            microsoft: microsoft.map(ore_sync::graph::client),
            founder: founder.and_then(|sealed| sealed.parse().ok()),
        }
    }
}

/// The value of the environment variable `name` as Ore starts, else as it was `built`; none when
/// neither has one.
fn configured(name: &str, built: Option<&str>) -> Option<String> {
    let started = rune::env::var(name);
    started.or_else(|| built.map(str::to_owned)).map(|value| value.trim().to_owned()).filter(|value| !value.is_empty())
}
