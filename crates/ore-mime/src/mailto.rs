//! `mailto:` links (RFC 6068), read into what a composer opens with.
//!
//! A link can come from any web page, document or app, so all it may do is fill in a message the
//! person then reads and sends themselves:
//! - Only `to`, `cc`, `bcc`, `subject` and `body` are read. `attach` and `attachment` are ignored
//!   like every other field: a client that honours them lets a link send a file off the computer.
//! - A line break or other control character in a recipient field drops that whole field, and in
//!   the subject becomes a space, so a link can't start a header of its own
//!   (`?subject=Hi%0D%0ABcc:%20spy@evil.com`). Bcc recipients a link does name show in the
//!   composer's Bcc row before anything is sent.
//! - A recipient is one plain address. What isn't is dropped, not repaired.

use ore_core::{Address, Prefill, is_envelope_path};

use crate::address;
use crate::safety::{breaks_line, single_line};
use crate::transfer::hex_pair;

const SCHEME: &str = "mailto:";

/// What `link` asks the composer to start with, or `None` when it isn't a `mailto:` link.
/// `mailto:` alone is a link to a blank message.
pub fn parse(link: &str) -> Option<Prefill> {
    let link = link.trim();
    let rest =
        link.get(..SCHEME.len()).filter(|scheme| scheme.eq_ignore_ascii_case(SCHEME)).map(|_| &link[SCHEME.len()..])?;
    // A fragment means nothing in a mailto link.
    let rest = rest.split_once('#').map_or(rest, |(rest, _fragment)| rest);
    // `mailto://a@x.com` isn't RFC 6068's form, but pages write it often enough.
    let rest = rest.strip_prefix("//").unwrap_or(rest);
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));

    let mut prefill = Prefill { to: recipients(&decode(path)), ..Prefill::default() };
    let mut subject = None;
    let mut body = None;
    for field in query.split('&') {
        let Some((name, value)) = field.split_once('=') else { continue };
        let value = decode(value);
        match decode(name).trim().to_lowercase().as_str() {
            "to" => prefill.to.extend(recipients(&value)),
            "cc" => prefill.cc.extend(recipients(&value)),
            "bcc" => prefill.bcc.extend(recipients(&value)),
            // A repeated subject or body keeps the first.
            "subject" => {
                subject.get_or_insert_with(|| single_line(&value).trim().to_owned());
            }
            "body" => {
                body.get_or_insert_with(|| cleaned_body(&value));
            }
            // Everything else, `attach` and `in-reply-to` included, is ignored.
            _ => {}
        }
    }
    prefill.subject = subject.unwrap_or_default();
    prefill.body = body.unwrap_or_default();
    Some(prefill)
}

/// Percent-decoded as UTF-8: a `%` without two hex digits after it stays as written, and bytes
/// that aren't UTF-8 become U+FFFD. `+` stays `+`: only HTML forms make it a space, never a link.
fn decode(text: &str) -> String {
    let source = text.as_bytes();
    let mut bytes = Vec::with_capacity(source.len());
    let mut index = 0;
    while index < source.len() {
        if source[index] == b'%'
            && let Some(byte) = source.get(index + 1..index + 3).and_then(hex_pair)
        {
            bytes.push(byte);
            index += 3;
        } else {
            bytes.push(source[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The plain addresses of a recipient field; none when it holds a line break or any other control.
fn recipients(value: &str) -> Vec<Address> {
    let value = value.trim();
    if value.chars().any(breaks_line) {
        return Vec::new();
    }
    address::parse_list(value).into_iter().filter(|address| is_plain_address(&address.email)).collect()
}

/// One bare addr-spec: an envelope path with one `@` and nothing that would let one entry stand
/// for several recipients, or for a comment, quote or group, once the composer reads it again.
fn is_plain_address(email: &str) -> bool {
    is_envelope_path(email)
        && email.bytes().filter(|&b| b == b'@').count() == 1
        && !email.contains([',', ';', ':', '"', '(', ')', '[', ']', '\\'])
}

/// The body with every line break as LF, as the composer holds it (a link writes them `%0D%0A`),
/// and with no control character but the tab.
fn cleaned_body(text: &str) -> String {
    let mut body = String::with_capacity(text.len());
    let mut after_cr = false;
    for c in text.chars() {
        match c {
            // The LF of a CRLF went out with its CR.
            '\n' if after_cr => {}
            '\r' | '\n' | '\u{2028}' | '\u{2029}' => body.push('\n'),
            '\t' => body.push('\t'),
            _ if c.is_control() => {}
            _ => body.push(c),
        }
        after_cr = c == '\r';
    }
    body
}

#[cfg(test)]
mod tests;
