//! A message's [`Document`] as the reader shows it, in Ore's type at the size the person reads at:
//! one selection from top to bottom, as a web page's text is, that copies as plain text with its
//! paragraphs apart.
//!
//! The body is keyed `reader-body-<message>`; each picture `reader-picture-<message>-<n>`, the
//! n-th in reading order, as [`Document::images`] lists them.

use std::cell::Cell;

use ore_core::MessageId;
use ore_core::document::{Block, Document, Href, Image, ImageSource, List, ListKind, Table, Text};
use ore_ui::prose::{self, TextScale};
use ore_ui::{Scheme, space};
use rune::{Align, Cursor, El, Link, LinkPaint, Span, TextStyle, Tx, col, el, hairline, rich, row, text};
use rune_kit::Kit;

use crate::{Picture, ReaderHost, links};

/// `message`'s `document`, keyed `reader-body-<id>`.
pub(crate) fn view<H: ReaderHost>(host: &H, message: MessageId, document: &Document, scheme: &Scheme) -> El {
    view_blocks(host, message, document, &document.blocks, scheme)
}

/// `blocks` of `message`'s `document`, as [`view`] shows the whole of it: what a chat's bubble
/// shows of it.
pub(crate) fn view_blocks<'b, H: ReaderHost>(
    host: &H,
    message: MessageId,
    document: &Document,
    blocks: impl IntoIterator<Item = &'b Block>,
    scheme: &Scheme,
) -> El {
    let page = Page {
        host,
        message,
        document,
        loads_remote_images: crate::loads_remote_images(host, message),
        pictures: Cell::new(0),
        scale: host.text_scale(),
        k: &scheme.kit,
    };
    page.blocks(blocks, Setting::default()).key(format!("reader-body-{}", message.0)).w_full().selection_group(true)
}

/// How the text of a block is set by what it sits in.
#[derive(Clone, Copy, Debug, Default)]
struct Setting {
    /// In a quote: muted, as what someone else wrote.
    quoted: bool,
    /// In a table's header cell: bold.
    strong: bool,
}

/// One message's document being drawn; its links and pictures call back into `H`.
struct Page<'a, H> {
    host: &'a H,
    message: MessageId,
    document: &'a Document,
    loads_remote_images: bool,
    /// How many pictures came before, in reading order: a picture's place keys it, as one
    /// source can show more than once.
    pictures: Cell<usize>,
    scale: TextScale,
    k: &'a Kit,
}

/// How far a picture has come, as drawn.
enum Shown<'a> {
    Ready(&'a rune::Image),
    /// On its way: its room is kept when its size is known.
    Waiting,
    /// Not to be shown: withheld from the web, missing, or broken. Its words stand in.
    Absent,
}

impl<H: ReaderHost> Page<'_, H> {
    fn blocks<'b>(&self, blocks: impl IntoIterator<Item = &'b Block>, setting: Setting) -> El {
        col().gap(prose::BLOCK_GAP).children(blocks.into_iter().map(|block| self.block(block, setting)))
    }

    fn block(&self, block: &Block, setting: Setting) -> El {
        let (k, scale) = (self.k, self.scale);
        match block {
            Block::Paragraph(text) => self.text(text, prose::body(k, scale), setting),
            Block::Heading(heading) => self.text(&heading.text, prose::heading(k, heading.level, scale), setting),
            // Set as written: a line too long for the pane scrolls rather than breaks.
            Block::Preformatted(text) => {
                row().w_full().scroll_x().child(self.text(text, prose::preformatted(k, scale), setting).nowrap())
            }
            Block::Quote(inner) => self.quote(inner, setting),
            Block::List(list) => self.list(list, setting),
            Block::Table(table) => self.table(table, setting),
            Block::Images(images) => row()
                .w_full()
                .flex_wrap()
                .gap(space::SM)
                .children(images.iter().filter_map(|image| self.picture(image))),
            Block::Rule => hairline(k.c.border_base).w_full(),
        }
    }

    /// Styled text with its links. A link reads as the text around it, underlined; pressing it
    /// goes through [`links::press`].
    fn text(&self, text: &Text, style: TextStyle, setting: Setting) -> El {
        let c = &self.k.c;
        let ink = if setting.quoted { c.text_muted } else { c.text_base };
        let style = if setting.strong { TextStyle { weight: prose::BOLD, ..style } } else { style };
        let mut spans = Vec::with_capacity(text.styles().len() + text.links().len());
        let mut strikes = Vec::new();
        for styled in text.styles() {
            let (range, style) = (&styled.range, styled.style);
            let mut span = Span::new(range.start, range.end);
            if style.bold {
                span = span.bold();
            }
            if style.italic {
                span = span.italic();
            }
            if style.underline {
                span = span.underline(ink);
            }
            if style.code {
                span = span.mono().bg(c.surface_weak, space::XS / 2.0);
            }
            if style.strike {
                strikes.push((range.start, range.end, None));
            }
            spans.push(span);
        }
        spans.extend(
            text.links().iter().map(|link| Span::new(link.range.start, link.range.end).underline(c.border_strong)),
        );

        let mut element = rich(text.content().to_owned(), spans)
            .font(style)
            .color(ink)
            .selectable(true)
            .copy_breaks(2, 2)
            .strikes(strikes);
        if text.links().is_empty() {
            return element;
        }
        for link in text.links() {
            let href = link.href.as_str();
            element = element
                .link(Link::new(link.range.clone(), href).href(href).help(href).hover(LinkPaint::new().underline(ink)));
        }
        let message = self.message;
        // Each link's id is its address, which reads back as the same link.
        element.on_link(move |host: &mut H, id: &str, tx: &mut Tx| {
            if let Some(href) = Href::parse(id) {
                links::press(host, message, &href, tx);
            }
        })
    }

    /// What someone else wrote, muted, beside a line.
    fn quote(&self, inner: &[Block], setting: Setting) -> El {
        row()
            .w_full()
            .gap(space::MD - prose::QUOTE_LINE)
            .child(el().w(prose::QUOTE_LINE).radius(prose::QUOTE_LINE / 2.0).fill(self.k.c.border_base))
            .child(self.blocks(inner, Setting { quoted: true, ..setting }).grow(1.0).shrink())
    }

    /// Items beside their bullets or numbers, which line up on their right edge. A marker isn't
    /// part of the selection, but an item copies with its own in front.
    fn list(&self, list: &List, setting: Setting) -> El {
        let (k, scale) = (self.k, self.scale);
        let markers: Vec<String> = match list.kind {
            ListKind::Bullets => vec!["•".to_owned(); list.items.len()],
            ListKind::Numbers { start } => {
                (0..list.items.len()).map(|n| format!("{}.", u64::from(start) + n as u64)).collect()
            }
        };
        let widest = markers.iter().map(|marker| marker.chars().count()).max().unwrap_or(1);
        let marker_width = scale.length(space::MD.max(widest as f32 * space::SM));
        let items = list.items.iter().zip(markers).map(|(item, marker)| {
            let blocks = col().gap(prose::BLOCK_GAP).children(item.iter().enumerate().map(|(n, block)| match block {
                Block::Paragraph(text) if n == 0 => {
                    self.text(text, prose::body(k, scale), setting).copy_prefix(format!("{marker} "))
                }
                _ => self.block(block, setting),
            }));
            row()
                .w_full()
                .items_start()
                .gap(space::SM)
                .child(text(marker).font(prose::body(k, scale)).color(k.c.text_muted).w(marker_width).align(Align::End))
                .child(blocks.grow(1.0).shrink())
        });
        col().gap(prose::ITEM_GAP).children(items)
    }

    /// A table of data: its cells as wide as the columns they span, its rows apart by a line.
    /// Each column's text starts at the column's edge, so the first lines up with the text
    /// around the table; room after each cell keeps the columns apart.
    fn table(&self, table: &Table, setting: Setting) -> El {
        let c = &self.k.c;
        let columns = table.columns().max(1) as f32;
        let mut rows = col().w_full();
        for (n, cells) in table.rows.iter().enumerate() {
            if n > 0 {
                rows = rows.child(hairline(c.border_muted).w_full());
            }
            let cells = cells.iter().map(|cell| {
                self.blocks(&cell.blocks, Setting { strong: cell.header, ..setting })
                    .w_frac(f32::from(cell.span) / columns)
                    .pr(space::SM)
                    .py(space::XS)
            });
            rows = rows.child(row().w_full().children(cells));
        }
        rows
    }

    /// A picture at the width its page gave it, or its own, never wider than the pane; `None`
    /// when there is nothing to show for it yet.
    fn picture(&self, image: &Image) -> Option<El> {
        let place = self.pictures.replace(self.pictures.get() + 1);
        let k = self.k;
        let c = &k.c;
        let shown = match self.document.source(image.source) {
            None => Shown::Absent,
            Some(ImageSource::Remote(_)) if !self.loads_remote_images => Shown::Absent,
            Some(_) => match self.host.picture(self.message, image.source) {
                Picture::Loaded(picture) if picture.error().is_some() => Shown::Absent,
                Picture::Loaded(picture) if picture.is_ready() => Shown::Ready(picture),
                Picture::Loaded(_) | Picture::Pending => Shown::Waiting,
                Picture::Unavailable => Shown::Absent,
            },
        };
        let declared = image.width.map(|width| width as f32);
        let element = match shown {
            Shown::Ready(picture) => {
                let width = declared.or_else(|| picture.intrinsic_size().map(|[width, _]| width));
                let element = el().pixels(picture.pixels()).w_full().role("img").label(image.alt.clone());
                match width {
                    Some(width) => element.max_w(width),
                    None => element,
                }
            }
            Shown::Waiting => {
                let (width, height) = (declared?, image.height? as f32);
                el().w_full().max_w(width).aspect_ratio(width / height).radius(k.radius.sm).fill(c.surface_weak)
            }
            Shown::Absent if image.alt.is_empty() => return None,
            Shown::Absent => {
                let words = row()
                    .px(space::SM)
                    .py(space::XS)
                    .radius(k.radius.sm)
                    .border(1.0, c.border_muted)
                    .child(text(image.alt.clone()).font(k.ty.small).color(c.text_muted).wrap().shrink());
                match declared {
                    Some(width) => words.max_w(width),
                    None => words,
                }
            }
        };
        let element = element.key(format!("reader-picture-{}-{place}", self.message.0));
        Some(match &image.link {
            Some(href) => self.pressable(element, image, href),
            None => element,
        })
    }

    /// A picture that is a link: pressing it goes where the link does, through
    /// [`links::press`], as a link in the text does.
    fn pressable(&self, element: El, image: &Image, href: &Href) -> El {
        let message = self.message;
        let target = href.clone();
        let name = if image.alt.is_empty() { href.to_string() } else { image.alt.clone() };
        element
            .role("link")
            .label(name)
            .help(href.as_str())
            .cursor(Cursor::Pointer)
            .on_press_tx(move |host: &mut H, tx: &mut Tx| links::press(host, message, &target, tx))
    }
}
