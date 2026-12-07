//! Forms and queries (`application/x-www-form-urlencoded`), as sign-in servers read and write them.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

/// Everything but RFC 3986's unreserved characters is escaped, so the `+`, `/` and `=` that tokens
/// are made of arrive as they left.
const ESCAPED: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

/// `pairs` written out: `[("a", "1"), ("b", "x y")]` → `a=1&b=x%20y`.
pub(crate) fn encode(pairs: &[(&str, &str)]) -> String {
    let escape = |text| utf8_percent_encode(text, ESCAPED);
    pairs.iter().map(|(name, value)| format!("{}={}", escape(name), escape(value))).collect::<Vec<_>>().join("&")
}

/// The pairs `query` is written of: `a=1&b=x+y` → `[("a", "1"), ("b", "x y")]`.
pub(crate) fn decode(query: &str) -> Vec<(String, String)> {
    let unescape = |text: &str| percent_decode_str(&text.replace('+', " ")).decode_utf8_lossy().into_owned();
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (unescape(name), unescape(value))
        })
        .collect()
}

#[cfg(test)]
mod tests;
