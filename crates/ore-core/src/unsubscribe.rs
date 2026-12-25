//! Leaving a mailing list, as Gmail offers it beside a list's sender: the way its
//! `List-Unsubscribe` field names (RFC 2369), best first. One click where the list takes a
//! `List-Unsubscribe=One-Click` post (RFC 8058) and nothing more is asked of the person; else a
//! message to the address it names; else its page, where the person finishes it.

/// How mail from a list is stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unsubscribe {
    /// A post of `List-Unsubscribe=One-Click` to this `https:` address stops it, with no page.
    OneClick(String),
    /// A message to this `mailto:` link, as it is written, stops it.
    Mail(String),
    /// This `https:` page stops it, once the person confirms there.
    Page(String),
}

impl Unsubscribe {
    /// The way `list_unsubscribe`, a message's `List-Unsubscribe` field, offers, best first;
    /// `one_click` is its `List-Unsubscribe-Post` field, which makes an `https:` way one click.
    /// `None` where it names no `https:` or `mailto:` address: an `http:` one goes unseen to anyone
    /// on the way.
    ///
    /// Addresses stand in angle brackets, where spaces are none of theirs: one too long for its line
    /// was broken on the way (RFC 2369 §2). What stands outside is for people.
    pub fn read(list_unsubscribe: &str, one_click: Option<&str>) -> Option<Self> {
        let bracketed = list_unsubscribe.split('<').skip(1).filter_map(|rest| rest.split_once('>'));
        let links: Vec<String> = bracketed.map(|(link, _)| link.split_whitespace().collect()).collect();
        let has = |scheme: &str| {
            links.iter().find(|link| link.get(..scheme.len()).is_some_and(|s| s.eq_ignore_ascii_case(scheme)))
        };
        let posts = one_click.is_some_and(|post| post.trim().eq_ignore_ascii_case("List-Unsubscribe=One-Click"));
        let web = has("https://").cloned();
        match (web, has("mailto:")) {
            (Some(web), _) if posts => Some(Self::OneClick(web)),
            (_, Some(mail)) => Some(Self::Mail(mail.clone())),
            (Some(web), None) => Some(Self::Page(web)),
            (None, None) => None,
        }
    }

    /// The address or link it goes to.
    pub fn link(&self) -> &str {
        match self {
            Self::OneClick(link) | Self::Mail(link) | Self::Page(link) => link,
        }
    }
}

#[cfg(test)]
mod tests;
