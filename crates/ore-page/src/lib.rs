//! A mail page drawn as Ore draws it: a [`Document`] as one selection from top to bottom, as a
//! web page's text is, that copies as plain text with its paragraphs apart. The reader draws each
//! message's body with it, and the composer the message an answer encloses.
//!
//! What the page designed is drawn as designed: its boxes in their colours, frames, room, widths
//! and alignment, side by side where it put them side by side, its tables on their grid, and its
//! text in the colours and sizes it chose. What it leaves unset is Ore's reading look: Ore's type
//! at the size the person reads at ([`TextScale`]), the ink of the page it is on, a paragraph's
//! room between blocks, and lists and quotes as Ore sets them.
//!
//! A page is drawn as the window reads it ([`shown`]): one that reads in both colour schemes, in
//! the window's, with its own styles for it. Its colours were chosen for its colour scheme, so it
//! is drawn on that scheme's page in either appearance ([`Scheme::pages`]): a page that sets
//! colours without saying was made for a white one. A page that sets no colour takes the window's.
//!
//! What a reply quotes of the conversation and the signature its sender closes with can be
//! trimmed, as Gmail trims them ([`ore_core::document::fresh`]): three dots on a quiet pill stand
//! where they were, and show them there, and hide them again ([`view`]).
//!
//! Which page it is, and what the host knows of it, is its [`Source`]: its keys (the body keyed
//! `<source>`'s `body`, each picture `<picture>-<n>`, the n-th in reading order, as
//! [`Document::images`] lists them), its pictures, and what pressing a link or asking for a
//! picture's menu does.

#![forbid(unsafe_code)]

mod boxes;
mod lists;
mod pictures;
mod tables;
mod text;
mod trimmed;

use std::borrow::Cow;
use std::cell::Cell;

use ore_core::document::{
    self, Alignment, Block, ColorScheme, Document, Fresh, Href, ImageSource, Length, Look, Side, SourceId, Space, fresh,
};
use ore_ui::prose::{self, TextScale};
use ore_ui::{Scheme, space};
use rune::{Align, Color, El, PointerPress, TextStyle, Tx, col, el, hairline, row};
use rune_kit::Kit;

use boxes::Sizing;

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

    /// The person pressed a link to `href` on the page, read in a `window` of that colour scheme.
    fn follow(self, _host: &mut H, _window: ColorScheme, _href: &Href, _tx: &mut Tx) {}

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

/// `source`'s `document` as the window drawn with `scheme` reads it, in type at `scale`, keyed
/// by the source's `body`: whole, but for what it trims, which shows under its toggle while the
/// person asks.
pub fn view<H: 'static, S: Source<H>>(
    host: &H,
    source: S,
    document: &Document,
    scheme: &Scheme,
    scale: TextScale,
) -> El {
    let shown = shown(document, &scheme.kit);
    let said = fresh(shown);
    if said.is_trimmed() {
        view_fresh(host, source, shown, &said, scheme, scale)
    } else {
        view_blocks(host, source, shown, &shown.blocks, scheme, scale)
    }
}

/// `document` as the window drawn with `k` reads it: in the window's colour scheme, where the page
/// reads in both.
pub fn shown<'d>(document: &'d Document, k: &Kit) -> &'d Document {
    document.in_window(window(k))
}

/// The colour scheme of the window drawn with `k`.
pub fn window(k: &Kit) -> ColorScheme {
    if k.dark { ColorScheme::Dark } else { ColorScheme::Light }
}

/// `blocks` of `document`, `source`'s page as [`shown`] reads it, as [`view`] shows the whole of
/// it: what a chat's bubble shows of it while brief, or a page shown untrimmed. Room at either end
/// of them is left out: they start and end at the body's edges.
pub fn view_blocks<'b, H: 'static, S: Source<H>>(
    host: &H,
    source: S,
    document: &Document,
    blocks: impl IntoIterator<Item = &'b Block>,
    scheme: &Scheme,
    scale: TextScale,
) -> El {
    let page = Page::of(host, source, document, scheme, scale);
    page.body(page.part(blocks).unwrap_or_else(col))
}

/// `said`, what `source`'s page `document` says itself as [`shown`] reads it, and where it trims
/// what it quotes and its signature, the toggle that shows them there.
pub fn view_fresh<H: 'static, S: Source<H>>(
    host: &H,
    source: S,
    document: &Document,
    said: &Fresh<'_>,
    scheme: &Scheme,
    scale: TextScale,
) -> El {
    let page = Page::of(host, source, document, scheme, scale);
    page.body(page.fresh(said))
}

/// What a block takes from the boxes it sits in.
#[derive(Clone, Copy, Debug)]
struct Setting {
    /// The ink of text the page gives no colour: the theme's, or muted in a quote.
    ink: Color,
    /// Where lines of text sit across, and with [`Alignment::boxes`] the boxes among them.
    alignment: Alignment,
    /// How wide the page made the column the blocks are in, in its points, as the widths it set
    /// around them say: what a share of the column is a share of, as on the web. `None` where no
    /// width says, the column being as wide as the reader's.
    room: Option<f32>,
}

impl Setting {
    /// The setting of a document's own blocks, drawn with `k`.
    fn of(k: &Kit) -> Self {
        Self { ink: k.c.text_base, alignment: Alignment::default(), room: None }
    }

    /// The setting inside a box that looks like `look`: its own alignment, once it sets one.
    fn within(self, look: &Look) -> Self {
        Self { alignment: look.alignment.unwrap_or(self.alignment), ..self }
    }

    /// The setting of the blocks in a box of `look` that `sizing` sizes: in the room it leaves
    /// inside, where its width is known.
    fn inside(self, look: &Look, sizing: Sizing) -> Self {
        Self { room: sizing.width(self.room).map(|width| boxes::room_inside(look, width)), ..self }
    }

    /// The setting of blocks set `by` points in from the column's edge, as a list's items and a
    /// quote are.
    fn indented(self, by: f32) -> Self {
        Self { room: self.room.map(|room| (room - by).max(0.0)), ..self }
    }
}

/// One page being drawn; its links and pictures call back into `H` through its source.
struct Page<'a, H, S> {
    host: &'a H,
    source: S,
    /// The page as the window reads it.
    document: &'a Document,
    /// The colour scheme of the window it is drawn in, which read it so.
    window: ColorScheme,
    loads_remote_images: bool,
    /// How many pictures came before, in reading order: a picture's place keys it, as one
    /// source can show more than once.
    pictures: Cell<usize>,
    scale: TextScale,
    k: &'a Kit,
}

impl<'a, H: 'static, S: Source<H>> Page<'a, H, S> {
    /// `source`'s page `document`, as the window drawn with `scheme` reads it, in type at `scale`:
    /// on the page of the colour scheme it was designed for, else in the window's.
    fn of(host: &'a H, source: S, document: &'a Document, scheme: &'a Scheme, scale: TextScale) -> Self {
        let k = match document.color_scheme() {
            Some(ColorScheme::Light) => &*scheme.pages.light,
            Some(ColorScheme::Dark) => &*scheme.pages.dark,
            None => &scheme.kit,
        };
        Self {
            host,
            source,
            document,
            window: window(&scheme.kit),
            loads_remote_images: source.loads_remote_images(host),
            pictures: Cell::new(0),
            scale,
            k,
        }
    }

    /// `content`, what the page shows, as a body shows: keyed, as far from its edge
    /// as a browser keeps a page's body when the page is designed, and one selection.
    fn body(&self, content: El) -> El {
        let body = content.key(self.source.key("body")).w_full();
        let body = if self.document.color_scheme().is_some() {
            body.padding(space::SM).radius(self.k.radius.md).fill(self.k.c.page)
        } else {
            body
        };
        body.selection_group(true)
    }

    /// `blocks` one under another without the room at either end of them: they start and end at
    /// the edges of what holds them. `None` when that leaves nothing.
    fn part<'b>(&self, blocks: impl IntoIterator<Item = &'b Block>) -> Option<El> {
        let mut blocks: Vec<&Block> = blocks.into_iter().collect();
        let room = |block: &&Block| matches!(block, Block::Space(_));
        while blocks.last().is_some_and(room) {
            blocks.pop();
        }
        let first = blocks.iter().position(|block| !room(block))?;
        Some(self.blocks(blocks.drain(first..), Setting::of(self.k)).w_full())
    }
}

impl<H: 'static, S: Source<H>> Page<'_, H, S> {
    /// `blocks` one under another, as far apart as the room between them says.
    fn blocks<'b>(&self, blocks: impl IntoIterator<Item = &'b Block>, setting: Setting) -> El {
        self.stacked(col(), blocks, setting)
    }

    /// `element`, a column, with `blocks` one under another in it, a picture too wide for the line
    /// it stands in on a line of its own. Text that touches the text beside it copies as its next
    /// line, as a page's lines do; room between copies as a paragraph's blank line.
    fn stacked<'b>(&self, element: El, blocks: impl IntoIterator<Item = &'b Block>, setting: Setting) -> El {
        let blocks: Vec<Cow<'b, Block>> = blocks.into_iter().flat_map(|block| self.apart(block, setting)).collect();
        let breaks = |beside: Option<&Cow<'b, Block>>| match beside.map(AsRef::as_ref) {
            Some(Block::Paragraph(_) | Block::Heading(_)) => 1,
            _ => 2,
        };
        element.children(blocks.iter().enumerate().filter_map(|(n, block)| {
            let element = self.block(block, setting)?;
            Some(match block.as_ref() {
                Block::Paragraph(_) | Block::Heading(_) => {
                    let before = n.checked_sub(1).and_then(|before| blocks.get(before));
                    element.copy_breaks(breaks(before), breaks(blocks.get(n + 1)))
                }
                _ => element,
            })
        }))
    }

    /// `block`, or `None` when it shows nothing: a picture that can't be shown and has no words.
    fn block(&self, block: &Block, setting: Setting) -> Option<El> {
        let (k, scale) = (self.k, self.scale);
        Some(match block {
            Block::Paragraph(text) => self.text(text, prose::body(k, scale), setting),
            // A heading's size and leading, its words' weight: bold where the page left it so.
            Block::Heading(heading) => {
                let style =
                    TextStyle { weight: prose::body(k, scale).weight, ..prose::heading(k, heading.level, scale) };
                self.text(&heading.text, style, setting)
            }
            // Set as written: a line too long for the pane scrolls rather than breaks.
            Block::Preformatted(text) => {
                row().w_full().scroll_x().child(self.text(text, prose::preformatted(k, scale), setting).nowrap())
            }
            Block::Quote(inner) => self.quote(inner, setting),
            Block::List(list) => self.list(list, setting),
            Block::Table(table) => self.table(table, setting),
            Block::Inline(atoms) => self.inline(atoms, setting),
            Block::Image(image) => placed(self.picture(image, setting)?, &image.look, setting, true),
            Block::Rule => hairline(k.c.border_base).w_full(),
            Block::Frame(frame) => self.frame(frame, setting),
            Block::Row(boxes) => self.row(boxes, setting),
            Block::Space(space) => el().h(room(*space)),
        })
    }
}

/// How tall the room `space` keeps is: what the page set, and a paragraph's room at least where
/// it fell back on the reader's.
fn room(space: Space) -> f32 {
    let paragraph = if space.paragraph { prose::BLOCK_GAP } else { 0.0 };
    space.px.get().max(paragraph)
}

/// `element` placed across the column it is in by `look`: as its margins place it when it is
/// `narrow`, narrower than the column can be (`auto` on both sides centres it, on the left alone
/// puts it at the right), else where the boxes around it are aligned; a box as wide as the
/// column fills it, its margins aside.
fn placed(element: El, look: &Look, setting: Setting, narrow: bool) -> El {
    use document::Margin::{Auto, Px};
    let mut element = element;
    if let Px(left) = look.margin_left {
        element = element.ml(left.get());
    }
    if let Px(right) = look.margin_right {
        element = element.mr(right.get());
    }
    if !narrow {
        return element;
    }
    match (look.margin_left, look.margin_right) {
        (Auto, Auto) => element.self_center(),
        (Auto, _) => element.self_end(),
        (_, Auto) => element.self_start(),
        _ if setting.alignment.boxes => match setting.alignment.side {
            Side::Left => element.self_start(),
            Side::Center => element.self_center(),
            Side::Right => element.self_end(),
        },
        _ => element,
    }
}

/// Where lines sit across their box, as Rune aligns text.
fn align(side: Side) -> Align {
    match side {
        Side::Left => Align::Start,
        Side::Center => Align::Center,
        Side::Right => Align::End,
    }
}

/// A page's colour as Rune paints it: its sRGB channels in linear light.
fn paint(color: document::Color) -> Color {
    let channel = |value: u8| rune::color::srgb_decode(f32::from(value) / 255.0);
    Color { r: channel(color.r), g: channel(color.g), b: channel(color.b), a: f32::from(color.a) / 255.0 }
}

/// How round a box's corners are drawn, top left first: as the page set them, a share of its
/// shorter `side` for a percentage. With that side unknown, half or more draws the box's ends
/// fully round and less draws square, there being nothing to take the share of.
fn corners(look: &Look, side: Option<f32>) -> [f32; 4] {
    /// Rounder than any box is tall: Rune draws the most a corner can be, a semicircle.
    const ROUND: f32 = 100_000.0;
    look.radius.map(|corner| match corner {
        Length::Px(px) => px.get(),
        Length::Percent(_) => {
            let share = corner.fraction().unwrap_or(0.0);
            match side {
                Some(side) => share * side,
                None if share >= 0.5 => ROUND,
                None => 0.0,
            }
        }
    })
}
