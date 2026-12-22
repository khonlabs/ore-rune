//! Telling a request that never left this computer from one whose answer never came. The two are
//! the same to look at, a connection that failed, but not to whoever asked: what never left is
//! asked again as if for the first time, where what may have arrived, a message sent say, isn't.
//!
//! So what fails is told by when it failed, not by its kind: finding the server ([`Finding`]) and
//! connecting to it, its certificate checked ([`Connecting`]), all come before any of a request
//! goes, and what fails in them is marked so ([`NotReached`]).

use std::fmt;

use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{ConnectionDetails, Connector, DefaultConnector, NextTimeout};
use ureq::{Agent, Error};

/// The agent `config` describes, which marks what fails before a request goes.
pub(crate) fn agent(config: Config) -> Agent {
    Agent::with_parts(config, Connecting(DefaultConnector::new()), Finding(DefaultResolver::default()))
}

/// Why a server wasn't reached: nothing of the request went.
#[derive(Debug)]
pub(crate) struct NotReached(Error);

impl NotReached {
    fn mark(error: Error) -> Error {
        Error::Other(Box::new(Self(error)))
    }
}

impl fmt::Display for NotReached {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for NotReached {}

/// Finds servers by their names, as ureq does.
#[derive(Debug)]
struct Finding(DefaultResolver);

impl Resolver for Finding {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, Error> {
        self.0.resolve(uri, config, timeout).map_err(NotReached::mark)
    }
}

/// Connects to servers as ureq does, over TLS where the address asks for it.
#[derive(Debug)]
struct Connecting(DefaultConnector);

impl Connector for Connecting {
    type Out = <DefaultConnector as Connector>::Out;

    fn connect(&self, details: &ConnectionDetails<'_>, chained: Option<()>) -> Result<Option<Self::Out>, Error> {
        self.0.connect(details, chained).map_err(NotReached::mark)
    }
}

#[cfg(test)]
mod tests;
