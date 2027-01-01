//! Telling a request that was never asked from one whose answer never came. The two are the same to
//! look at, a connection that failed, but not to whoever asked: what was never asked is asked again
//! as if for the first time, where what may have arrived, a message sent say, isn't.
//!
//! So what fails is told by when it failed, not by its kind. Finding the server ([`Finding`]) and
//! connecting to it, its certificate checked ([`Connecting`]), all come before any of a request
//! goes. And a connection that breaks while a request still goes ([`lasting`]) leaves the server
//! with a part of it, which says itself that it isn't the whole: no server does anything with that.
//! What fails so is marked ([`NotAsked`]).

use std::fmt;

use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{
    ConnectProxyConnector, ConnectionDetails, Connector, NextTimeout, RustlsConnector, TcpConnector, Transport,
};
use ureq::{Agent, Error};

use lasting::{Going, Lasting};
use listening::Listening;

mod lasting;
mod listening;

/// The agent `config` describes, which marks what fails before a request went whole, and hears a
/// server that answers before then.
pub(crate) fn agent(config: Config) -> Agent {
    Agent::with_parts(config, Connecting::default(), Finding(DefaultResolver::default()))
}

/// Why a server wasn't asked: nothing of the request went, or not the whole of it.
#[derive(Debug)]
pub(crate) struct NotAsked(String);

impl NotAsked {
    fn mark(error: &Error) -> Error {
        Self::because(crate::why(error))
    }

    fn because(why: String) -> Error {
        Error::Other(Box::new(Self(why)))
    }
}

impl fmt::Display for NotAsked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NotAsked {}

/// Finds servers by their names, as ureq does.
#[derive(Debug)]
struct Finding(DefaultResolver);

impl Resolver for Finding {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, Error> {
        self.0.resolve(uri, config, timeout).map_err(|error| NotAsked::mark(&error))
    }
}

/// Connects to servers as ureq does by itself, through a proxy where there is one and over TLS where
/// the address asks for it, on connections that hear what a server says before it has a request
/// whole ([`Lasting`] under TLS, [`Listening`] over it).
#[derive(Debug, Default)]
struct Connecting {
    proxy: ConnectProxyConnector,
    direct: TcpConnector,
    tls: RustlsConnector,
}

impl Connecting {
    fn reach(&self, details: &ConnectionDetails<'_>) -> Result<Option<Box<dyn Transport>>, Error> {
        let proxied = Connector::<()>::connect(&self.proxy, details, None)?;
        let Some(way) = self.direct.connect(details, proxied)? else { return Ok(None) };
        let request = Going::default();
        let way = self.tls.connect(&as_the_agents(details), Some(Lasting::new(way, request.clone())))?;
        Ok(way.map(|way| Listening::new(way, request).boxed()))
    }
}

/// `details`, as of a request with no settings of its own. What one does set, how long its server may keep
/// quiet, is nothing of TLS's: every connection is made private as the agent has it, from what is made
/// ready once. For a request's own settings ureq makes it anew each time, the system's certificates read
/// again and the last session with the server, which the next could go on from, forgotten.
fn as_the_agents<'a>(details: &ConnectionDetails<'a>) -> ConnectionDetails<'a> {
    ConnectionDetails {
        uri: details.uri,
        addrs: details.addrs.clone(),
        config: details.config,
        request_level: false,
        resolver: details.resolver,
        now: details.now,
        timeout: details.timeout,
        current_time: details.current_time.clone(),
        run_connector: details.run_connector.clone(),
        register_shutdown: details.register_shutdown.clone(),
    }
}

impl Connector for Connecting {
    type Out = Box<dyn Transport>;

    fn connect(&self, details: &ConnectionDetails<'_>, _: Option<()>) -> Result<Option<Self::Out>, Error> {
        self.reach(details).map_err(|error| NotAsked::mark(&error))
    }
}

#[cfg(test)]
mod tests;
