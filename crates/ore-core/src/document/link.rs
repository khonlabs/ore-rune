//! Where a link in a message goes, and what about it could mislead the person who presses it.

use std::ops::Range;

use super::phone;

/// The longest link kept, in bytes: as long as the system will open.
const MAX_LEN: usize = 8192;

/// A link a message may hold: an `http:`, `https:`, `mailto:` or `tel:` address on one line.
/// Anything else a page links to (`javascript:`, `file:`, an app's own scheme) is no link at all.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Href(String);

/// What kind of place a link goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Destination {
    /// A web page (`http:` or `https:`).
    Web,
    /// A message to write (`mailto:`).
    Mail,
    /// A number to call (`tel:`).
    Phone,
}

impl Href {
    /// `raw` as a link, as a browser reads an `href`: surrounding whitespace and control
    /// characters go, tabs and line breaks inside go, spaces inside are escaped (or, grouping a
    /// phone number's digits, go too) and the scheme is lowercased. `None` for any other scheme, a
    /// web address without a host, a phone link to no number ([`phone`]), a control character
    /// left inside, or a link too long to open.
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim_matches(|c: char| c.is_ascii_control() || c == ' ');
        let mut link = String::with_capacity(trimmed.len());
        for c in trimmed.chars() {
            match c {
                '\t' | '\n' | '\r' => {}
                c if c.is_control() || is_line_separator(c) => return None,
                c => link.push(c),
            }
        }
        let colon = link.find(':')?;
        let scheme = link[..colon].to_ascii_lowercase();
        let destination = match scheme.as_str() {
            "http" | "https" => Destination::Web,
            "mailto" => Destination::Mail,
            "tel" => Destination::Phone,
            _ => return None,
        };
        let rest = &link[colon + 1..];
        let rest = match destination {
            Destination::Phone => rest.replace(' ', ""),
            Destination::Web | Destination::Mail => rest.replace(' ', "%20"),
        };
        let href = Self(format!("{scheme}:{rest}"));
        let complete = match destination {
            Destination::Web => href.host_range().is_some_and(|host| !host.is_empty()),
            Destination::Mail => true,
            Destination::Phone => phone::is_dialable(&rest),
        };
        (complete && href.0.len() <= MAX_LEN).then_some(href)
    }

    /// A link that calls `written`, a phone number as text writes it ([`super::phone_numbers`]):
    /// `tel:` and its digits, after a `+` when international.
    pub fn phone(written: &str) -> Option<Self> {
        Self::parse(&format!("tel:{}", phone::dialled(written)))
    }

    /// `raw` as the address of a picture to load: a web address, made `https:` when written as
    /// `http:`, since a picture fetched in the clear can be read and swapped on its way.
    pub fn image(raw: &str) -> Option<Self> {
        let mut href = Self::parse(raw)?;
        if href.destination() != Destination::Web {
            return None;
        }
        if href.0.starts_with("http:") {
            href.0.replace_range(..4, "https");
        }
        Some(href)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn destination(&self) -> Destination {
        if self.0.starts_with("mailto:") {
            Destination::Mail
        } else if self.0.starts_with("tel:") {
            Destination::Phone
        } else {
            Destination::Web
        }
    }

    /// The host a web address goes to, as a browser compares it: lowercased, without the
    /// brackets of an IPv6 address or the dot that can end a name. `None` for a mail or phone
    /// link.
    pub fn host(&self) -> Option<String> {
        let host = &self.0[self.host_range()?];
        let host = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
        Some(host.trim_end_matches('.').to_lowercase())
    }

    /// Where the host sits in the address as written, the part an address bar sets apart from
    /// the rest: after any user name and password, before any port. `None` for a mail or phone
    /// link.
    pub fn host_range(&self) -> Option<Range<usize>> {
        let authority = self.authority_range()?;
        let written = &self.0[authority.clone()];
        let start = authority.start + written.rfind('@').map_or(0, |at| at + 1);
        let host = &self.0[start..authority.end];
        let len = if host.starts_with('[') {
            host.find(']').map_or(host.len(), |end| end + 1)
        } else {
            host.find(':').unwrap_or(host.len())
        };
        Some(start..start + len)
    }

    /// What could mislead about where this link goes, in a fixed order; empty for an ordinary
    /// link. `shown` is how each link to it in the message reads. A mail link only ever starts
    /// a message the person sees before sending, and a phone link a call they see placed, so
    /// neither is ever a risk.
    pub fn risks<'t>(&self, shown: impl IntoIterator<Item = &'t str>) -> Vec<LinkRisk> {
        let Some(authority) = self.authority_range().map(|range| &self.0[range]) else { return Vec::new() };
        let mut risks = Vec::new();
        if let Some((user_info, _)) = authority.rsplit_once('@') {
            let user = user_info.split_once(':').map_or(user_info, |(user, _)| user);
            risks.push(LinkRisk::Credentials(user.to_owned()));
        }
        let host = self.host().unwrap_or_default();
        if is_internationalized(&host) {
            risks.push(LinkRisk::InternationalizedHost);
        }
        if is_ip_address(&host) {
            risks.push(LinkRisk::IpAddress);
        }
        if let Some(text) =
            shown.into_iter().find(|text| shown_host(text).is_some_and(|named| !is_same_site(&named, &host)))
        {
            risks.push(LinkRisk::MismatchedText(text.trim().to_owned()));
        }
        risks
    }

    /// Where a web address names its place, after `//` and up to its path, query or fragment.
    fn authority_range(&self) -> Option<Range<usize>> {
        let after_scheme = self.0.find(':')? + 1;
        let rest = &self.0[after_scheme..];
        if !(rest.starts_with("//") || rest.starts_with("\\\\")) {
            return None;
        }
        let start = after_scheme + 2;
        let end = self.0[start..].find(['/', '?', '#', '\\']).map_or(self.0.len(), |end| start + end);
        Some(start..end)
    }
}

impl std::fmt::Display for Href {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Why a link is shown to the person before it opens. A message has no address bar, so these are
/// the links whose real destination they could take for another; any other link opens at once.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LinkRisk {
    /// A user name or password ahead of the host: `https://bank.example@203.0.113.7/` goes to
    /// 203.0.113.7. The user name, as written.
    Credentials(String),
    /// A host in letters beyond ASCII (or punycode, `xn--…`), which can come from several scripts
    /// and pass for another site's: `xn--pypal-4ve.com` reads as “pаypal.com”.
    InternationalizedHost,
    /// A bare IPv4 or IPv6 address in place of a site's name.
    IpAddress,
    /// The link reads as a web address on another site than the one it opens: the text as shown.
    MismatchedText(String),
}

impl std::fmt::Display for LinkRisk {
    /// Why the link deserves a second look, in a sentence: where it really goes is shown under it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Credentials(user) => write!(f, "“{user}” is only a user name here, not where the link goes."),
            Self::InternationalizedHost => f.write_str("Its site's name has letters that can pass for another's."),
            Self::IpAddress => f.write_str("It goes to a bare network address rather than a named site."),
            Self::MismatchedText(shown) => write!(f, "The link reads “{shown}” but goes to another site."),
        }
    }
}

/// A link the person pressed, held because something about it could mislead them, until they say
/// whether to open it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LinkCheck {
    href: Href,
    risks: Vec<LinkRisk>,
}

impl LinkCheck {
    /// `href`, pressed where each link to it reads as one of `shown`, to check before it opens;
    /// `None` when nothing about it could mislead, and it opens at once.
    pub fn of<'t>(href: &Href, shown: impl IntoIterator<Item = &'t str>) -> Option<Self> {
        let risks = href.risks(shown);
        (!risks.is_empty()).then(|| Self { href: href.clone(), risks })
    }

    pub fn href(&self) -> &Href {
        &self.href
    }

    /// Why the link deserves a second look, a sentence for each risk.
    pub fn reasons(&self) -> Vec<String> {
        self.risks.iter().map(LinkRisk::to_string).collect()
    }
}

/// Letters beyond ASCII, escapes a browser would decode into them, or punycode labels.
fn is_internationalized(host: &str) -> bool {
    !host.is_ascii() || host.contains('%') || host.split('.').any(|label| label.starts_with("xn--"))
}

/// An IPv6 address, or a host whose last label is a number: a browser reads that as an IPv4
/// address, in its hex (`0x7f.1`) and single-number (`2130706433`) forms too.
fn is_ip_address(host: &str) -> bool {
    if host.contains(':') {
        return true;
    }
    let Some(last) = host.rsplit('.').next().filter(|label| !label.is_empty()) else { return false };
    let hex = last.strip_prefix("0x").or_else(|| last.strip_prefix("0X"));
    last.bytes().all(|b| b.is_ascii_digit()) || hex.is_some_and(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Top-level domains common enough that a bare `name.tld` in a link's text reads as a web address.
/// Others count only with a scheme, a `www.`, a path or a second-level domain (`paypal.co.uk`), so
/// `Node.js` stays a word.
const COMMON_TOP_LEVEL_DOMAINS: [&str; 15] =
    ["com", "net", "org", "edu", "gov", "mil", "int", "info", "biz", "io", "co", "me", "app", "dev", "ai"];

/// The host a link's text names when the text is a web address (`https://www.paypal.com/account`,
/// `www.paypal.com`, `paypal.com/login`), lowercased; `None` for any other text.
pub(crate) fn shown_host(text: &str) -> Option<String> {
    let text = unwrapped(text).to_lowercase();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    let (rest, has_scheme) = match text.split_once("://") {
        Some((scheme, rest)) if scheme == "http" || scheme == "https" => (rest, true),
        Some(_) => return None,
        None => (text.as_str(), false),
    };
    let authority_end = rest.find(['/', '?', '#', '\\']);
    let authority = authority_end.map_or(rest, |end| &rest[..end]);
    // Without a scheme, an @ makes it an email address.
    if !has_scheme && authority.contains('@') {
        return None;
    }
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = host.split_once(':').map_or(host, |(host, _)| host).trim_end_matches('.');

    let labels: Vec<&str> = host.split('.').collect();
    let well_formed = |label: &&str| !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-');
    if labels.len() < 2 || !labels.iter().all(well_formed) {
        return None;
    }
    if labels.len() == 4 && labels.iter().all(|label| label.bytes().all(|b| b.is_ascii_digit())) {
        return Some(host.to_owned());
    }
    let tld = labels[labels.len() - 1];
    if tld.chars().count() < 2 || !tld.chars().all(char::is_alphabetic) {
        return None;
    }
    let is_web_address = has_scheme
        || authority_end.is_some()
        || host.starts_with("www.")
        || COMMON_TOP_LEVEL_DOMAINS.contains(&tld)
        || (labels.len() >= 3 && tld.chars().count() == 2);
    is_web_address.then(|| host.to_owned())
}

/// The text as it reads, without what a sentence puts around an address: invisible characters
/// (zero-width spaces and joiners, soft hyphens, direction marks) read as nothing, full stops of
/// other scripts read as dots (as a browser reads them in a host), and brackets and quotes on
/// either side and punctuation after it go: `[https://paypal.com]`, `“paypal.com”`, `paypal.com!`.
fn unwrapped(text: &str) -> String {
    let read: String = text
        .chars()
        .filter(|&c| !is_invisible(c))
        .map(|c| if matches!(c, '\u{3002}' | '\u{FF0E}' | '\u{FF61}') { '.' } else { c })
        .collect();
    read.trim_start_matches(|c: char| c.is_whitespace() || opens_around(c))
        .trim_end_matches(|c: char| c.is_whitespace() || closes_around(c))
        .to_owned()
}

/// Format characters (Unicode's `Cf`) that take no room: soft hyphen, zero-width spaces, joiners,
/// direction marks and isolates, the word joiner and the byte order mark.
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{AD}' | '\u{61C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}' | '\u{FEFF}')
}

/// Opening brackets and quotes.
fn opens_around(c: char) -> bool {
    matches!(
        c,
        '(' | '['
            | '{'
            | '<'
            | '"'
            | '\''
            | '«'
            | '‹'
            | '“'
            | '‘'
            | '„'
            | '‚'
            | '（'
            | '［'
            | '｛'
            | '「'
            | '『'
            | '【'
            | '〔'
            | '〈'
            | '《'
    )
}

/// Closing brackets and quotes, and the punctuation that can end a sentence or a phrase.
fn closes_around(c: char) -> bool {
    matches!(
        c,
        ')' | ']'
            | '}'
            | '>'
            | '"'
            | '\''
            | '»'
            | '›'
            | '”'
            | '’'
            | '）'
            | '］'
            | '｝'
            | '」'
            | '』'
            | '】'
            | '〕'
            | '〉'
            | '》'
            | '.'
            | ','
            | ';'
            | ':'
            | '!'
            | '?'
            | '/'
            | '#'
            | '%'
            | '&'
            | '*'
            | '@'
            | '\\'
            | '…'
            | '。'
            | '、'
            | '！'
            | '？'
            | '，'
            | '；'
            | '：'
    )
}

/// Whether two hosts belong to one site: the same name once `www.` is set aside, or one a
/// subdomain of the other, as a newsletter's click-tracking host is of the site it names.
fn is_same_site(shown: &str, actual: &str) -> bool {
    let shown = shown.strip_prefix("www.").unwrap_or(shown);
    let actual = actual.strip_prefix("www.").unwrap_or(actual);
    shown == actual || actual.ends_with(&format!(".{shown}")) || shown.ends_with(&format!(".{actual}"))
}

/// Line and paragraph separators, which end a line as a line feed does.
fn is_line_separator(c: char) -> bool {
    matches!(c, '\u{85}' | '\u{2028}' | '\u{2029}')
}

#[cfg(test)]
mod tests;
