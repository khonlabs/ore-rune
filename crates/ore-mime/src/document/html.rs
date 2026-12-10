//! HTML as a [`Document`]: the page's structure, emphasis and design kept, what would run left out.
//!
//! The page is read from the tree a browser builds of it ([`Tree`]), and an element hidden from view
//! hides everything in it. Each element's styles come from the cascade a browser applies
//! ([`style`]): its own defaults, the HTML attributes that style, the page's style sheets and its
//! `style` attribute. An element whose box draws or takes room becomes a [`Frame`], but for a quote
//! that draws nothing but the line beside it, as mail programs draw the history a reply quotes:
//! that is a quote, drawn as Ore draws one. A flexible row becomes a [`Row`]; a table, a [`Table`]
//! on its grid; a picture or box set in a line of text, an [`Atom`], but for a box that draws
//! nothing round words alone, which is those words. Margins become the room between blocks,
//! meeting as CSS margins do.
//! An element with no box of its own sits on lines of its own (a `div`) or apart from what is
//! around it (a `p`), so mail written either way keeps its spacing.
//!
//! A page is read in the colour scheme it says it reads in ([`Head::read_in`]), its styles for
//! that scheme applying; one that says it reads in both is read once for a light window and once
//! for a dark one, each naming its pictures from one list.

mod containers;
mod pictures;
mod style;

use std::collections::HashMap;

use ore_core::document::{
    Alignment, Atom, Block, ColorScheme, Document, Href, ImageSource, Look, SourceId, Space, Style, TextSize,
};

use super::css::{self, ColorSchemes, Display, Element, Sheet, WhiteSpace};
use super::flow::{Flow, Written};
use super::tree::{Content, Enter, Reader, Tag, Tree};
use containers::{Container, Entry, FrameRole};

/// Elements whose content never shows here: the page's head, what would run, text a page keeps for
/// a form or a browser without scripts, frames, drawings, media, embedded objects and form pickers.
const UNSHOWN: &[&str] = &[
    "head", "script", "style", "title", "template", "noscript", "textarea", "xmp", "iframe", "noembed", "noframes",
    "svg", "math", "object", "applet", "video", "audio", "canvas", "select", "datalist", "map",
];

/// Elements with no content and no end tag.
const VOID: &[&str] = &[
    "area", "base", "basefont", "bgsound", "br", "col", "embed", "frame", "hr", "image", "img", "input", "keygen",
    "link", "meta", "param", "source", "track", "wbr",
];

/// `html` as a document: as a light window reads it, and as a dark one does where that differs.
pub(crate) fn document(html: &str) -> Document {
    let tree = Tree::parse(html);
    let head = Head::of(&tree);
    let light = head.read_in(ColorScheme::Light);
    let dark = head.read_in(ColorScheme::Dark);
    let document = head.reading(&tree, light, Vec::new());
    if dark == light {
        return document;
    }
    // Read on from the light reading's pictures, so a picture has one id in both.
    let sources = document.sources().to_vec();
    let in_dark = head.reading(&tree, dark, sources);
    document.with_dark(in_dark)
}

/// What a page says of itself, whatever part of it says it: its style sheets, which apply to the
/// whole page wherever its `<style>` elements are, and the colour schemes it reads in.
struct Head<'h> {
    sheet: Sheet,
    /// What its first `<meta name="color-scheme">` that reads says, or failing one its
    /// `<meta name="supported-color-schemes">`, WebKit's first name for it.
    meta: ColorSchemes,
    /// Its root element, `<html>`, with the attributes the page gave it.
    root: Option<&'h Tag>,
}

impl<'h> Head<'h> {
    fn of(tree: &'h Tree) -> Self {
        let mut sheet = Sheet::default();
        for (_, text) in tree.elements("style") {
            sheet.add(&text);
        }
        let (mut meta, mut legacy) = (None, None);
        for (tag, _) in tree.elements("meta") {
            let said = tag.attribute("content").and_then(ColorSchemes::parse);
            match tag.attribute("name") {
                Some(name) if name.eq_ignore_ascii_case("color-scheme") => meta = meta.or(said),
                Some(name) if name.eq_ignore_ascii_case("supported-color-schemes") => legacy = legacy.or(said),
                _ => {}
            }
        }
        let root = tree.elements("html").next().map(|(tag, _)| tag);
        Self { sheet, meta: meta.or(legacy).unwrap_or(ColorSchemes::NORMAL), root }
    }

    /// The colour scheme a window in `window` reads the page in: one the page says it reads in,
    /// its root element's `color-scheme` saying so before its `<meta>`; `None` when it says none.
    /// The root's styles are those of a page in `window`, as a browser has `prefers-color-scheme`
    /// be what its reader prefers.
    fn read_in(&self, window: ColorScheme) -> Option<ColorScheme> {
        let bare = Tag { name: "html".to_owned(), attributes: Vec::new() };
        let tag = self.root.unwrap_or(&bare);
        let element = Element { root: true, ..element_of(tag) };
        let matched = self.sheet.matching(&element, &[], window, &mut css::Budget::default()).unwrap_or_default();
        let root = style::styled(tag, &matched).declared.color_scheme.unwrap_or(ColorSchemes::NORMAL);
        let said = if root.is_normal() { self.meta } else { root };
        said.used(window)
    }

    /// `tree` read in `scheme`, its styles for it applying, where it says it reads in one; else
    /// with the styles of the light page it was written on, and drawn as its colours ask. Its
    /// pictures are named on from `sources`.
    fn reading(&self, tree: &Tree, scheme: Option<ColorScheme>, sources: Vec<ImageSource>) -> Document {
        let mut builder = Builder::new(&self.sheet, scheme.unwrap_or_default(), sources);
        tree.read(&mut builder);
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
}

#[derive(Debug)]
struct Open {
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
    root: Vec<Block>,
    /// The room waiting to go before the next block at the top of the page.
    root_space: Space,
    containers: Vec<Entry>,
    text_kinds: Vec<TextKind>,
    /// The last block is a row of pictures and boxes with nothing written after it: the next joins
    /// it.
    image_row: bool,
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
            root: Vec::new(),
            root_space: Space::default(),
            containers: Vec::new(),
            text_kinds: Vec::new(),
            image_row: false,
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

    /// Opens the element `tag` starts, with the styles the cascade gives it: [`Enter::Past`] an
    /// element that holds nothing shown, hidden or written all at once (a picture, a line break).
    fn open_element(&mut self, tag: &Tag, content: Content) -> Enter {
        let name = tag.name.as_str();
        if UNSHOWN.contains(&name) {
            return Enter::Past;
        }
        let element = Element { root: name == "html" && self.open.is_empty(), ..element_of(tag) };
        let styled = style::styled(tag, &self.matching(&element));
        if styled.declared.hidden() || tag.attribute("hidden").is_some() {
            return Enter::Past;
        }
        let parent = self.open.last();
        let inherited = parent.map_or_else(Style::default, |open| open.style);
        let text = style::text_style(name, styled.display, &styled.declared, inherited);
        let alignment = style::alignment(&styled, parent.map_or_else(Alignment::default, |open| open.alignment));
        match name {
            "br" => self.line_break(),
            "hr" => self.rule(&styled, text),
            "img" | "image" => self.image(tag, &styled, text),
            _ if VOID.contains(&name) => {}
            _ => {
                self.open_styled(tag, content, element, &styled, text, alignment);
                return Enter::Into;
            }
        }
        Enter::Past
    }

    /// Opens the element of `tag`, holding `content`, styled as `styled` with text in `text` aligned
    /// to `alignment`: what it is in the document's structure, and what it does to its text.
    fn open_styled(
        &mut self,
        tag: &Tag,
        content: Content,
        element: Element,
        styled: &style::Styled,
        text: Style,
        alignment: Alignment,
    ) {
        let name = tag.name.as_str();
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
                self.inner_kind(name, tag, styled, link, room)
            }
        } else {
            match (name, styled.display) {
                ("tr", _) if in_table => {
                    self.open_table_row(styled);
                    Kind::Row
                }
                ("td" | "th", _) if in_table => {
                    self.open_cell(name, tag, look, alignment, styled);
                    Kind::Cell
                }
                ("table", _) if room => {
                    self.add_space(before);
                    self.open_table(tag, look, alignment, &styled.declared, font);
                    Kind::Table
                }
                (_, Display::Inline) => self.inline_kind(name, link),
                // A box in a line that draws nothing round words alone is those words: the reader
                // sets boxes on lines apart from words, so the box would only take them off the line
                // they share with the words around it.
                (_, Display::InlineBlock) if content == Content::Words && !look.shows() => self.inline_kind(name, link),
                (_, Display::InlineBlock) if room => {
                    self.open_frame(look, alignment, FrameRole::Atom, link.clone());
                    frame = true;
                    after = Space::default();
                    self.inner_kind(name, tag, styled, link, room)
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
                    let kind = self.inner_kind(name, tag, styled, link, room);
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
        self.open.push(Open { kind, frame, style: text, white_space, alignment, after, element });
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
                self.open_caption();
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

    /// Adds `text`, written in the innermost open element.
    fn write(&mut self, text: &str) {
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

    fn close_last(&mut self) {
        let Some(open) = self.open.pop() else { return };
        if !open.white_space.wraps() && self.white_space().wraps() {
            self.flow.close_unbroken();
        }
        match open.kind {
            Kind::Inline => {}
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

    /// What becomes of the spaces in the text written now, and where its lines may break.
    fn white_space(&self) -> WhiteSpace {
        self.open.last().map_or_else(WhiteSpace::default, |open| open.white_space)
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

/// The builder reads a page's tree element by element.
impl Reader for Builder<'_> {
    fn start(&mut self, tag: &Tag, content: Content) -> Enter {
        self.open_element(tag, content)
    }

    fn end(&mut self) {
        self.close_last();
    }

    fn text(&mut self, text: &str) {
        self.write(text);
    }
}

/// `tag` as selectors see it.
fn element_of(tag: &Tag) -> Element {
    Element {
        name: tag.name.clone(),
        id: tag.attribute("id").map(str::to_owned),
        classes: tag.attribute("class").map(|c| c.split_whitespace().map(str::to_owned).collect()).unwrap_or_default(),
        link: tag.name == "a" && tag.attribute("href").is_some(),
        root: false,
    }
}

#[cfg(test)]
mod tests;
