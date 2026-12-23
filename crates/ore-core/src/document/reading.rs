//! A page as each window reads it. A page may set itself apart for a dark window and a light one,
//! and for a narrow one and a wide one, so a window of either reads its own [`Document`].

use super::blocks::{Block, collect_images, visit};
use super::look::{ColorScheme, Layer, Px, Sides};
use super::{Approximations, Color, FamilyId, Href, Image, ImageSource, SourceId};

/// A body's blocks, top to bottom, and where its pictures come from, as a window reads them.
///
/// A page that says it reads in both colour schemes (CSS `color-scheme: light dark`) styles itself
/// for each, and one written for small screens too (`@media (max-width: 600px)`) for each width it
/// tells apart: a document is the page as a wide light window reads it, and [`Document::in_window`]
/// gives the reading of any other. A picture has the same [`SourceId`] in every reading of its page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    pub blocks: Vec<Block>,
    /// What the page is painted on, and the room it keeps from its edges.
    pub canvas: Canvas,
    /// Each picture's source once, however often the body shows it: a picture shown twice is
    /// loaded once.
    sources: Vec<ImageSource>,
    /// The lists of typefaces its text names, each once.
    families: Vec<String>,
    /// See [`Document::color_scheme`].
    scheme: Option<ColorScheme>,
    /// How other windows read the page, where that is not as this reading is.
    readings: Vec<(Windows, Document)>,
    /// See [`Document::approximations`].
    approximations: Approximations,
}

/// What a page is painted on: its `<body>`'s fill and what it paints over it, and the room the page
/// keeps from its edges.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Canvas {
    pub fill: Option<Color>,
    pub layers: Vec<Layer>,
    /// A browser's own where `None`. It meets the room above the page's first block and below its
    /// last, which its padding keeps apart from it.
    pub margin: Sides<Option<Px>>,
    pub padding: Sides<Px>,
}

impl Canvas {
    /// Whether it sets a colour or paints anything.
    fn colours(&self) -> bool {
        self.fill.is_some() || !self.layers.is_empty()
    }
}

/// A window a page is read in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Window {
    pub scheme: ColorScheme,
    /// How wide the page's room in it is.
    pub width: Px,
}

impl Window {
    /// A window of `scheme` wider than any a page tells apart.
    pub fn wide(scheme: ColorScheme) -> Self {
        Self { scheme, width: Px::new(f32::MAX) }
    }
}

/// Windows that read a page alike: of a colour scheme, from one width up to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Windows {
    /// Of either where `None`.
    pub scheme: Option<ColorScheme>,
    pub from: Px,
    /// The narrowest that is too wide, where any is.
    pub to: Option<Px>,
}

impl Windows {
    fn contain(&self, window: Window) -> bool {
        self.scheme.is_none_or(|scheme| scheme == window.scheme)
            && window.width >= self.from
            && self.to.is_none_or(|to| window.width < to)
    }
}

impl Document {
    /// `blocks`, whose pictures are in `sources` at their [`Image::source`] and boxes'
    /// [`Layer`]s: a page that says nothing of the colour schemes it reads in.
    pub fn new(blocks: Vec<Block>, sources: Vec<ImageSource>) -> Self {
        let mut coloured = false;
        visit(&blocks, &mut |block| coloured |= block.colours());
        let scheme = coloured.then_some(ColorScheme::Light);
        Self { blocks, sources, scheme, ..Self::default() }
    }

    /// The page painted on `canvas`.
    pub fn on(mut self, canvas: Canvas) -> Self {
        if canvas.colours() {
            self.scheme = self.scheme.or(Some(ColorScheme::Light));
        }
        Self { canvas, ..self }
    }

    /// The page, whose text names `families` by their place in it.
    pub fn with_families(self, families: Vec<String>) -> Self {
        Self { families, ..self }
    }

    /// The page, whose drawing comes near it in `approximations`.
    pub fn approximating(self, approximations: Approximations) -> Self {
        Self { approximations, ..self }
    }

    /// The page read in `scheme`, a colour scheme it says it reads in: drawn on that scheme's
    /// canvas, whether it sets colours of its own or leaves them to it.
    pub fn drawn_in(self, scheme: ColorScheme) -> Self {
        Self { scheme: Some(scheme), ..self }
    }

    /// The page as most windows read it, and as those of each of `readings` do. Each was read on
    /// from the sources of the one before, its own list starting with them, so a picture has one id
    /// in all of them; each keeps the longest list, and what drawing any of them comes near.
    pub fn with_readings(mut self, readings: Vec<(Windows, Document)>) -> Self {
        let sources = readings
            .iter()
            .map(|(_, reading)| &reading.sources)
            .chain([&self.sources])
            .max_by_key(|sources| sources.len())
            .cloned()
            .unwrap_or_default();
        debug_assert!(
            readings.iter().all(|(_, reading)| sources.starts_with(&reading.sources))
                && sources.starts_with(&self.sources),
            "every reading names pictures alike"
        );
        let approximations =
            readings.iter().fold(self.approximations, |all, (_, reading)| all.union(reading.approximations));
        let shared =
            |reading: Document| Document { sources: sources.clone(), approximations, readings: Vec::new(), ..reading };
        self.readings = readings.into_iter().map(|(windows, reading)| (windows, shared(reading))).collect();
        Self { sources, approximations, ..self }
    }

    /// The page as `window` reads it.
    pub fn in_window(&self, window: Window) -> &Document {
        self.readings.iter().find(|(windows, _)| windows.contain(window)).map_or(self, |(_, reading)| reading)
    }

    /// The colour scheme the page is drawn in: the one it says it reads in that suits the window
    /// reading it, else light where it sets colours of its own without saying (a box's fill or
    /// frame, a picture behind one, or its text's colour), as mail designed on the white page it
    /// is written on does. `None` for a page that sets no colour and says nothing: it reads alike
    /// on any canvas, and takes the reader's.
    pub fn color_scheme(&self) -> Option<ColorScheme> {
        self.scheme
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// What drawing the page comes near rather than lays out as a browser does, in any reading
    /// of it: none for a page drawn as it asks, and for one Ore wrote itself.
    pub fn approximations(&self) -> Approximations {
        self.approximations
    }

    /// Where the pictures come from, each once: a [`SourceId`] is a place in this list.
    pub fn sources(&self) -> &[ImageSource] {
        &self.sources
    }

    /// Each source with the id its pictures name it by, in order.
    pub fn sources_with_ids(&self) -> impl Iterator<Item = (SourceId, &ImageSource)> {
        (0..).map(SourceId).zip(&self.sources)
    }

    /// Where picture `id` comes from; `None` when it names no source of this document, a picture
    /// that can't be shown.
    pub fn source(&self, id: SourceId) -> Option<&ImageSource> {
        self.sources.get(id.index())
    }

    /// The lists of typefaces its text names: a [`FamilyId`] is a place in this list.
    pub fn families(&self) -> &[String] {
        &self.families
    }

    /// The typefaces list `id` names, in the order the page would have them, as CSS writes them.
    pub fn family(&self, id: FamilyId) -> Option<&str> {
        self.families.get(usize::from(id.0)).map(String::as_str)
    }

    /// Every picture, in reading order; pictures behind boxes are their boxes' layers.
    pub fn images(&self) -> Vec<&Image> {
        let mut images = Vec::new();
        collect_images(&self.blocks, &mut images);
        images
    }

    /// Whether a picture is on the web: loading it tells its sender when and where the message is
    /// read, so it waits for the person's permission.
    pub fn has_remote_images(&self) -> bool {
        self.sources.iter().any(|source| matches!(source, ImageSource::Remote(_)))
    }

    /// How each link to `href` reads, in any window and in reading order: what the person took it for
    /// when they pressed it, which [`Href::risks`] compares with where it goes.
    pub fn link_texts(&self, href: &Href) -> Vec<&str> {
        let mut texts = Vec::new();
        for reading in [self].into_iter().chain(self.readings.iter().map(|(_, reading)| reading)) {
            visit(&reading.blocks, &mut |block| {
                let Some(text) = block.text() else { return };
                for link in text.links().iter().filter(|link| &link.href == href) {
                    let shown = &text.content()[link.range.clone()];
                    if !texts.contains(&shown) {
                        texts.push(shown);
                    }
                }
            });
        }
        texts
    }
}

#[cfg(test)]
mod tests;
