//! Where a page and its pictures are served from: an origin of Ore's own, which only Ore answers,
//! and what may happen there. The page is at one address and each picture at its own; anything
//! else asked for there is not found, and a page goes nowhere else.

use ore_core::document::{Href, SourceId};

/// The scheme Ore serves pages under.
pub(crate) const SCHEME: &str = "ore-mail";

/// The page's path.
const PAGE: &str = "/page";

/// Where each picture's path starts, its id after.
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
    Page,
    Picture(SourceId),
}

/// What becomes of a page's navigation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Navigation {
    /// The page itself, loading.
    Load,
    /// A link the person followed, which Ore opens itself.
    Follow(Href),
    /// Anywhere else: nothing happens.
    Refuse,
}

impl Origin {
    /// The page's address.
    pub fn page(self) -> String {
        format!("{}{PAGE}", self.base)
    }

    /// Picture `id`'s address.
    pub fn picture(self, id: SourceId) -> String {
        format!("{}{PICTURE}{}", self.base, id.0)
    }

    /// The picture whose address `address` is; `None` for any other.
    pub fn pictured(self, address: &str) -> Option<SourceId> {
        match route("GET", address.strip_prefix(self.base)?)? {
            Route::Picture(id) => Some(id),
            Route::Page => None,
        }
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

    /// What becomes of the page going to `url`: only the page itself loads, and a link to a
    /// place a message may link to ([`Href::parse`]) is followed by Ore.
    pub fn navigation(self, url: &str) -> Navigation {
        if url == self.page() {
            return Navigation::Load;
        }
        Href::parse(url).map_or(Navigation::Refuse, Navigation::Follow)
    }
}

/// What a `method` request for `path` asks for: the page, or a picture by its id written plainly.
/// `None` for anything else, which is not found.
pub(crate) fn route(method: &str, path: &str) -> Option<Route> {
    if method != "GET" {
        return None;
    }
    if path == PAGE {
        return Some(Route::Page);
    }
    let id = path.strip_prefix(PICTURE)?;
    let plain = !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) && (id == "0" || !id.starts_with('0'));
    if !plain {
        return None;
    }
    id.parse().ok().map(|id| Route::Picture(SourceId(id)))
}

#[cfg(test)]
mod tests;
