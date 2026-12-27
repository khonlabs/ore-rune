//! A mail page drawn as Ore draws it: a [`Document`] laid out by [`ore_layout`] and painted in one
//! selection from top to bottom, as a web page's text is, that copies as plain text with its
//! paragraphs apart. The reader draws each message's body with it, and the composer the message an
//! answer encloses.
//!
//! A page its sender designed is drawn as designed: laid out as a browser lays it out, in its own
//! colours, typefaces and sizes, the whole of it as much larger as the person reads
//! ([`TextScale`]). Words with no design are Ore's to set: in its reading type, the ink of the page
//! they are on, and lists and quotes as Ore draws them.
//!
//! A page is drawn as the window reads it ([`shown`]): one that reads in both colour schemes, in
//! the window's, and one written for small screens too, as one as wide as its [`Room`]. Its colours
//! were chosen for its colour scheme, so it is drawn on that scheme's page in either appearance
//! ([`Scheme::pages`]): a page that sets colours without saying was made for a white one. A page
//! that sets no colour takes the window's.
//!
//! A page too wide for its room, whatever in it can give way, is drawn smaller, as far as it still
//! reads, and scrolls sideways past that.
//!
//! What a reply quotes of the conversation and the signature its sender closes with can be
//! trimmed, as Gmail trims them ([`fresh`]): three dots on a quiet pill stand
//! where they were, and show them there, and hide them again ([`Amount::Fresh`]).
//!
//! Which page it is, and what the host knows of it, is its [`Source`]: its keys (the body keyed
//! `<source>`'s `body`, each picture `<picture>-<n>`, the n-th in reading order, as
//! [`Document::images`] lists them), its pictures, and what pressing a link or asking for a
//! picture's menu does.

#![forbid(unsafe_code)]

mod borders;
mod boxes;
mod fragments;
mod layers;
mod measuring;
mod page;
mod pictures;
mod scripts;
mod text;
mod trimmed;
mod typefaces;

use ore_core::document::{ColorScheme, Document, Href, ImageSource, Px, SourceId, Window, fresh};
use ore_layout::Fit;
use ore_ui::Scheme;
use ore_ui::prose::TextScale;
use rune::{El, PointerPress, Tx, col, memo};
use rune_kit::Kit;

use page::{Page, Part};

/// One page drawn for `H`, the state its handlers act on: which page it is, and what `H` knows
/// of it.
pub trait Source<H>: Copy + 'static {
    /// The key of the page's element `part`: `body`, `picture` (each keyed `<that>-<n>`), or
    /// `trimmed` (its content keyed `<that>-content`).
    fn key(self, part: &str) -> String;

    /// How far picture `source` of the page has come.
    fn picture(self, host: &H, source: SourceId) -> Picture<'_>;

    /// Whether the page shows its pictures on the web.
    fn loads_remote_images(self, host: &H) -> bool;

    /// Whether pressing a link on the page follows it, through [`follow`](Self::follow); where
    /// not, a link reads as its underlined words.
    fn follows_links(self) -> bool {
        false
    }

    /// The person pressed a link to `href` on the page.
    fn follow(self, _host: &mut H, _href: &Href, _tx: &mut Tx) {}

    /// Whether the person can ask for a menu of what to do with a picture the page's message
    /// carries, through [`open_picture_menu`](Self::open_picture_menu).
    fn has_picture_menu(self) -> bool {
        false
    }

    /// The person asked for the menu of `picture`, one the page's message carries, at `at`.
    fn open_picture_menu(self, _host: &mut H, _picture: &ImageSource, _at: PointerPress) {}

    /// Whether the person shows what the page trims.
    fn shows_trimmed(self, _host: &H) -> bool {
        false
    }

    /// Shows what the page trims, or hides it again.
    fn turn_trimmed(self, _host: &mut H) {}
}

/// How far one of a page's pictures has come.
#[derive(Clone, Copy, Debug)]
pub enum Picture<'a> {
    /// Its bytes are on their way, or wait for the person to load pictures from the web.
    Pending,
    /// Its bytes are here: decoded, or decoding.
    Loaded(&'a rune::Image),
    /// It can't be shown: the page lacks it, or it couldn't be fetched.
    Unavailable,
}

/// The room a page is drawn in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Room {
    /// Across what holds it, however wide that is laid out.
    Across,
    /// No wider than so many points, and only as wide as what it says, as a chat's bubble is.
    Within(f32),
}

impl Room {
    /// How wide `source`'s page may be in it: across what holds it, once that is laid out, which it
    /// is in the frame that first draws it.
    fn width<H, S: Source<H>>(self, source: S) -> Option<f32> {
        match self {
            Self::Across => memo::layout_with(&source.key("body"), |[_, _, width, _]| width),
            Self::Within(width) => Some(width),
        }
        .filter(|width| *width > 0.0)
    }

    /// How a page takes up its width.
    fn fit(self) -> Fit {
        match self {
            Self::Across => Fit::Fill,
            Self::Within(_) => Fit::Hug,
        }
    }
}

/// How much of a page is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Amount {
    /// All of it.
    Whole,
    /// What it says itself, and where it trims what it quotes and its signature, the toggle that
    /// shows them there.
    Fresh,
    /// So many of the first blocks of what it says itself: what a chat's bubble shows of it while
    /// brief.
    Brief(usize),
}

/// `source`'s `document` in `room`, as the window drawn with `scheme` reads it, as large as `scale`
/// has it, keyed by the source's `body`: so much of it as `amount` says.
///
/// Laying a long page out takes longer than a frame has, and a window draws itself again at every
/// key pressed in it, so a page is laid out once and kept as it is drawn until something it was
/// drawn from changes ([`Page::drawn_from`]).
pub fn view<H: 'static, S: Source<H>>(
    host: &H,
    source: S,
    document: &Document,
    amount: Amount,
    room: Room,
    scheme: &Scheme,
    scale: TextScale,
) -> El {
    let Some(width) = room.width(source) else { return unmeasured(source) };
    let document = shown(document, window(&scheme.kit, width, scale));
    let page = Page::of(host, source, document, scheme, scale);
    memo(source.key("body"), (page.drawn_from(), amount, room.fit(), width.to_bits()), || match amount {
        Amount::Whole => page.body(&[Part::Says(document.blocks.iter().collect())], room.fit(), width),
        Amount::Fresh => page.body(&trimmed::parts(&fresh(document), page.shows_trimmed), room.fit(), width),
        Amount::Brief(blocks) => {
            page.body(&[Part::Says(fresh(document).blocks().take(blocks).collect())], room.fit(), width)
        }
    })
}

/// `document` as `window` reads it: in its colour scheme, where the page reads in both, and as one
/// so wide has it.
pub fn shown(document: &Document, window: Window) -> &Document {
    document.in_window(window)
}

/// The window a page is read in where it has `width` points in one drawn with `k`, drawn as large as
/// `scale` has it: larger, it has fewer of its own pixels across.
pub fn window(k: &Kit, width: f32, scale: TextScale) -> Window {
    Window { scheme: color_scheme(k), width: Px::new(width / scale.length(1.0)) }
}

/// The colour scheme of the window drawn with `k`.
pub fn color_scheme(k: &Kit) -> ColorScheme {
    if k.dark { ColorScheme::Dark } else { ColorScheme::Light }
}

/// The kit `document` is drawn with in the window drawn with `scheme`: of the page of the colour scheme it
/// was designed for, else the window's.
pub fn kit<'a>(document: &Document, scheme: &'a Scheme) -> &'a Kit {
    match document.color_scheme() {
        Some(ColorScheme::Light) => &scheme.pages.light,
        Some(ColorScheme::Dark) => &scheme.pages.dark,
        None => &scheme.kit,
    }
}

/// The body of `source`'s page, before anything says how wide it is.
fn unmeasured<H, S: Source<H>>(source: S) -> El {
    col().key(source.key("body")).w_full()
}

#[cfg(test)]
mod tests;
