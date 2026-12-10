//! What the person set up for the assistant, kept between launches.

use crate::{Endpoint, EndpointProblem, Provider};

/// What the person set up: the provider Ore asks, and for each provider the model they chose and
/// whether Ore keeps a key for it, and the address of the compatible server. Each provider keeps
/// its own, so switching back finds it as it was. The keys themselves are in the system's
/// credential store, never here.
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
    /// The compatible server's address, as written.
    Endpoint(String),
}

/// What asking a provider takes, but its key: it, the model, and where its API is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    pub provider: Provider,
    pub model: String,
    pub endpoint: Endpoint,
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
            Change::Key(provider, kept) => replace(&mut self.keys[provider.index()], kept),
            Change::Endpoint(endpoint) => replace(&mut self.endpoint, endpoint.trim().to_owned()),
        }
    }

    /// The model chosen for `provider`; empty while none is.
    pub fn model(&self, provider: Provider) -> &str {
        &self.models[provider.index()]
    }

    /// Whether Ore keeps a key for `provider`.
    pub fn has_key(&self, provider: Provider) -> bool {
        self.keys[provider.index()]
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
        Ok(Ready { provider, model: model.to_owned(), endpoint })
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
