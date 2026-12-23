//! One page being drawn: what it is drawn from, how it is set, how large, and its body.

use std::hash::Hash;

use ore_core::document::{Block, ColorScheme, Document, Px, Sides, Weight};
use ore_layout::{Fit, Layout, Manner, Reading, Type};
use ore_ui::prose::{self, TextScale};
use ore_ui::{Scheme, space};
use rune::{El, TextStyle, col, el, row};
use rune_kit::Kit;

use crate::fragments::Painter;
use crate::measuring::Ruler;
use crate::typefaces::Typefaces;
use crate::Source;

/// The room a browser keeps between a page and its window's edges.
const EDGE: f32 = space::SM;

/// How much smaller than it reads best a page too wide for its room is drawn, before it scrolls
/// sideways: the size its smallest text still reads at.
const SMALLEST: f32 = 0.6;

/// How much a page's width may be off by sums of fractions and still fit its room.
const NEAR: f32 = 0.5;

/// A part of a page's body.
pub(crate) enum Part<'b> {
    /// What it says.
    Says(Vec<&'b Block>),
    /// The pill that shows what it trims, or, where it `shows`, hides it again.
    Toggle { shows: bool },
    /// What it trims.
    Trimmed(Vec<&'b Block>),
}

/// One page being drawn; its links and pictures call back into `H` through its source.
pub(crate) struct Page<'a, H, S> {
    pub host: &'a H,
    pub source: S,
    /// The page as the window reads it.
    pub document: &'a Document,
    pub loads_remote_images: bool,
    pub shows_trimmed: bool,
    pub k: &'a Kit,
    pub typefaces: Typefaces,
    pub manner: Manner,
    /// How large the person reads.
    scale: TextScale,
    /// How much larger the whole page is drawn than it is written.
    zoom: f32,
}

impl<'a, H: 'static, S: Source<H>> Page<'a, H, S> {
    /// `source`'s page `document`, as the window drawn with `scheme` reads it, as large as `scale`
    /// has it: on the page of the colour scheme it was designed for, else in the window's.
    pub fn of(host: &'a H, source: S, document: &'a Document, scheme: &'a Scheme, scale: TextScale) -> Self {
        let k = match document.color_scheme() {
            Some(ColorScheme::Light) => &*scheme.pages.light,
            Some(ColorScheme::Dark) => &*scheme.pages.dark,
            None => &scheme.kit,
        };
        // A design grows whole, so that it stays one; words alone grow in their room.
        let (manner, zoom) = match document.color_scheme() {
            Some(_) => (Manner::Designed, scale.length(1.0)),
            None => (Manner::Read(reading(k, scale)), 1.0),
        };
        Self {
            host,
            source,
            document,
            loads_remote_images: source.loads_remote_images(host),
            shows_trimmed: source.shows_trimmed(host),
            k,
            typefaces: Typefaces::of(document, k),
            manner,
            scale,
            zoom,
        }
    }

    /// All the page is drawn from, whatever part of it and however wide: while none of it changes, a
    /// drawing of the page is as good as a new one.
    pub fn drawn_from(&self) -> impl Hash {
        let Document { blocks, canvas, .. } = self.document;
        let written = (self.document.color_scheme(), canvas, blocks, self.document.families());
        let set = (self.k.dark, self.k.c, self.k.ty, self.k.radius, self.scale);
        let answers = (self.source.follows_links(), self.source.has_picture_menu(), self.shows_trimmed);
        (written, set, answers, self.pictures())
    }

    pub fn is_designed(&self) -> bool {
        self.manner == Manner::Designed
    }

    /// The page's `parts`, one under another in a room `width` across, as wide in it as `fit` has it:
    /// one selection.
    pub fn body(&self, parts: &[Part<'_>], fit: Fit, width: f32) -> El {
        let (times, sheets) = self.sheets(parts, width, fit);
        let widest = sheets.iter().flatten().map(|sheet| sheet.size[0] * times).fold(0.0, f32::max);
        let painter = Painter::new(self, times);
        let [body, trimmed] = ["body", "trimmed"].map(|part| self.source.key(part));
        // What it says above what it trims, then what it says under it.
        let mut said = 0..;
        let parts = parts.iter().zip(&sheets).filter_map(|(part, sheet)| {
            Some(match (part, sheet) {
                (Part::Toggle { shows }, _) => {
                    let inset = if self.is_designed() { EDGE } else { 0.0 };
                    self.toggle(*shows).self_start().ml(inset)
                }
                (Part::Says(_), Some(sheet)) => {
                    self.sheet(&painter, sheet, width).key(format!("{body}-{}", said.next()?))
                }
                (Part::Trimmed(_), Some(sheet)) => {
                    self.sheet(&painter, sheet, width).key(format!("{trimmed}-content"))
                }
                (_, None) => return None,
            })
        });
        let body = col().gap(space::SM).children(parts);
        let body = match fit {
            Fit::Fill => body.w_full(),
            Fit::Hug => body.w(widest.min(width)),
        };
        self.canvas(body, &painter).selection_group(true)
    }

    /// How much larger than written the page is drawn in `width`, and each of its `parts` that says
    /// anything laid out so.
    fn sheets<'b>(&self, parts: &[Part<'b>], width: f32, fit: Fit) -> (f32, Vec<Option<Layout<'b>>>) {
        let laid = |times: f32| -> Vec<Option<Layout<'b>>> {
            let ruler = Ruler::new(self, times);
            let of = |(n, part): (usize, &Part<'b>)| match part {
                Part::Says(blocks) | Part::Trimmed(blocks) => {
                    self.lay_out(blocks, &ruler, width / times, fit, [n == 0, n + 1 == parts.len()])
                }
                Part::Toggle { .. } => None,
            };
            parts.iter().enumerate().map(of).collect()
        };
        let sheets = laid(self.zoom);
        let widest = sheets.iter().flatten().map(|sheet| sheet.size[0] * self.zoom).fold(0.0, f32::max);
        if widest <= width + NEAR {
            return (self.zoom, sheets);
        }
        // As small as fits it, laid out again so that its text measures as it is drawn.
        let times = self.zoom * (width / widest).max(SMALLEST);
        (times, laid(times))
    }

    /// `blocks` laid out `width` across, with the page's room at its edges above and below only
    /// where they are its first and its last. `None` where they are nothing but room.
    fn lay_out<'b>(
        &self,
        blocks: &[&'b Block],
        ruler: &Ruler<'_, '_, H, S>,
        width: f32,
        fit: Fit,
        [is_first, is_last]: [bool; 2],
    ) -> Option<Layout<'b>> {
        let is_room = |block: &&Block| matches!(block, Block::Space(_));
        let from = blocks.iter().position(|block| !is_room(block))?;
        let to = blocks.iter().rposition(|block| !is_room(block))? + 1;
        let blocks = &blocks[if is_first { 0 } else { from }..if is_last { blocks.len() } else { to }];
        let canvas = &self.document.canvas;
        let (mut margin, mut padding) = match self.manner {
            Manner::Designed => (canvas.margin.map(|side| side.map_or(EDGE, Px::get)), canvas.padding.map(Px::get)),
            Manner::Read(_) => (Sides::default(), Sides::default()),
        };
        if !is_first {
            (margin.top, padding.top) = (0.0, 0.0);
        }
        if !is_last {
            (margin.bottom, padding.bottom) = (0.0, 0.0);
        }
        let page = ore_layout::Page { width, margin, padding, fit, manner: self.manner };
        Some(ore_layout::layout(blocks, &page, ruler))
    }

    /// `sheet` painted, scrolling sideways where it is wider than `width`.
    fn sheet(&self, painter: &Painter<'_, 'a, H, S>, sheet: &Layout<'_>, width: f32) -> El {
        let [across, down] = sheet.size.map(|length| length * painter.times);
        let painted = el().w(across).h(down).children(painter.fragments(&sheet.fragments, self.k.c.text_base));
        if across > width + NEAR { row().w_full().scroll_x().child(painted) } else { painted }
    }

    /// `body` on what the page is painted on: a designed one on its own canvas, or its colour
    /// scheme's.
    fn canvas(&self, body: El, painter: &Painter<'_, 'a, H, S>) -> El {
        if !self.is_designed() {
            return body;
        }
        painter.canvas(body.fill(self.k.c.page).clip_rounded(self.k.radius.md).radius(self.k.radius.md))
    }
}

/// How Ore sets words nobody designed, with `k`, as large as `scale` has them.
fn reading(k: &Kit, scale: TextScale) -> Reading {
    let set = |style: TextStyle| Type { size: style.size, line: style.line_height };
    Reading {
        scale: scale.length(1.0),
        body: set(prose::body(k, scale)),
        headings: std::array::from_fn(|n| set(prose::heading(k, n as u8 + 1, scale))),
        code: set(prose::preformatted(k, scale)),
        bold: Weight(prose::BOLD as u16),
        paragraph: prose::BLOCK_GAP,
        item: prose::ITEM_GAP,
        quote_line: prose::QUOTE_LINE,
        quote_indent: space::MD - prose::QUOTE_LINE,
        marker: scale.length(space::MD),
        marker_gap: space::SM,
    }
}
