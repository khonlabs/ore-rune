//! A message's page as its sender laid it out, in the system's web view: WKWebView on macOS,
//! WebView2 on Windows ([`SUPPORTED`]). Linux shows every message drawn.
//!
//! The page is the one [`ore_mime::document::original`] made safe, with the pictures it names at
//! [`picture_address`]. A [`WebPage`] shows it hosted in a window of Ore's (a Rune `NativeView`),
//! locked down: the page's own scripts never run, it loads nothing but what Ore serves it (the
//! page itself, and each picture from the app's [`Pictures`]), it goes nowhere, opens no window
//! and takes no drop. Ore's own script, which runs in it whatever the page's, tells Ore how big
//! the page is, and the menu the person asked for; a link the person follows comes to Ore
//! instead ([`PageEvent`]).
//!
//! The page is laid out in a view as tall as it is, so the reader scrolls it with the rest of the
//! message, and shrunk to fit a narrow pane down to [`LEAST_FIT`] ([`zoom`]).

#![forbid(unsafe_code)]
// Where no web view shows a page, nothing serves one; serving is still built and tested there.
#![cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]

mod fit;
mod origin;
mod page;
mod pictures;
mod said;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod shown;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
#[path = "unsupported.rs"]
mod shown;

use std::fmt;

use ore_core::document::{Href, SourceId};

pub use fit::{LEAST_FIT, zoom};
pub use page::{Look, Page};
pub use pictures::{Answer, Pictures, Served};
pub use shown::WebPage;

/// Whether this system has a web view Ore shows pages in.
pub const SUPPORTED: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// Where a [`WebPage`] loads picture `id` of its page from: the address to give
/// [`ore_mime::document::original`] for it.
pub fn picture_address(id: SourceId) -> String {
    origin::HERE.picture(id)
}

/// What a page tells Ore, on the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub enum PageEvent {
    /// The page was laid out: it is `height` CSS pixels tall, and as narrow as it can be it is
    /// `needed_width` across. Both are as at a zoom of one.
    Measured { needed_width: f32, height: f32 },
    /// The person followed a link. The page stays where it is: Ore opens the link as it opens
    /// one it draws.
    Link(Href),
    /// The person asked for a menu at `x`, `y` (CSS pixels from the view's top left), over the
    /// link `link` and the picture `picture` if any, with `selection` the words they had selected.
    Menu { x: f32, y: f32, link: Option<Href>, picture: Option<SourceId>, selection: String },
    /// The process that showed the page ended: it shows nothing until opened again.
    Gone,
}

/// Why a page couldn't be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// This system has no web view Ore shows pages in ([`SUPPORTED`]).
    Unsupported,
    /// The web view failed, as it said.
    Failed(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => f.write_str("this system has no web view to show the page in"),
            Self::Failed(why) => write!(f, "the web view failed: {why}"),
        }
    }
}

impl std::error::Error for Error {}
