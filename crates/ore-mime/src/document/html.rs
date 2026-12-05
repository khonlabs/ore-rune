//! HTML as a [`Document`]: the page's structure and emphasis kept, its design left out.
//!
//! The page is read as a browser builds it where that changes what shows: a start tag implies the
//! end of the paragraph, list item, cell or row it can't sit in, an end tag closes every element
//! opened inside its own, and an element hidden from view hides everything in it. A `div` sits on
//! lines of its own and a `p` is set apart from what is around it, so mail written either way
//! keeps its spacing. Tables that lay a page out are read cell by cell; only a table of data
//! stays a table.

use std::collections::HashMap;

use ore_core::document::{
    Block, Cell, Document, Heading, Href, Image, ImageSource, List, ListKind, SourceId, Style, Table,
};

use super::css::{self, Declared};
use super::flow::Flow;
use super::tokens::{Tag, Token, Tokens};
use super::{MAX_COLUMNS, MAX_IMAGES, MAX_NESTING};
use crate::content_id;
use crate::entities;
use crate::headers::percent_decoded;
use crate::safety::single_line;
use crate::transfer;

/// The most open elements a start tag looks through for the one it implies the end of: enough for
/// any page, and a bound on the work however deep a crafted one nests.
const IMPLIED_END_REACH: usize = 32;

/// Elements whose content never shows: drawings, media, embedded objects and form pickers.
const INERT: &[&str] =
    &["svg", "math", "object", "applet", "video", "audio", "canvas", "select", "datalist", "template", "map"];

/// Elements with no content and no end tag.
const VOID: &[&str] = &[
    "area", "base", "basefont", "bgsound", "br", "col", "embed", "frame", "hr", "image", "img", "input", "keygen",
    "link", "meta", "param", "source", "track", "wbr",
];

/// Elements that sit on lines of their own, and those of quotes, lists and tables when they can't
/// be one (nested too deep, or out of place).
const LINES: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "caption",
    "center",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "header",
    "hgroup",
    "legend",
    "li",
    "main",
    "menu",
    "nav",
    "ol",
    "search",
    "section",
    "summary",
    "table",
    "td",
    "th",
    "tr",
    "ul",
];

/// Start tags that end an open paragraph.
const ENDS_PARAGRAPH: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "center",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "hr",
    "li",
    "listing",
    "main",
    "menu",
    "nav",
    "ol",
    "p",
    "pre",
    "search",
    "section",
    "summary",
    "table",
    "ul",
];

/// `html` as a document.
pub(crate) fn document(html: &str) -> Document {
    let mut builder = Builder::default();
    for token in Tokens::new(html) {
        match token {
            Token::Start(tag) => builder.start(&tag),
            Token::End(name) => builder.end(&name),
            Token::Text(text) => builder.text(text),
        }
    }
    builder.finish()
}

/// What an open element does to the document, undone when it closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Nothing beyond the style of its text.
    Inline,
    /// Sits on lines of its own (`div`).
    Line,
    /// Set apart from what is around it (`p`).
    Paragraph,
    Heading,
    Preformatted,
    Quote,
    List,
    Item,
    Table,
    Row,
    Cell,
    Caption,
    Link,
    /// Shows nowhere, with everything inside it.
    Hidden,
}

#[derive(Debug)]
struct Open {
    name: String,
    kind: Kind,
    /// The style of the text inside it.
    style: Style,
    keeps_whitespace: bool,
}

/// What blocks go into while an element that gathers them is open.
#[derive(Debug)]
enum Container {
    /// A quote's blocks, or a caption's.
    Blocks(Vec<Block>),
    List {
        kind: ListKind,
        items: Vec<Vec<Block>>,
    },
    Table {
        table: Table,
        caption: Vec<Block>,
        nested: bool,
    },
}

impl Container {
    /// Where the next block goes: the last item or cell, made when there is none yet.
    fn blocks(&mut self) -> &mut Vec<Block> {
        match self {
            Self::Blocks(blocks) => blocks,
            Self::List { items, .. } => {
                if items.is_empty() {
                    items.push(Vec::new());
                }
                let last = items.len() - 1;
                &mut items[last]
            }
            Self::Table { table, .. } => {
                if table.rows.is_empty() {
                    table.rows.push(Vec::new());
                }
                let row = table.rows.len() - 1;
                let cells = &mut table.rows[row];
                if cells.is_empty() {
                    cells.push(Cell { blocks: Vec::new(), header: false, span: 1 });
                }
                let cell = cells.len() - 1;
                &mut cells[cell].blocks
            }
        }
    }
}

/// How the paragraph being written becomes a block.
#[derive(Clone, Copy, Debug)]
enum TextKind {
    Heading(u8),
    Preformatted,
}

#[derive(Debug, Default)]
struct Builder {
    flow: Flow,
    open: Vec<Open>,
    /// How many elements of each name are open, so an end tag with nothing to close costs nothing.
    open_names: HashMap<String, usize>,
    root: Vec<Block>,
    containers: Vec<Container>,
    text_kinds: Vec<TextKind>,
    /// How many open elements hide what is in them.
    hidden: usize,
    /// The last block is a row of pictures with nothing written after it: the next picture joins it.
    image_row: bool,
    /// Just after `<pre>`, whose first line break is not part of its text.
    pre_started: bool,
    /// Where the pictures come from, each once, and the place of each in that list.
    sources: Vec<ImageSource>,
    source_ids: HashMap<ImageSource, SourceId>,
}

impl Builder {
    fn start(&mut self, tag: &Tag) {
        let name = tag.name.as_ref();
        self.pre_started = false;
        self.end_implied_by(name);
        let void = VOID.contains(&name);
        if self.hidden > 0 {
            if !void {
                self.push(name, Kind::Inline);
            }
            return;
        }
        let declared = tag.attribute("style").map(Declared::read).unwrap_or_default();
        if declared.hidden || tag.attribute("hidden").is_some() || INERT.contains(&name) {
            if !void {
                self.hidden += 1;
                self.push(name, Kind::Hidden);
            }
            return;
        }
        match name {
            "br" => return self.line_break(),
            "hr" => {
                self.flush();
                return self.target().push(Block::Rule);
            }
            "img" | "image" => return self.image(tag, &declared),
            _ if void => return,
            _ => {}
        }

        let kind = self.open_structure(name, tag, &declared);
        let style = self.style_inside(name, &declared);
        let keeps_whitespace = declared.keeps_whitespace.unwrap_or_else(|| {
            name == "pre" || name == "listing" || self.open.last().is_some_and(|o| o.keeps_whitespace)
        });
        self.open.push(Open { name: name.to_owned(), kind, style, keeps_whitespace });
        self.count_open(name);
        self.pre_started = kind == Kind::Preformatted;
    }

    /// Starts what `name` opens in the document, and says what closing it will undo.
    fn open_structure(&mut self, name: &str, tag: &Tag, declared: &Declared) -> Kind {
        let room = self.containers.len() < MAX_NESTING;
        let in_table = matches!(self.containers.last(), Some(Container::Table { .. }));
        match name {
            "p" if declared.no_vertical_margin || is_outlook_paragraph(tag) => self.open_line(),
            "p" => {
                self.flush();
                Kind::Paragraph
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                self.text_kinds.push(TextKind::Heading(name.as_bytes()[1] - b'0'));
                Kind::Heading
            }
            "pre" | "listing" => {
                self.flush();
                self.text_kinds.push(TextKind::Preformatted);
                Kind::Preformatted
            }
            "blockquote" if room => {
                self.flush();
                self.containers.push(Container::Blocks(Vec::new()));
                Kind::Quote
            }
            "ul" | "ol" | "menu" | "dir" if room => {
                self.flush();
                let kind = match name {
                    "ol" => ListKind::Numbers { start: number(tag.attribute("start")).unwrap_or(1) },
                    _ => ListKind::Bullets,
                };
                self.containers.push(Container::List { kind, items: Vec::new() });
                Kind::List
            }
            "li" if matches!(self.containers.last(), Some(Container::List { .. })) => {
                self.flush();
                if let Some(Container::List { items, .. }) = self.containers.last_mut() {
                    items.push(Vec::new());
                }
                Kind::Item
            }
            "table" if room => {
                self.flush();
                if let Some(Container::Table { nested, .. }) =
                    self.containers.iter_mut().rev().find(|c| matches!(c, Container::Table { .. }))
                {
                    *nested = true;
                }
                self.containers.push(Container::Table { table: Table::default(), caption: Vec::new(), nested: false });
                Kind::Table
            }
            "tr" if in_table => {
                self.flush();
                if let Some(Container::Table { table, .. }) = self.containers.last_mut() {
                    table.rows.push(Vec::new());
                }
                Kind::Row
            }
            "td" | "th" if in_table => {
                self.flush();
                let span = number(tag.attribute("colspan")).filter(|&n| n >= 1).unwrap_or(1).min(MAX_COLUMNS as u32);
                if let Some(Container::Table { table, .. }) = self.containers.last_mut() {
                    if table.rows.is_empty() {
                        table.rows.push(Vec::new());
                    }
                    let row = table.rows.len() - 1;
                    table.rows[row].push(Cell { blocks: Vec::new(), header: name == "th", span: span as u16 });
                }
                Kind::Cell
            }
            "caption" if in_table => {
                self.flush();
                self.containers.push(Container::Blocks(Vec::new()));
                Kind::Caption
            }
            "a" => match tag.attribute("href").and_then(Href::parse) {
                Some(href) => {
                    self.flow.open_link(href);
                    Kind::Link
                }
                None => Kind::Inline,
            },
            _ if LINES.contains(&name) => self.open_line(),
            _ => Kind::Inline,
        }
    }

    fn open_line(&mut self) -> Kind {
        self.end_line();
        Kind::Line
    }

    /// The style of the text inside an element: its parent's, changed by what it is and what its
    /// `style` attribute says.
    fn style_inside(&self, name: &str, declared: &Declared) -> Style {
        let mut style = self.open.last().map_or_else(Style::default, |open| open.style);
        match name {
            "b" | "strong" => style.bold = true,
            "i" | "em" | "cite" | "var" | "dfn" => style.italic = true,
            "u" | "ins" => style.underline = true,
            "s" | "strike" | "del" => style.strike = true,
            "code" | "kbd" | "samp" | "tt" => style.code = true,
            _ => {}
        }
        style.bold = declared.bold.unwrap_or(style.bold);
        style.italic = declared.italic.unwrap_or(style.italic);
        style.underline = declared.underline.unwrap_or(style.underline);
        style.strike = declared.strike.unwrap_or(style.strike);
        style
    }

    fn end(&mut self, name: &str) {
        self.pre_started = false;
        // `</br>` is read as `<br>`, and `</p>` with no paragraph open as an empty one.
        if self.hidden == 0 && name == "br" {
            return self.line_break();
        }
        if self.open_names.get(name).copied().unwrap_or(0) > 0 {
            self.close_through(name);
        } else if self.hidden == 0 && name == "p" {
            self.flush();
        }
    }

    fn text(&mut self, raw: &str) {
        if self.hidden > 0 {
            return;
        }
        let decoded = entities::decode(raw);
        let mut text = decoded.as_ref();
        if std::mem::take(&mut self.pre_started) {
            text = text.strip_prefix("\r\n").or_else(|| text.strip_prefix(['\n', '\r'])).unwrap_or(text);
        }
        let (style, keeps_whitespace) =
            self.open.last().map_or((Style::default(), false), |o| (o.style, o.keeps_whitespace));
        self.flow.push(text, style, keeps_whitespace);
        if self.flow.has_text() {
            self.image_row = false;
        }
    }

    /// A picture, unless it is a tracking pixel or spacer, or shows nothing this reader can load.
    fn image(&mut self, tag: &Tag, declared: &Declared) {
        let size = |declared: Option<f32>, attribute: &str| {
            declared.or_else(|| tag.attribute(attribute).and_then(css::length))
        };
        let (width, height) = (size(declared.width, "width"), size(declared.height, "height"));
        if width.is_some_and(|w| w <= 2.0) || height.is_some_and(|h| h <= 2.0) {
            return;
        }
        let Some(source) = tag.attribute("src").and_then(image_source).and_then(|source| self.source_id(source)) else {
            return;
        };
        let alt = tag.attribute("alt").map(|alt| single_line(alt).split_whitespace().collect::<Vec<_>>().join(" "));
        let image = Image {
            source,
            alt: alt.unwrap_or_default(),
            width: width.map(|w| w.round() as u32),
            height: height.map(|h| h.round() as u32),
            link: self.flow.link().cloned(),
        };
        if self.flow.has_text() {
            self.flush();
        }
        let joins_row = self.image_row;
        let target = self.target();
        match target.last_mut() {
            Some(Block::Images(row)) if joins_row => row.push(image),
            _ => target.push(Block::Images(vec![image])),
        }
        self.image_row = true;
    }

    /// The place of `source` among the document's sources, added there the first time it shows;
    /// `None` once [`MAX_IMAGES`] others have.
    fn source_id(&mut self, source: ImageSource) -> Option<SourceId> {
        if let Some(&id) = self.source_ids.get(&source) {
            return Some(id);
        }
        if self.sources.len() >= MAX_IMAGES {
            return None;
        }
        let id = SourceId(self.sources.len() as u32);
        self.sources.push(source.clone());
        self.source_ids.insert(source, id);
        Some(id)
    }

    /// Ends what the start tag `name` can't sit inside: an open paragraph, list item, cell or row,
    /// or a link when another starts.
    fn end_implied_by(&mut self, name: &str) {
        let implied = match name {
            "a" if self.open_names.get("a").copied().unwrap_or(0) > 0 => return self.close_through("a"),
            "li" => self.implied(&["li"], |kind| {
                !matches!(kind, Kind::List | Kind::Table | Kind::Row | Kind::Cell | Kind::Quote)
            }),
            "dd" | "dt" => self.implied(&["dd", "dt"], |kind| {
                matches!(kind, Kind::Inline | Kind::Link | Kind::Hidden | Kind::Paragraph)
            }),
            "td" | "th" => self.implied(&["td", "th"], |kind| !matches!(kind, Kind::Row | Kind::Table | Kind::Caption)),
            "tr" | "tbody" | "thead" | "tfoot" => {
                self.implied(&["tr"], |kind| !matches!(kind, Kind::Table | Kind::Caption))
            }
            _ if ENDS_PARAGRAPH.contains(&name) => {
                self.implied(&["p"], |kind| matches!(kind, Kind::Inline | Kind::Link | Kind::Hidden))
            }
            _ => None,
        };
        if let Some(index) = implied {
            while self.open.len() > index {
                self.close_last();
            }
        }
    }

    /// Where the open element named one of `names` is, when it is among the nearest
    /// [`IMPLIED_END_REACH`] and only elements of a kind `through` lets past are open inside it.
    fn implied(&self, names: &[&str], through: impl Fn(Kind) -> bool) -> Option<usize> {
        for (index, open) in self.open.iter().enumerate().rev().take(IMPLIED_END_REACH) {
            if names.contains(&open.name.as_str()) {
                return Some(index);
            }
            if !through(open.kind) {
                return None;
            }
        }
        None
    }

    /// Closes every element opened inside the innermost open `name`, then it.
    fn close_through(&mut self, name: &str) {
        while let Some(open) = self.open.last() {
            let done = open.name == name;
            self.close_last();
            if done {
                break;
            }
        }
    }

    fn close_last(&mut self) {
        let Some(open) = self.open.pop() else { return };
        if let Some(count) = self.open_names.get_mut(&open.name) {
            *count = count.saturating_sub(1);
        }
        match open.kind {
            Kind::Inline => {}
            Kind::Hidden => self.hidden -= 1,
            Kind::Line => self.end_line(),
            Kind::Paragraph | Kind::Item | Kind::Row | Kind::Cell => self.flush(),
            Kind::Heading | Kind::Preformatted => {
                self.flush();
                self.text_kinds.pop();
            }
            Kind::Link => self.flow.close_link(),
            Kind::Quote => {
                self.flush();
                if let Some(Container::Blocks(blocks)) = self.containers.pop()
                    && !blocks.is_empty()
                {
                    self.target().push(Block::Quote(blocks));
                }
            }
            Kind::Caption => {
                self.flush();
                if let Some(Container::Blocks(blocks)) = self.containers.pop() {
                    match self.containers.last_mut() {
                        Some(Container::Table { caption, .. }) => caption.extend(blocks),
                        _ => self.target().extend(blocks),
                    }
                }
            }
            Kind::List => {
                self.flush();
                if let Some(Container::List { kind, mut items }) = self.containers.pop() {
                    items.retain(|item| !item.is_empty());
                    if !items.is_empty() {
                        self.target().push(Block::List(List { kind, items }));
                    }
                }
            }
            Kind::Table => {
                self.flush();
                if let Some(Container::Table { table, caption, nested }) = self.containers.pop() {
                    self.place_table(table, caption, nested);
                }
            }
        }
    }

    /// A table of data stays a table; one that lays the page out gives up its cells' blocks in
    /// reading order. A caption shows above it either way.
    fn place_table(&mut self, mut table: Table, caption: Vec<Block>, nested: bool) {
        table.rows.retain(|row| !row.is_empty());
        let target = self.target();
        target.extend(caption);
        if holds_data(&table, nested) {
            target.push(Block::Table(table));
        } else {
            target.extend(table.rows.into_iter().flatten().flat_map(|cell| cell.blocks));
        }
    }

    fn push(&mut self, name: &str, kind: Kind) {
        let style = self.open.last().map_or_else(Style::default, |open| open.style);
        self.open.push(Open { name: name.to_owned(), kind, style, keeps_whitespace: false });
        self.count_open(name);
    }

    fn count_open(&mut self, name: &str) {
        match self.open_names.get_mut(name) {
            Some(count) => *count += 1,
            None => {
                self.open_names.insert(name.to_owned(), 1);
            }
        }
    }

    fn line_break(&mut self) {
        self.flow.line_break();
        self.image_row = false;
    }

    fn end_line(&mut self) {
        self.flow.end_line();
        self.image_row = false;
    }

    /// Ends the paragraph being written, adding it as the block the open elements make it.
    fn flush(&mut self) {
        self.image_row = false;
        let Some(text) = self.flow.take() else { return };
        let block = match self.text_kinds.last() {
            Some(TextKind::Heading(level)) => Block::Heading(Heading { level: *level, text }),
            Some(TextKind::Preformatted) => Block::Preformatted(text),
            None => Block::Paragraph(text),
        };
        self.target().push(block);
    }

    fn target(&mut self) -> &mut Vec<Block> {
        match self.containers.last_mut() {
            Some(container) => container.blocks(),
            None => &mut self.root,
        }
    }

    fn finish(mut self) -> Document {
        while !self.open.is_empty() {
            self.close_last();
        }
        self.flush();
        Document::new(self.root, self.sources)
    }
}

/// Outlook writes each line as a `p` of its own class, with no margins in its style sheet.
fn is_outlook_paragraph(tag: &Tag) -> bool {
    tag.attribute("class")
        .is_some_and(|class| class.split_whitespace().any(|c| c.len() >= 3 && c[..3].eq_ignore_ascii_case("mso")))
}

/// Whether a table holds data rather than laying out the page: two to [`MAX_COLUMNS`] columns, no
/// table or picture inside it, and either header cells or a cell or two of text in every place.
fn holds_data(table: &Table, nested: bool) -> bool {
    let cells = || table.rows.iter().flatten();
    if nested || !(2..=MAX_COLUMNS).contains(&table.columns()) || cells().all(|cell| cell.blocks.is_empty()) {
        return false;
    }
    if cells().any(|cell| cell.blocks.iter().any(|block| matches!(block, Block::Images(_) | Block::Table(_)))) {
        return false;
    }
    cells().any(|cell| cell.header) || cells().all(|cell| matches!(cell.blocks.as_slice(), [] | [Block::Paragraph(_)]))
}

/// A whole number written in an attribute.
fn number(value: Option<&str>) -> Option<u32> {
    value?.trim().parse().ok()
}

/// Where a picture's bytes are: a part of the message (`cid:`), the page itself (`data:`) or the
/// web. Any other source, a relative one included, shows nothing.
fn image_source(src: &str) -> Option<ImageSource> {
    let src = src.trim();
    let (scheme, rest) = src.split_once(':')?;
    match scheme.to_ascii_lowercase().as_str() {
        "cid" => {
            let id = content_id::normalized(&String::from_utf8_lossy(&percent_decoded(rest)));
            (!id.is_empty()).then_some(ImageSource::Attached(id))
        }
        "data" => embedded(rest),
        "http" | "https" => Href::image(src).map(ImageSource::Remote),
        _ => None,
    }
}

/// The picture in a `data:` URL: `image/png;base64,iVBOR…`, or escaped bytes without `base64`.
fn embedded(url: &str) -> Option<ImageSource> {
    let (meta, payload) = url.split_once(',')?;
    let mut parameters = meta.split(';');
    let mime_type = parameters.next()?.trim().to_ascii_lowercase();
    if !mime_type.starts_with("image/") {
        return None;
    }
    let data = if parameters.any(|p| p.trim().eq_ignore_ascii_case("base64")) {
        transfer::decode_base64(payload.as_bytes())
    } else {
        percent_decoded(payload)
    };
    (!data.is_empty()).then(|| ImageSource::Embedded { mime_type, data: data.into() })
}
