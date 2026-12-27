//! A message's page in the system's own browser engine: WKWebView on macOS, WebView2 on Windows
//! ([`SUPPORTED`]). Linux has none a window of Ore's can hold, so Ore draws every message itself there.
//!
//! The page is the one [`ore_mime::document::original`] made safe, with the pictures it names at
//! [`picture_address`]. An [`Engine`] opens a [`WebView`] hosted in a window of Ore's (a Rune
//! `NativeView`), which shows one page after another, as opening one takes some frames and loading a page
//! in it none. It is locked down: a page's own scripts never run, it loads nothing but what Ore serves it
//! (the page itself, and each picture from the app's [`Pictures`]), it goes nowhere, opens no window
//! and takes no drop.
//!
//! A view is as wide as the reader has room for and as tall as its page, so the reader scrolls it
//! with the rest of the message. Ore's own script, the one that runs in it, fits the page to that width
//! and tells Ore how tall it is and once it is drawn so, and what the person does over it that is Ore's to
//! answer ([`PageEvent`]): the keyboard and the wheel, which the system gives to the view they are over, a
//! link followed, and the menu asked for.

#![forbid(unsafe_code)]
// Where no web view shows a page, nothing serves one; serving is still built and tested there.
#![cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]

mod origin;
mod page;
mod pictures;
mod said;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
#[path = "unsupported.rs"]
mod view;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod view;

use std::fmt;

use ore_core::document::{Href, SourceId};

pub use page::{Look, Page, PageId};
pub use pictures::{Answer, Pictures, Served};
pub use view::{Engine, WebView};

/// Whether this system has a web view Ore shows pages in.
pub const SUPPORTED: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// Where a [`WebView`] loads picture `id` of `page` from: the address to give
/// [`ore_mime::document::original`] for it.
pub fn picture_address(page: PageId, id: SourceId) -> String {
    origin::HERE.picture(page, id)
}

/// What a web view tells Ore, on the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub enum ViewEvent {
    /// What this page tells: the one it was given last, or still one before it.
    Page(PageId, PageEvent),
    /// The process it shows pages in ended: it shows none any more.
    Gone,
}

/// What a page tells Ore. Its lengths are in CSS pixels, as many points each as its view's scale
/// ([`WebView::set_scale`]).
#[derive(Clone, Debug, PartialEq)]
pub enum PageEvent {
    /// The page was laid out to fit its view: it is `height` tall there. It `spills` where it is wider
    /// than the view as small as it still reads, and scrolls across in it.
    Laid { height: f32, spills: bool },
    /// The page is drawn, once: as it was laid out, in a view made as tall as it.
    Drawn,
    /// The person followed a link. The page stays where it is: Ore opens the link as it opens
    /// one it draws.
    Link(Href),
    /// The person asked for a menu at `x`, `y`, from the view's top left, over `picture` if on one.
    Menu { x: f32, y: f32, picture: Option<SourceId> },
    /// The person turned the wheel over the page, `by` so much down it: in whole notches of a mouse's
    /// wheel (`notched`), else as a touchpad glides.
    Wheel { by: f32, notched: bool },
    /// The person pressed a key that means nothing to the page.
    Key(KeyPress),
    /// The person clicked in the page, which has no words chosen: it has no more use for the keyboard.
    Released,
}

/// A key pressed over a page, as a browser names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyPress {
    /// What it types, or its name where it types nothing (`KeyboardEvent.key`).
    pub key: String,
    /// Where it is on the keyboard, by what a US one has there (`KeyboardEvent.code`).
    pub code: String,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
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
