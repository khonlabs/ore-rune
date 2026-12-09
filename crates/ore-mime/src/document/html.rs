//! HTML as a [`Document`]: the page's structure, emphasis and design kept, what would run left out.
//!
//! The page is read as a browser builds it where that changes what shows: a start tag implies the
//! end of the paragraph, list item, cell or row it can't sit in, a cell with no row open for it
//! starts a row of its own, an end tag closes every element opened inside its own, and an element
//! hidden from view hides everything in it. Each element's
//! styles come from the cascade a browser applies ([`style`]): its own defaults, the HTML
//! attributes that style, the page's style sheets and its `style` attribute. An element whose box
//! draws or takes room becomes a [`Frame`], but for a quote that draws nothing but the line beside
//! it, as mail programs draw the history a reply quotes: that is a quote, drawn as Ore draws one.
//! A flexible row becomes a [`Row`]; a table, a [`Table`] on its grid; a picture or box set in a
//! line of text, an [`Atom`]. Margins become the room between blocks, meeting as CSS margins do.
//! An element with no box of its own sits on lines of its own (a `div`) or apart from what is
//! around it (a `p`), so mail written either way keeps its spacing.
//!
//! A page is read in the colour scheme it says it reads in ([`Head::read_in`]), its styles for
//! that scheme applying; one that says it reads in both is read once for a light window and once
//! for a dark one, each naming its pictures from one list.

mod containers;
mod pictures;
mod style;

use std::borrow::Cow;
use std::collections::HashMap;

use ore_core::document::{
    Alignment, Atom, Block, ColorScheme, Document, Href, ImageSource, Look, SourceId, Space, Style, TextSize,
};

use super::css::{self, ColorSchemes, Display, Element, Sheet, WhiteSpace};
use super::flow::{Flow, Written};
use super::tokens::{Tag, Token, Tokens};
use containers::{Container, Entry, FrameRole};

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

/// `html` as a document: as a light window reads it, and as a dark one does where that differs.
pub(crate) fn document(html: &str) -> Document {
    let head = Head::of(html);
    let light = head.read_in(ColorScheme::Light);
    let dark = head.read_in(ColorScheme::Dark);
    let document = head.reading(html, light, Vec::new());
    if dark == light {
        return document;
    }
    // Read on from the light reading's pictures, so a picture has one id in both.
    let sources = document.sources().to_vec();
    let in_dark = head.reading(html, dark, sources);
    document.with_dark(in_dark)
}

/// What a page says of itself, whatever part of it says it: its style sheets, which apply to the
/// whole page wherever its `<style>` elements are, and the colour schemes it reads in.
struct Head<'h> {
    sheet: Sheet,
    /// What its first `<meta name="color-scheme">` that reads says, or failing one its
    /// `<meta name="supported-color-schemes">`, WebKit's first name for it.
    meta: ColorSchemes,
    /// Its root element, `<html>`, as written; `None` when it isn't.
    root: Option<Tag<'h>>,
}

impl<'h> Head<'h> {
    fn of(html: &'h str) -> Self {
        let mut sheet = Sheet::default();
        let (mut meta, mut legacy) = (None, None);
        let mut root = None;
        for token in Tokens::new(html) {
            match token {
                Token::Style(text) => sheet.add(text),
                Token::Start(tag) if tag.name == "meta" => {
                    let said = tag.attribute("content").and_then(ColorSchemes::parse);
                    match tag.attribute("name") {
                        Some(name) if name.eq_ignore_ascii_case("color-scheme") => meta = meta.or(said),
                        Some(name) if name.eq_ignore_ascii_case("supported-color-schemes") => legacy = legacy.or(said),
                        _ => {}
                    }
                }
                Token::Start(tag) if tag.name == "html" && root.is_none() => root = Some(tag),
                _ => {}
            }
        }
        Self { sheet, meta: meta.or(legacy).unwrap_or(ColorSchemes::NORMAL), root }
    }

    /// The colour scheme a window in `window` reads the page in: one the page says it reads in,
    /// its root element's `color-scheme` saying so before its `<meta>`; `None` when it says none.
    /// The root's styles are those of a page in `window`, as a browser has `prefers-color-scheme`
    /// be what its reader prefers.
    fn read_in(&self, window: ColorScheme) -> Option<ColorScheme> {
        let bare = Tag { name: Cow::Borrowed("html"), attributes: Vec::new() };
        let tag = self.root.as_ref().unwrap_or(&bare);
        let element = Element { root: true, ..element_of(tag) };
        let matched = self.sheet.matching(&element, &[], window, &mut css::Budget::default()).unwrap_or_default();
        let root = style::styled(tag, &matched).declared.color_scheme.unwrap_or(ColorSchemes::NORMAL);
        let said = if root.is_normal() { self.meta } else { root };
        said.used(window)
    }

    /// `html` read in `scheme`, its styles for it applying, where it says it reads in one; else
    /// with the styles of the light page it was written on, and drawn as its colours ask. Its
    /// pictures are named on from `sources`.
    fn reading(&self, html: &str, scheme: Option<ColorScheme>, sources: Vec<ImageSource>) -> Document {
        let mut builder = Builder::new(&self.sheet, scheme.unwrap_or_default(), sources);
        for token in Tokens::new(html) {
            match token {
                Token::Start(tag) => builder.start(&tag),
                Token::End(name) => builder.end(&name),
                Token::Text(text) => builder.text(text),
                Token::Style(_) => {}
            }
        }
        let document = builder.finish();
        match scheme {
            Some(scheme) => document.drawn_in(scheme),
            None => document,
        }
    }
}

/// What an open element does to the document, undone when it closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Nothing beyond the style of its text.
    Inline,
    /// Sits on lines of its own (`div`).
    Line,
    /// Set apart from what is around it (`p`, or a box with margins).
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
    /// Lays its children out side by side.
    Flex,
    Link,
    /// Shows nowhere, with everything inside it.
    Hidden,
}

#[derive(Debug)]
struct Open {
    name: String,
    kind: Kind,
    /// Whether it opened a box of its own around what it holds, closed after its kind.
    frame: bool,
    /// The style of the text inside it.
    style: Style,
    /// What becomes of the spaces in its text, and where its lines may break.
    white_space: WhiteSpace,
    /// Where content sits across it.
    alignment: Alignment,
    /// The room after it, once it closes.
    after: Space,
    /// It as selectors see it.
    element: Element,
}

/// How the paragraph being written becomes a block.
#[derive(Clone, Copy, Debug)]
enum TextKind {
    Heading(u8),
    Preformatted,
}

#[derive(Debug)]
struct Builder<'s> {
    /// The page's sheets, until matching them has spent its budget; `None` too when it has none.
    sheet: Option<&'s Sheet>,
    /// The colour scheme the page is read in: the rules of its sheets for it apply.
    scheme: ColorScheme,
    budget: css::Budget,
    flow: Flow,
    open: Vec<Open>,
    /// How many elements of each name are open, so an end tag with nothing to close costs nothing.
    open_names: HashMap<String, usize>,
    root: Vec<Block>,
    /// The room waiting to go before the next block at the top of the page.
    root_space: Space,
    containers: Vec<Entry>,
    text_kinds: Vec<TextKind>,
    /// How many open elements hide what is in them.
    hidden: usize,
    /// The last block is a row of pictures and boxes with nothing written after it: the next joins
    /// it.
    image_row: bool,
    /// Just after `<pre>`, whose first line break is not part of its text.
    pre_started: bool,
    /// Where the pictures come from, each once, and the place of each in that list.
    sources: Vec<ImageSource>,
    source_ids: HashMap<ImageSource, SourceId>,
}

impl<'s> Builder<'s> {
    /// A builder reading a page with `sheet` in `scheme`, naming its pictures on from `sources`.
    fn new(sheet: &'s Sheet, scheme: ColorScheme, sources: Vec<ImageSource>) -> Self {
        let source_ids = sources.iter().cloned().zip((0..).map(SourceId)).collect();
        Self {
            sheet: (!sheet.is_empty()).then_some(sheet),
            scheme,
            budget: css::Budget::default(),
            flow: Flow::default(),
            open: Vec::new(),
            open_names: HashMap::new(),
            root: Vec::new(),
            root_space: Space::default(),
            containers: Vec::new(),
            text_kinds: Vec::new(),
            hidden: 0,
            image_row: false,
            pre_started: false,
            sources,
            source_ids,
        }
    }

    /// The declarations of the rules in the page's sheets that `element` matches, inside the
    /// elements open; none once matching has spent its budget, from when on the sheets don't apply.
    fn matching(&mut self, element: &Element) -> Vec<&'s [css::Declaration]> {
        let Some(sheet) = self.sheet else { return Vec::new() };
        let nearest = self.open.len().saturating_sub(css::MAX_ANCESTORS);
        let ancestors: Vec<&Element> = self.open[nearest..].iter().map(|open| &open.element).collect();
        let matched = sheet.matching(element, &ancestors, self.scheme, &mut self.budget);
        drop(ancestors);
        matched.unwrap_or_else(|| {
            self.sheet = None;
            Vec::new()
        })
    }

    fn start(&mut self, tag: &Tag) {
        let name = tag.name.as_ref();
        self.pre_started = false;
        self.end_implied_by(name);
        if self.implies_row(name) {
            self.start(&Tag { name: Cow::Borrowed("tr"), attributes: Vec::new() });
        }
        let void = VOID.contains(&name);
        let element = Element { root: name == "html" && self.open.is_empty(), ..element_of(tag) };
        if self.hidden > 0 {
            if !void {
                self.push_inert(name, Kind::Inline, element);
            }
            return;
        }
        let styled = style::styled(tag, &self.matching(&element));
        if styled.declared.hidden() || tag.attribute("hidden").is_some() || INERT.contains(&name) {
            if !void {
                self.hidden += 1;
                self.push_inert(name, Kind::Hidden, element);
            }
            return;
        }
        let parent = self.open.last();
        let inherited = parent.map_or_else(Style::default, |open| open.style);
        let text = style::text_style(name, styled.display, &styled.declared, inherited);
        let alignment = style::alignment(&styled, parent.map_or_else(Alignment::default, |open| open.alignment));
        match name {
            "br" => return self.line_break(),
            "hr" => return self.rule(&styled, text),
            "img" | "image" => return self.image(tag, &styled, text),
            _ if void => return,
            _ => {}
        }

        let font = style::font_px(text);
        let (before, after) = style::spaces(name, &styled.declared, font, self.within_list());
        let mut look = style::look(&styled.declared, font, text.color);
        look.backdrop = self.backdrop(&styled.declared);
        let link = (name == "a").then(|| tag.attribute("href").and_then(Href::parse)).flatten();
        let room = self.containers.len() < super::MAX_NESTING;
        let opens_item = room && self.in_flex_row();
        let mut frame = false;
        let mut after = after;

        let in_table = self.in_table();
        let kind = if opens_item {
            // Every child of a flexible row is one of its boxes, whatever it is inside.
            self.open_frame(look, alignment, FrameRole::Item, link.clone());
            frame = true;
            after = Space::default();
            if styled.display == Display::Flex {
                self.open_row(Look::default(), alignment, &styled.declared, font);
                Kind::Flex
            } else {
                self.inner_kind(name, tag, &styled, link, room)
            }
        } else {
            match (name, styled.display) {
                ("tr", _) if in_table => {
                    self.open_table_row(&styled);
                    Kind::Row
                }
                ("td" | "th", _) if in_table => {
                    self.open_cell(name, tag, look, alignment, &styled);
                    Kind::Cell
                }
                ("table", _) if room => {
                    self.add_space(before);
                    self.open_table(tag, look, alignment, &styled.declared, font);
                    Kind::Table
                }
                (_, Display::Inline) => self.inline_kind(name, link),
                (_, Display::InlineBlock) if room => {
                    self.open_frame(look, alignment, FrameRole::Atom, link.clone());
                    frame = true;
                    after = Space::default();
                    self.inner_kind(name, tag, &styled, link, room)
                }
                (_, Display::Flex) if room => {
                    self.add_space(before);
                    self.open_row(look, alignment, &styled.declared, font);
                    Kind::Flex
                }
                _ => {
                    // A quote styled with nothing but its line is a quote, which Ore draws its own way.
                    if name == "blockquote" && style::only_quote_line(&look) {
                        look = Look::default();
                    }
                    let boxed = room && (look.shows() || alignment != self.alignment());
                    if boxed {
                        self.add_space(before);
                        self.open_frame(look, alignment, FrameRole::Block, link.clone());
                        frame = true;
                    } else if !before.is_none() || !after.is_none() {
                        self.flush();
                        self.add_space(before);
                    }
                    let kind = self.inner_kind(name, tag, &styled, link, room);
                    if !frame && kind == Kind::Line && !(before.is_none() && after.is_none()) {
                        Kind::Paragraph
                    } else {
                        kind
                    }
                }
            }
        };
        let around = self.white_space();
        let white_space = styled.declared.white_space.unwrap_or(match name {
            "pre" | "listing" => WhiteSpace::Kept,
            _ => around,
        });
        // Where lines stop breaking, a run kept on one line starts: one for the outermost such
        // element, so lines still break between two side by side.
        if around.wraps() && !white_space.wraps() {
            self.flow.open_unbroken();
        }
        self.open.push(Open {
            name: name.to_owned(),
            kind,
            frame,
            style: text,
            white_space,
            alignment,
            after,
            element,
        });
        self.count_open(name);
        self.pre_started = kind == Kind::Preformatted;
    }

    /// What an element shown inline does: a link opens one; anything else styles its text.
    fn inline_kind(&mut self, name: &str, link: Option<Href>) -> Kind {
        match (name, link) {
            ("a", Some(href)) => {
                self.flow.open_link(href);
                Kind::Link
            }
            _ => Kind::Inline,
        }
    }

    /// What a block-level element does inside its own box (or none): what it is in the
    /// document's structure.
    fn inner_kind(&mut self, name: &str, tag: &Tag, styled: &style::Styled, link: Option<Href>, room: bool) -> Kind {
        match name {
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
                self.push_container(Container::Blocks(Vec::new()), self.alignment());
                Kind::Quote
            }
            "ul" | "ol" | "menu" | "dir" if room => {
                self.flush();
                self.open_list(name, tag);
                Kind::List
            }
            "li" if self.in_list() => {
                self.flush();
                self.open_item();
                Kind::Item
            }
            "caption" if self.in_table() => {
                self.flush();
                self.push_container(Container::Blocks(Vec::new()), self.alignment());
                Kind::Caption
            }
            "a" => match link {
                Some(href) => {
                    self.end_line();
                    self.flow.open_link(href);
                    Kind::Link
                }
                None => self.open_line(),
            },
            _ if styled.display == Display::Inline => Kind::Inline,
            _ => self.open_line(),
        }
    }

    fn open_line(&mut self) -> Kind {
        self.end_line();
        Kind::Line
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
        let decoded = super::super::entities::decode(raw);
        let mut text = decoded.as_ref();
        if std::mem::take(&mut self.pre_started) {
            text = text.strip_prefix("\r\n").or_else(|| text.strip_prefix(['\n', '\r'])).unwrap_or(text);
        }
        let style = self.open.last().map_or_else(Style::default, |open| open.style);
        // Text set at no size takes no room: whitespace between boxes a page lays side by side.
        if style.size.is_some_and(TextSize::is_zero) {
            return;
        }
        if self.flow.changes_metrics(text, style) {
            self.add_paragraph(Flow::take_before_line);
        }
        self.flow.push(text, style, self.white_space().keeps());
        if self.flow.has_text() {
            self.image_row = false;
        }
    }

    /// Ends what the start tag `name` can't sit inside: an open paragraph, list item, cell or row,
    /// or a link when another starts.
    fn end_implied_by(&mut self, name: &str) {
        let implied = match name {
            "a" if self.open_names.get("a").copied().unwrap_or(0) > 0 => return self.close_through("a"),
            "li" => self.implied(&["li"], |kind| {
                !matches!(kind, Kind::List | Kind::Table | Kind::Row | Kind::Cell | Kind::Quote | Kind::Flex)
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

    /// Whether the start tag `name` is a cell's in a table with no row open for it: before its
    /// first row, or after `</tr>`. A browser starts a row for it, as if `<tr>` were written there;
    /// joining the row before would set it beside that row's cells.
    fn implies_row(&self, name: &str) -> bool {
        matches!(name, "td" | "th") && self.hidden == 0 && self.in_table() && !self.in_table_row()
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
        if !open.white_space.wraps() && self.white_space().wraps() {
            self.flow.close_unbroken();
        }
        match open.kind {
            Kind::Inline => {}
            Kind::Hidden => self.hidden -= 1,
            Kind::Line => self.end_line(),
            Kind::Paragraph => self.flush(),
            Kind::Row => self.close_table_row(),
            Kind::Heading | Kind::Preformatted => {
                self.flush();
                self.text_kinds.pop();
            }
            Kind::Link => self.flow.close_link(),
            Kind::Item => self.close_item(),
            Kind::Cell => self.close_cell(),
            Kind::Quote => self.close_quote(),
            Kind::Caption => self.close_caption(),
            Kind::List => self.close_list(),
            Kind::Table => self.close_table(),
            Kind::Flex => self.close_row(),
        }
        if open.frame {
            self.close_frame();
        }
        self.add_space(open.after);
    }

    /// An element pushed while what it is in doesn't show, or an element hiding what it holds.
    fn push_inert(&mut self, name: &str, kind: Kind, element: Element) {
        let parent = self.open.last();
        let style = parent.map_or_else(Style::default, |open| open.style);
        let alignment = parent.map_or_else(Alignment::default, |open| open.alignment);
        let white_space = self.white_space();
        self.open.push(Open {
            name: name.to_owned(),
            kind,
            frame: false,
            style,
            white_space,
            alignment,
            after: Space::default(),
            element,
        });
        self.count_open(name);
    }

    /// What becomes of the spaces in the text written now, and where its lines may break.
    fn white_space(&self) -> WhiteSpace {
        self.open.last().map_or_else(WhiteSpace::default, |open| open.white_space)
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
        self.end_pictures_line();
        self.flow.line_break();
        self.image_row = false;
    }

    /// Ends what is written before a box that sits in a line, which can't stand among words: the
    /// paragraph, when anything in it shows, or the pictures before it, which share its row; else
    /// the spaces before it, which share its line.
    fn before_atom(&mut self) {
        if self.flow.has_text() || self.flow.has_only_pictures() {
            self.flush();
        } else {
            self.flow.take();
        }
    }

    fn end_line(&mut self) {
        self.end_pictures_line();
        self.flow.end_line();
        self.image_row = false;
    }

    /// Ends a line of pictures with no words beside them, as a row of its own: words on the next
    /// line are not on theirs.
    fn end_pictures_line(&mut self) {
        if self.flow.has_only_pictures() {
            self.flush();
        }
    }

    /// Ends the paragraph being written, adding it as the block the open elements make it. What
    /// follows a row of pictures and boxes on its line without showing is part of that line.
    fn flush(&mut self) {
        self.add_paragraph(Flow::take);
    }

    /// Adds the paragraph `take` ends the flow with: see [`Builder::flush`].
    fn add_paragraph(&mut self, take: fn(&mut Flow) -> Option<Written>) {
        let joins_row = std::mem::take(&mut self.image_row);
        let text = match take(&mut self.flow) {
            None => return,
            Some(Written::Pictures(pictures)) => {
                return self.add_atoms(pictures.into_iter().map(Atom::Image).collect(), joins_row);
            }
            Some(Written::Blank(_)) if joins_row => return,
            Some(Written::Text(text) | Written::Blank(text)) => text,
        };
        let block = match self.text_kinds.last() {
            Some(TextKind::Heading(level)) => Block::Heading(ore_core::document::Heading { level: *level, text }),
            Some(TextKind::Preformatted) => Block::Preformatted(text),
            None => Block::Paragraph(text),
        };
        self.push_block(block);
    }

    /// Adds `atoms`, pictures and boxes that sit in a line, to the row of them this line holds when
    /// it `joins_row`, else as a row of their own.
    fn add_atoms(&mut self, atoms: Vec<Atom>, joins_row: bool) {
        match self.target().last_mut() {
            Some(Block::Inline(row)) if joins_row => row.extend(atoms),
            _ => self.push_block(Block::Inline(atoms)),
        }
        self.image_row = true;
    }

    fn finish(mut self) -> Document {
        while !self.open.is_empty() {
            self.close_last();
        }
        self.flush();
        while !self.containers.is_empty() {
            self.close_container();
        }
        containers::trim(&mut self.root);
        Document::new(self.root, self.sources)
    }
}

/// `tag` as selectors see it.
fn element_of(tag: &Tag) -> Element {
    Element {
        name: tag.name.as_ref().to_owned(),
        id: tag.attribute("id").map(str::to_owned),
        classes: tag.attribute("class").map(|c| c.split_whitespace().map(str::to_owned).collect()).unwrap_or_default(),
        link: tag.name == "a" && tag.attribute("href").is_some(),
        root: false,
    }
}

#[cfg(test)]
mod tests;
