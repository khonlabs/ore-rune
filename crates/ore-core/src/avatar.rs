//! The faces Ore shows for people. A face is the person's initials, unless the domain they write
//! from has a logo Ore can show: the web domain of a company, a school or a shop
//! ([`logo_domain`]), never that of a mailbox provider anyone can have an address at, nor that of
//! the person's own accounts ([`MailStore::logo_domain`]), whose logo would say nothing about who
//! wrote.
//!
//! What Ore knows of each domain's logo is an explicit state machine ([`Logos`], [`step`]). What an
//! earlier run learned is recalled from the disk first. The web is asked when nothing was kept,
//! when the logo kept is [`LOGO_MAX_AGE`] old, in case the company changed it, when the domain was
//! found to have none [`LACKING_MAX_AGE`] ago, and when the web couldn't be reached
//! [`UNREACHED_RETRY`] ago. A logo asked for again that doesn't come leaves the old one in place.

use std::borrow::Cow;
use std::sync::Arc;

use foldhash::HashMap;
use jiff::{SignedDuration, Timestamp};

use crate::MailStore;

#[cfg(test)]
mod tests;

/// How long a logo is shown before the web is asked for it again.
pub const LOGO_MAX_AGE: SignedDuration = SignedDuration::from_hours(30 * 24);

/// How long a domain found to have no logo is left alone before the web is asked again.
pub const LACKING_MAX_AGE: SignedDuration = SignedDuration::from_hours(7 * 24);

/// How long a domain the web couldn't be reached for is left alone before it is asked again.
pub const UNREACHED_RETRY: SignedDuration = SignedDuration::from_mins(10);

/// The fewest pixels across a logo has: narrower is a 16-pixel favicon, a smudge at a face's size,
/// where initials read better.
pub const LEGIBLE_PIXELS: u32 = 32;

/// The web domain the logo of the person writing from `email` is looked up by:
/// `notifications@mail.github.com` → `github.com`, `someone@ku.ac.th` → `ku.ac.th`. None for a
/// mailbox provider such as gmail.com, whose logo would say nothing about who wrote, and for
/// anything that isn't a plain domain.
pub fn logo_domain(email: &str) -> Option<Cow<'_, str>> {
    let (_, host) = email.trim().rsplit_once('@')?;
    let host = host.trim_matches('.');
    if host.contains(|c: char| c.is_ascii_uppercase()) {
        return company(&host.to_ascii_lowercase()).map(|domain| Cow::Owned(domain.to_owned()));
    }
    company(host).map(Cow::Borrowed)
}

/// What of `host`, in lower case, a company registered: none where that is a mailbox provider.
fn company(host: &str) -> Option<&str> {
    let is_label = |label: &str| !label.is_empty() && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let mut labels = host.rsplit('.');
    let (tld, second) = (labels.next()?, labels.next()?);
    let plain_tld = tld.bytes().all(|b| b.is_ascii_alphabetic()) || tld.starts_with("xn--");
    if !plain_tld || !host.split('.').all(is_label) {
        return None;
    }
    // Without the public suffix list: the last two labels, or three under a country's own second
    // level (co.th, ac.uk, com.au), which is itself nobody's.
    if tld.len() == 2 && COUNTRY_SECOND_LEVELS.contains(&second) {
        labels.next()?;
    }
    let below: usize = labels.map(|label| label.len() + 1).sum();
    let domain = &host[below..];
    (!MAILBOX_PROVIDERS.contains(&domain)).then_some(domain)
}

/// The second levels countries register domains under.
const COUNTRY_SECOND_LEVELS: &[&str] = &[
    "ac", "co", "com", "edu", "gob", "go", "gouv", "gov", "in", "ltd", "mi", "ne", "net", "nic", "or", "org", "plc",
    "sch",
];

/// Where anyone can get an address, and the relays that hide the real one.
const MAILBOX_PROVIDERS: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "icloud.com",
    "me.com",
    "mac.com",
    "appleid.com",
    "privaterelay.appleid.com",
    "outlook.com",
    "hotmail.com",
    "live.com",
    "msn.com",
    "outlook.co.th",
    "hotmail.co.th",
    "hotmail.co.uk",
    "live.co.uk",
    "hotmail.fr",
    "hotmail.de",
    "hotmail.it",
    "yahoo.com",
    "ymail.com",
    "rocketmail.com",
    "yahoo.co.th",
    "yahoo.co.uk",
    "yahoo.co.jp",
    "yahoo.fr",
    "yahoo.de",
    "aol.com",
    "gmx.com",
    "gmx.net",
    "gmx.de",
    "web.de",
    "mail.com",
    "mail.ru",
    "yandex.com",
    "yandex.ru",
    "proton.me",
    "protonmail.com",
    "pm.me",
    "tutanota.com",
    "tuta.io",
    "fastmail.com",
    "hey.com",
    "zoho.com",
    "duck.com",
    "qq.com",
    "163.com",
    "126.com",
    "naver.com",
    "daum.net",
];

impl MailStore {
    /// The web domain the logo of the person writing from `email` is looked up by
    /// ([`logo_domain`]), unless one of the person's own accounts writes from it too: mail from
    /// their own organisation says nothing by its logo.
    pub fn logo_domain<'a>(&self, email: &'a str) -> Option<Cow<'a, str>> {
        let domain = logo_domain(email)?;
        let own = self.accounts().iter().any(|account| {
            std::iter::once(account.email.as_str())
                .chain(account.aliases.iter().filter(|alias| alias.is_own).map(|alias| alias.email.as_str()))
                .any(|address| logo_domain(address).as_ref() == Some(&domain))
        });
        (!own).then_some(domain)
    }
}

/// What an earlier run learned about a domain's logo, as the disk keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    /// The logo's picture as the web gave it (PNG, ICO, SVG…); none when the domain had none Ore
    /// could use.
    pub logo: Option<Arc<[u8]>>,
    /// When the web was last asked.
    pub checked: Timestamp,
}

/// What Ore knows of one domain's logo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Logo {
    /// What an earlier run learned is being read from the disk.
    Recalling,
    /// Being asked of the web. `stale` is the logo an earlier run kept, shown meanwhile.
    Fetching {
        stale: Option<Arc<[u8]>>,
    },
    Known(Arc<[u8]>),
    /// The domain has no logo Ore can use.
    Lacking,
    /// The web couldn't be reached for it at `at`.
    Unreached {
        at: Timestamp,
    },
}

/// What the web gave for a domain's logo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// A picture at least [`LEGIBLE_PIXELS`] across.
    Logo(Arc<[u8]>),
    /// None Ore can use: none at all, something other than a picture, or one too small.
    Lacking,
    /// The web couldn't be reached, or was too busy to answer: nothing was learned about the
    /// domain.
    Unreached,
}

/// What happened to the logos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A face for someone writing from this domain is shown.
    Wanted(String),
    /// What an earlier run learned about `domain`, if anything, read from the disk.
    Recalled { domain: String, kept: Option<Kept> },
    /// What the web gave for `domain`.
    Fetched { domain: String, answer: Answer },
    /// The person turned logos off, or removed an account: the domains it heard from shouldn't
    /// outlive it, and logos aren't kept by account, so every logo goes.
    Forget,
}

/// What [`step`] asks the caller to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Read what an earlier run learned about this domain.
    Recall(String),
    /// Ask the web for this domain's logo.
    Fetch(String),
    /// Keep what was learned about `domain` for later runs, in place of what was.
    Keep { domain: String, kept: Kept },
    /// Throw away every logo kept.
    Clear,
}

/// What Ore knows of the logos of the domains whose faces it showed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Logos {
    domains: HashMap<String, Logo>,
}

impl Logos {
    /// How `domain`'s logo stands; none when no face from it was shown.
    pub fn get(&self, domain: &str) -> Option<&Logo> {
        self.domains.get(domain)
    }

    /// The picture to show for `domain`: its logo, or the one an earlier run kept while the web is
    /// asked again.
    pub fn logo(&self, domain: &str) -> Option<&Arc<[u8]>> {
        match self.domains.get(domain)? {
            Logo::Known(logo) | Logo::Fetching { stale: Some(logo) } => Some(logo),
            Logo::Recalling | Logo::Fetching { stale: None } | Logo::Lacking | Logo::Unreached { .. } => None,
        }
    }

    /// Each domain with a picture to show, and that picture ([`Logos::logo`]).
    pub fn logos(&self) -> impl Iterator<Item = (&str, &Arc<[u8]>)> {
        self.domains.keys().filter_map(|domain| Some((domain.as_str(), self.logo(domain)?)))
    }

    /// Whether no logo is being read from the disk or asked of the web.
    pub fn is_settled(&self) -> bool {
        self.domains.values().all(|logo| !matches!(logo, Logo::Recalling | Logo::Fetching { .. }))
    }
}

/// Moves `logos` on by `event`, at `now`. What to do about it.
pub fn step(logos: &mut Logos, event: Event, now: Timestamp) -> Vec<Effect> {
    match event {
        Event::Wanted(domain) => match logos.domains.get(&domain) {
            None => {
                logos.domains.insert(domain.clone(), Logo::Recalling);
                vec![Effect::Recall(domain)]
            }
            Some(Logo::Unreached { at }) if now.duration_since(*at) >= UNREACHED_RETRY => fetch(logos, domain, None),
            Some(_) => Vec::new(),
        },
        Event::Recalled { domain, kept } => {
            if logos.domains.get(&domain) != Some(&Logo::Recalling) {
                return Vec::new();
            }
            match kept {
                None => fetch(logos, domain, None),
                Some(Kept { logo: Some(logo), checked }) if now.duration_since(checked) < LOGO_MAX_AGE => {
                    logos.domains.insert(domain, Logo::Known(logo));
                    Vec::new()
                }
                Some(Kept { logo: Some(stale), .. }) => fetch(logos, domain, Some(stale)),
                Some(Kept { logo: None, checked }) if now.duration_since(checked) < LACKING_MAX_AGE => {
                    logos.domains.insert(domain, Logo::Lacking);
                    Vec::new()
                }
                Some(Kept { logo: None, .. }) => fetch(logos, domain, None),
            }
        }
        Event::Fetched { domain, answer } => {
            let Some(Logo::Fetching { stale }) = logos.domains.get_mut(&domain) else { return Vec::new() };
            let stale = stale.take();
            let (logo, kept) = match (answer, stale) {
                (Answer::Logo(logo), _) => (Logo::Known(logo.clone()), Some(Some(logo))),
                // One bad answer doesn't cost a logo that worked: it is kept for another while.
                (Answer::Lacking, Some(stale)) => (Logo::Known(stale.clone()), Some(Some(stale))),
                (Answer::Lacking, None) => (Logo::Lacking, Some(None)),
                // Nothing was learned, so nothing is kept: a later run asks again.
                (Answer::Unreached, Some(stale)) => (Logo::Known(stale), None),
                (Answer::Unreached, None) => (Logo::Unreached { at: now }, None),
            };
            logos.domains.insert(domain.clone(), logo);
            kept.map(|logo| Effect::Keep { domain, kept: Kept { logo, checked: now } }).into_iter().collect()
        }
        Event::Forget => {
            logos.domains.clear();
            vec![Effect::Clear]
        }
    }
}

/// Asks the web for `domain`'s logo, showing `stale` meanwhile.
fn fetch(logos: &mut Logos, domain: String, stale: Option<Arc<[u8]>>) -> Vec<Effect> {
    logos.domains.insert(domain.clone(), Logo::Fetching { stale });
    vec![Effect::Fetch(domain)]
}
