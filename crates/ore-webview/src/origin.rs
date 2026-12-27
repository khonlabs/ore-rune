//! Where pages and their pictures are served from: an origin of Ore's own, which only Ore answers,
//! and what may happen there. Each page is at an address of its own, by its [`PageId`], and its pictures
//! under it, so what is still said or asked of a page once a view shows another is known to be; anything
//! else asked for there is not found, and a page goes nowhere else.

use ore_core::document::{Href, SourceId};

use crate::PageId;

/// The scheme Ore serves pages under.
pub(crate) const SCHEME: &str = "ore-mail";

/// The path of the empty page.
const BLANK: &str = "/blank";

/// Where each page's path starts, its id after.
const PAGE: &str = "/page/";

/// Where each picture's path goes on from its page's, its id after.
const PICTURE: &str = "/picture/";

/// Ore's origin as one system's web view names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Origin {
    /// What every address under it starts with.
    base: &'static str,
    /// How a page's policy names it as where pictures may come from.
    source: &'static str,
}

/// WebKit asks for an app's scheme as it is.
pub(crate) const WEBKIT: Origin = Origin { base: "ore-mail://localhost", source: "ore-mail:" };

/// WebView2 asks for it as a host under `https:`, which `wry` names after it.
pub(crate) const WEBVIEW2: Origin = Origin { base: "https://ore-mail.localhost", source: "https://ore-mail.localhost" };

/// The origin of this system's web view.
pub(crate) const HERE: Origin = if cfg!(target_os = "windows") { WEBVIEW2 } else { WEBKIT };

/// What a request to the origin asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// The empty page a view shows before it is given one.
    Blank,
    Page(PageId),
    /// A page's picture.
    Picture(PageId, SourceId),
}

/// What becomes of a page's navigation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Navigation {
    /// What the view was given, loading.
    Load,
    /// A link the person followed, which Ore opens itself.
    Follow(Href),
    /// Anywhere else: nothing happens.
    Refuse,
}

impl Origin {
    /// The empty page's address.
    pub fn blank(self) -> String {
        format!("{}{BLANK}", self.base)
    }

    /// The address of the page `id`.
    pub fn page(self, id: PageId) -> String {
        format!("{}{PAGE}{}", self.base, id.0)
    }

    /// The address of the picture `id` of `page`.
    pub fn picture(self, page: PageId, id: SourceId) -> String {
        format!("{}{PICTURE}{}", self.page(page), id.0)
    }

    /// What is at `address`; `None` for one Ore didn't give.
    pub fn at(self, address: &str) -> Option<Route> {
        route("GET", address.strip_prefix(self.base)?)
    }

    /// The policy the page is served under: its styles are its own and its pictures come from
    /// Ore; nothing else loads, runs, sends or is framed, and no address is read against another.
    pub fn policy(self) -> String {
        format!(
            "default-src 'none'; img-src {}; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; \
             frame-src 'none'",
            self.source
        )
    }

    /// What becomes of a view given `page`, if any yet, going to `url`: only that page and the empty one
    /// load, and a link to a place a message may link to ([`Href::parse`]) is followed by Ore.
    pub fn navigation(self, page: Option<PageId>, url: &str) -> Navigation {
        match self.at(url) {
            Some(Route::Blank) => Navigation::Load,
            Some(Route::Page(id)) if page == Some(id) => Navigation::Load,
            Some(_) => Navigation::Refuse,
            None => Href::parse(url).map_or(Navigation::Refuse, Navigation::Follow),
        }
    }
}

/// What a `method` request for `path` asks for: the empty page, a page or a picture of one, by their ids
/// written plainly. `None` for anything else, which is not found.
pub(crate) fn route(method: &str, path: &str) -> Option<Route> {
    if method != "GET" {
        return None;
    }
    if path == BLANK {
        return Some(Route::Blank);
    }
    let path = path.strip_prefix(PAGE)?;
    match path.split_once(PICTURE) {
        None => numbered(path).map(|page| Route::Page(PageId(page))),
        Some((page, picture)) => {
            Some(Route::Picture(PageId(numbered(page)?), SourceId(numbered(picture)?.try_into().ok()?)))
        }
    }
}

/// The number `id` is, written as Ore writes one: in digits alone, none of them a zero before it.
fn numbered(id: &str) -> Option<u64> {
    let plain = id.bytes().all(|b| b.is_ascii_digit()) && (id == "0" || !id.starts_with('0'));
    if plain { id.parse().ok() } else { None }
}

#[cfg(test)]
mod tests;
