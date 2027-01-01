//! What the person set up for the assistant, kept between launches.

use std::collections::BTreeMap;

use crate::{Endpoint, EndpointProblem, Language, Provider};

/// What the person set up: the provider Ore asks, and for each provider the model they chose and
/// whether Ore keeps a key for it, and the address of the compatible server. Each provider keeps
/// its own, so switching back finds it as it was. The keys themselves are in the system's
/// credential store, never here. With them, what the assistant knows of the person whichever
/// provider it asks: the language they read in, and how they write from each of their addresses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Setup {
    /// The provider Ore asks; none while the person hasn't chosen one, and Ore offers no assistant.
    pub provider: Option<Provider>,
    /// Each provider's model, by its place in [`Provider::ALL`]: empty until one is chosen.
    models: [String; 4],
    /// Whether Ore kept a key for each provider in the credential store, by the same places.
    keys: [bool; 4],
    /// The compatible server's address, as written.
    pub endpoint: String,
    /// The server the compatible server's key was saved for ([`Endpoint::server`]), which alone it is
    /// ever sent to; empty while there is none.
    key_server: String,
    /// The person's own language: mail is translated into it, and summaries and answers are
    /// written in it. None until they name one, and those follow the mail.
    pub language: Option<Language>,
    /// How the person writes from each of their addresses, by the address in lower case: the
    /// style guide Ore learned from their sent mail, as they left it.
    styles: BTreeMap<String, String>,
}

/// One change to the setup, which [`Setup::apply`] takes in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The provider to ask; none to stop offering the assistant.
    Provider(Option<Provider>),
    /// The model to ask of a provider, as its API names it.
    Model(Provider, String),
    /// Whether Ore keeps a key for a provider: true once the credential store has it, false once
    /// it is forgotten.
    Key(Provider, bool),
    /// The server the compatible server's key was saved for, as [`Endpoint::server`] names it.
    KeyServer(String),
    /// The compatible server's address, as written.
    Endpoint(String),
    /// The person's own language; none to follow the mail.
    Language(Option<Language>),
    /// How the person writes from `address`: their style guide, empty to keep none.
    Style { address: String, guide: String },
}

/// What asking a provider takes: it, the model, where its API is, and whether it goes with the key
/// Ore keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    pub provider: Provider,
    pub model: String,
    pub endpoint: Endpoint,
    /// Whether Ore keeps a key for it ([`Setup::has_key`]): the key itself is read from the
    /// credential store as it is asked.
    pub keyed: bool,
}

/// What Ore offers of the assistant where the person reads and writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    /// Nothing: the person chose no provider.
    Off,
    /// A way to finish setting it up: a provider is chosen, but its key, address or model isn't.
    Unready,
    /// The assistant itself.
    Ready,
}

/// Why a provider can't be asked yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unready {
    /// It answers only with a key, and Ore keeps none for it.
    NoKey,
    /// The compatible server's address isn't one Ore sends to.
    NoEndpoint(EndpointProblem),
    /// No model is chosen.
    NoModel,
}

impl Setup {
    /// Takes in `change`. True when it changed anything.
    pub fn apply(&mut self, change: Change) -> bool {
        match change {
            Change::Provider(provider) => replace(&mut self.provider, provider),
            Change::Model(provider, model) => replace(&mut self.models[provider.index()], model.trim().to_owned()),
            Change::Key(provider, kept) => {
                if provider == Provider::Compatible {
                    self.note_key_server(kept);
                }
                replace(&mut self.keys[provider.index()], kept)
            }
            Change::KeyServer(server) => replace(&mut self.key_server, server),
            Change::Endpoint(endpoint) => replace(&mut self.endpoint, endpoint.trim().to_owned()),
            Change::Language(language) => replace(&mut self.language, language),
            Change::Style { address, guide } => {
                let (address, guide) = (styled(&address), guide.trim().to_owned());
                if guide.is_empty() {
                    self.styles.remove(&address).is_some()
                } else {
                    self.styles.insert(address, guide.clone()).as_ref() != Some(&guide)
                }
            }
        }
    }

    /// How the person writes from `address`, as their style guide says; empty while they keep
    /// none for it.
    pub fn style(&self, address: &str) -> &str {
        self.styles.get(&styled(address)).map_or("", String::as_str)
    }

    /// Every style guide kept, by its address in lower case.
    pub fn styles(&self) -> &BTreeMap<String, String> {
        &self.styles
    }

    /// The model chosen for `provider`; empty while none is.
    pub fn model(&self, provider: Provider) -> &str {
        &self.models[provider.index()]
    }

    /// Whether Ore keeps a key for `provider`, as it is set up: the compatible server's is for the
    /// server it was saved for alone, and there is none for another address.
    pub fn has_key(&self, provider: Provider) -> bool {
        self.keys[provider.index()] && (provider != Provider::Compatible || self.server() == self.key_server)
    }

    /// The server the compatible server's key was saved for, as [`Endpoint::server`] names it; empty
    /// while there is no key.
    pub fn key_server(&self) -> &str {
        &self.key_server
    }

    /// What changes once a key the person gives now for `provider` is kept: that there is one, and
    /// first, for the compatible server's, which server it is for.
    pub fn keeping_key(&self, provider: Provider) -> Vec<Change> {
        let server = (provider == Provider::Compatible).then(|| Change::KeyServer(self.server()));
        server.into_iter().chain([Change::Key(provider, true)]).collect()
    }

    /// The server the compatible server's address is on; empty while it is no address.
    fn server(&self) -> String {
        self.endpoint(Provider::Compatible).map(|endpoint| endpoint.server()).unwrap_or_default()
    }

    /// Forgets which server the compatible server's key was for with the key itself. A key kept with
    /// none named, as an earlier Ore kept it, is for the address kept beside it.
    fn note_key_server(&mut self, kept: bool) {
        if !kept {
            self.key_server.clear();
        } else if self.key_server.is_empty() {
            self.key_server = self.server();
        }
    }

    /// Where `provider`'s API is: its own, or the compatible server's address.
    pub fn endpoint(&self, provider: Provider) -> Result<Endpoint, EndpointProblem> {
        match provider.base() {
            Some(base) => Endpoint::parse(base),
            None => Endpoint::parse(&self.endpoint),
        }
    }

    /// Whether `provider` can be listing its models: it has the key it needs, and its address.
    pub fn reachable(&self, provider: Provider) -> Result<Endpoint, Unready> {
        if provider.needs_key() && !self.has_key(provider) {
            return Err(Unready::NoKey);
        }
        self.endpoint(provider).map_err(Unready::NoEndpoint)
    }

    /// What asking `provider` takes, or why it can't be asked yet.
    pub fn readiness(&self, provider: Provider) -> Result<Ready, Unready> {
        let endpoint = self.reachable(provider)?;
        let model = self.model(provider);
        if model.is_empty() {
            return Err(Unready::NoModel);
        }
        Ok(Ready { provider, model: model.to_owned(), endpoint, keyed: self.has_key(provider) })
    }

    /// What Ore offers of the assistant, as it is set up.
    pub fn offer(&self) -> Offer {
        match self.provider {
            None => Offer::Off,
            Some(provider) if self.readiness(provider).is_ok() => Offer::Ready,
            Some(_) => Offer::Unready,
        }
    }

    /// What asking the provider chosen takes; none while there is none, or it isn't ready, and Ore
    /// offers no assistant.
    pub fn ready(&self) -> Option<Ready> {
        self.readiness(self.provider?).ok()
    }
}

/// The name `address`'s style is kept under: the address itself, whatever its case.
fn styled(address: &str) -> String {
    address.trim().to_lowercase()
}

/// Puts `value` in `slot`. True when it differed.
fn replace<T: PartialEq>(slot: &mut T, value: T) -> bool {
    if *slot == value {
        return false;
    }
    *slot = value;
    true
}

#[cfg(test)]
mod tests;
