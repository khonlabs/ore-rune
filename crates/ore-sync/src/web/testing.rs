//! (Tests only.) What the web APIs in memory read a request's address by.

use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

/// The query of an address, its names and values decoded, in the order written.
#[derive(Default)]
pub(crate) struct Query(Vec<(String, String)>);

impl Query {
    /// `address` without its query, still encoded, and the query, empty for none.
    pub fn split(address: &str) -> (&str, Self) {
        let (path, query) = address.split_once('?').unwrap_or((address, ""));
        let pairs = query.split('&').filter(|pair| !pair.is_empty()).map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(name), decode(value))
        });
        (path, Self(pairs.collect()))
    }

    /// A query that sets `name` to `value` alone.
    pub fn of(name: &str, value: &str) -> Self {
        Self(vec![(name.to_owned(), value.to_owned())])
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    /// Each name with its value, in the order written.
    pub fn pairs(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(name, value)| (name.as_str(), value.as_str()))
    }

    pub fn number(&self, name: &str) -> Option<usize> {
        self.get(name).and_then(|value| value.parse().ok())
    }

    /// The query written again, `name` set to `value`.
    pub fn with(&self, name: &str, value: &str) -> String {
        let pairs = self.0.iter().filter(|(key, _)| key != name).map(|(key, value)| (key.as_str(), value.as_str()));
        let encode = |text: &str| utf8_percent_encode(text, NON_ALPHANUMERIC).to_string();
        let written = pairs.chain([(name, value)]).map(|(key, value)| format!("{}={}", encode(key), encode(value)));
        written.collect::<Vec<_>>().join("&")
    }
}

/// `text`, a name, a value or a segment of a path as an address writes it, decoded.
pub(crate) fn decode(text: &str) -> String {
    percent_decode_str(text).decode_utf8_lossy().into_owned()
}
