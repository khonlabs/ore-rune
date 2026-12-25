//! Web addresses written out in text ("see https://x.example/a."), found as a person reads them:
//! from `http://` or `https://` to the space after, without the sentence's punctuation; and, where text
//! is to be read as links ([`typed_links`]), those that start at `www.`, and mail addresses.

use std::ops::Range;

use super::{Href, LinkSpan};
use crate::address::is_domain;
use crate::filename::is_hidden;
use crate::is_complete_address;

/// The links `text` has written out, in order, each to where whoever wrote it means: web addresses, those
/// without their `http://` that start at `www.` among them, and mail addresses. Linear however the text is
/// crafted.
pub fn typed_links(text: &str) -> Vec<LinkSpan> {
    let mut links = Vec::new();
    let mut from = 0;
    for range in web_addresses(text) {
        links_without_scheme(text, from..range.start, &mut links);
        from = range.end;
        links.extend(Href::parse(&text[range.clone()]).map(|href| LinkSpan { range, href }));
    }
    links_without_scheme(text, from..text.len(), &mut links);
    links
}

/// Adds to `links` those in `within` of `text` that say no scheme.
fn links_without_scheme(text: &str, within: Range<usize>, links: &mut Vec<LinkSpan>) {
    let mut from = within.start;
    for (at, start) in text[within.clone()].match_indices(['@', 'w', 'W']) {
        let at = within.start + at;
        if at < from {
            continue;
        }
        let link = match start {
            "@" => mail_link(text, from..within.end, at),
            _ => www_link(text, at..within.end),
        };
        match link {
            Some(link) => {
                from = link.range.end;
                links.push(link);
            }
            // What comes before it is no part of another's name.
            None if start == "@" => from = at + 1,
            None => {}
        }
    }
}

/// The web address without its scheme that `within` of `text` starts with, if it does: a domain that starts
/// at `www.`, and what follows it as in any other. The domain is one in ASCII: in Thai or Chinese, the
/// letters after it are the words around it, which no space parts from it.
fn www_link(text: &str, within: Range<usize>) -> Option<LinkSpan> {
    let rest = &text[within.clone()];
    let before = text[..within.start].chars().next_back();
    let is_inside = before.is_some_and(|c| in_domain(c) || matches!(c, '_' | '/' | '@'));
    if is_inside || !rest.get(..4)?.eq_ignore_ascii_case("www.") {
        return None;
    }
    let after = rest.trim_start_matches(in_domain);
    let domain = rest[..rest.len() - after.len()].trim_end_matches(['.', '-']);
    if !domain.get(4..)?.contains('.') || !is_domain(domain) || after.starts_with('@') {
        return None;
    }
    let length = match after.starts_with(['/', '?', '#', ':']) {
        true => trimmed_end(&rest[..rest.find(ends_web_address).unwrap_or(rest.len())]),
        false => domain.len(),
    };
    let href = Href::parse(&format!("http://{}", &rest[..length]))?;
    Some(LinkSpan { range: within.start..within.start + length, href })
}

/// Whether `c` may stand in a domain in ASCII, its dots among them.
fn in_domain(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '.')
}

/// The mail address in `within` of `text` whose `@` stands at `at`, if there is one.
fn mail_link(text: &str, within: Range<usize>, at: usize) -> Option<LinkSpan> {
    let in_name = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-/=?^_`{|}~.".contains(c);
    let name = &text[within.start..at];
    let name = &name[name.trim_end_matches(in_name).len()..];
    let before = text[..at - name.len()].chars().next_back();
    // A quote or a mark set around it is no part of it.
    let name = name.trim_start_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_');
    let rest = &text[at + 1..within.end];
    let after = rest.trim_start_matches(in_domain);
    let domain = rest[..rest.len() - after.len()].trim_end_matches(['.', '-']);
    // Letters of another alphabet right beside it are more of the address, which would lead elsewhere
    // without them; those of Thai or Chinese are the words around it.
    let is_cut = |c: char| c == '@' || c.is_lowercase() || c.is_uppercase();
    let top = domain.rsplit('.').next().unwrap_or_default();
    let is_top = top.len() > 1 && (top.starts_with("xn--") || top.bytes().all(|byte| byte.is_ascii_alphabetic()));
    let range = at - name.len()..at + 1 + domain.len();
    let email = &text[range.clone()];
    if !is_top || before.is_some_and(is_cut) || after.starts_with(is_cut) || !is_complete_address(email) {
        return None;
    }
    // What a link gives a meaning of its own goes escaped (RFC 6068 §2).
    let escaped = |c: char| match c {
        '%' | '&' | '=' | '?' | '#' | '/' | '^' | '`' | '{' | '|' | '}' => format!("%{:02X}", u32::from(c)),
        _ => c.to_string(),
    };
    let href = Href::parse(&format!("mailto:{}", email.chars().map(escaped).collect::<String>()))?;
    Some(LinkSpan { range, href })
}

/// Where the web addresses in `text` are, in order, without the punctuation of the sentence
/// around them. Linear however the text is crafted.
pub fn web_addresses(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut from = 0;
    std::iter::from_fn(move || {
        loop {
            let start = from + text[from..].find("http")?;
            let rest = &text[start..];
            let scheme = ["https://", "http://"].into_iter().find(|scheme| rest.starts_with(scheme));
            let Some(scheme) = scheme else {
                from = start + "http".len();
                continue;
            };
            let length = rest.find(ends_web_address).unwrap_or(rest.len());
            let end = start + trimmed_end(&rest[..length]);
            from = start + length.max(scheme.len());
            if end > start + scheme.len() {
                return Some(start..end);
            }
        }
    })
}

/// Whether `c` ends a web address in text: whitespace, `<`, `>`, a quotation mark, the punctuation
/// of Chinese and Japanese, which no space parts from the words it follows, or a mark no one sees,
/// such as the zero-width space Thai parts its words with. A browser writes none of them in an
/// address as they are.
fn ends_web_address(c: char) -> bool {
    c.is_whitespace()
        || is_hidden(c)
        || matches!(c, '<' | '>' | '"' | '“' | '”' | '‘' | '’' | '«' | '»' | '…')
        || matches!(c, '、' | '。' | '〈'..='】' | '〔'..='〛' | '，' | '；' | '：' | '！' | '？' | '（' | '）' | '｡' | '､')
}

/// Where `url` ends without the punctuation of the sentence around it: a trailing `.`, `,`, `;`,
/// `:`, `!`, `?` or `'`, and a closing bracket it didn't open ("(see https://x.example/a)."). Every
/// character trimmed is ASCII. Linear: brackets are counted once, then kept count of.
fn trimmed_end(url: &str) -> usize {
    let bytes = url.as_bytes();
    let (mut parentheses, mut brackets) = (0_isize, 0_isize);
    for &byte in bytes {
        match byte {
            b'(' => parentheses += 1,
            b')' => parentheses -= 1,
            b'[' => brackets += 1,
            b']' => brackets -= 1,
            _ => {}
        }
    }
    let mut end = bytes.len();
    while end > 0 {
        match bytes[end - 1] {
            b'.' | b',' | b';' | b':' | b'!' | b'?' | b'\'' => {}
            // More closed than opened: this one closes a bracket the address didn't open.
            b')' if parentheses < 0 => parentheses += 1,
            b']' if brackets < 0 => brackets += 1,
            _ => return end,
        }
        end -= 1;
    }
    end
}

#[cfg(test)]
mod tests;
