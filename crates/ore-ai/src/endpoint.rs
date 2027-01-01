//! Where a provider's API is: the address requests go under.

use std::fmt;

/// The address a provider's API is at, requests going under it: `https:`, or plain `http:` only to
/// this computer itself (a model the person runs here, as Ollama or LM Studio serve one), where
/// nothing between Ore and the server can read what goes. Kept without the slashes that end it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint(String);

/// Why what the person wrote is no address Ore sends to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndpointProblem {
    /// Nothing is written.
    Empty,
    /// It isn't a web address: no `https://` or `http://`, no server, or a query or credentials in
    /// it.
    NotAnAddress,
    /// A plain `http:` address to another computer, which anyone along the way could read: the
    /// key and the mail would go in the clear.
    NotSecure,
}

impl Endpoint {
    /// The address `written`, trimmed of the space and slashes around it, when Ore sends to it.
    pub fn parse(written: &str) -> Result<Self, EndpointProblem> {
        let written = written.trim().trim_end_matches('/');
        if written.is_empty() {
            return Err(EndpointProblem::Empty);
        }
        let (secure, rest) = match scheme(written) {
            Some(("https", rest)) => (true, rest),
            Some(("http", rest)) => (false, rest),
            _ => return Err(EndpointProblem::NotAnAddress),
        };
        let authority = rest.split('/').next().unwrap_or_default();
        let host = host(authority).ok_or(EndpointProblem::NotAnAddress)?;
        if rest.contains(['?', '#']) || written.chars().any(char::is_whitespace) {
            return Err(EndpointProblem::NotAnAddress);
        }
        if !secure && !is_loopback(host) {
            return Err(EndpointProblem::NotSecure);
        }
        Ok(Self(written.to_owned()))
    }

    /// The address of `path` under it: `models` under `https://api.openai.com/v1`.
    pub fn join(&self, path: &str) -> String {
        format!("{}/{}", self.0, path.trim_start_matches('/'))
    }

    /// The server it is on: its scheme, host and port, in small letters. Two addresses with the same
    /// one are answered by the same server.
    pub fn server(&self) -> String {
        // The third slash starts the path: the first two end the scheme.
        let end = self.0.match_indices('/').nth(2).map_or(self.0.len(), |(at, _)| at);
        self.0[..end].to_ascii_lowercase()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Display for EndpointProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "Enter the address of the server’s API.",
            Self::NotAnAddress => "That isn’t a web address. It starts with https://, or http:// on this computer.",
            Self::NotSecure => "Plain http:// works only for a server on this computer. Use https:// for any other.",
        })
    }
}

/// The scheme `address` starts with, in small letters, and what follows its `://`.
fn scheme(address: &str) -> Option<(&'static str, &str)> {
    let (scheme, rest) = address.split_once("://")?;
    ["https", "http"].into_iter().find(|known| known.eq_ignore_ascii_case(scheme)).map(|known| (known, rest))
}

/// The server `authority` names, without its port: none when it names none, or carries
/// credentials, which Ore never sends in an address.
fn host(authority: &str) -> Option<&str> {
    if authority.contains('@') {
        return None;
    }
    let host = match authority.strip_prefix('[') {
        // An IPv6 address, in brackets ahead of any port.
        Some(bracketed) => bracketed.split_once(']').map(|(host, _)| host)?,
        None => authority
            .rsplit_once(':')
            .map_or(authority, |(host, port)| if port.chars().all(|c| c.is_ascii_digit()) { host } else { authority }),
    };
    (!host.is_empty()).then_some(host)
}

/// Whether `host` is this computer itself: `localhost`, an address in 127.0.0.0/8, or `::1`.
pub(crate) fn is_loopback(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(address) => address.is_loopback(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests;
