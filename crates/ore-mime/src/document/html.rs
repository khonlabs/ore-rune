//! HTML as a [`Document`]: the page's structure, emphasis and design kept, what would run left out.
//!
//! The page is read from the tree a browser builds of it ([`Tree`]), and an element hidden from view
//! hides everything in it. Each element's styles come from the cascade a browser applies
//! ([`cascade`]), its text's from the text around it too ([`computed`]), and its box is made as CSS
//! makes one ([`place`]): on lines of its own, in a line of text, set to a side, placed, or as one of
//! a row, a grid, a list or a table, a box CSS has for what stands loose among those included.
//! A box that draws nothing and takes no room is what it holds: a `div` sits on lines of its own and
//! a `p` apart from what is around it, so mail written either way keeps its spacing. Margins become
//! the room between blocks, meeting as CSS margins do ([`stack`]).
//!
//! A page is read once for each of the windows it tells apart ([`readings`]).

mod boxes;
mod cascade;
mod computed;
mod look;
mod page;
mod pictures;
mod place;
mod readings;
mod stack;
mod tables;

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use ore_core::document::{
    Block, Canvas, Clear, ColorScheme, Document, Frame, Href, ImageSource, Look, SourceId, Space, Window,
};

use super::css::{
    self, Ancestor, ColorSchemes, Declaration, Declared, Element, MAX_SIBLINGS, Matched, Media, Scale, Sheet,
    Variables, View,
};
use super::flow::{OpenBox, Setting, is_collapsible};
use super::tree::{Content, Enter, Reader, Tag, Tree};
use boxes::{Container, Entry, Role};
use computed::{Computed, Families};
pub(super) use pictures::image_source;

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

/// `html` as a document, as each window the page tells apart reads it.
pub(crate) fn document(html: &str) -> Document {
    of_tree(&Tree::parse(html))
}

/// The page `tree` as a document, as [`document`] reads one.
pub(super) fn of_tree(tree: &Tree) -> Document {
    readings::read(tree, &Head::of(tree))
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
        for (media, text) in tree.sheets() {
            sheet.add(media.map_or(Media::ALL, Media::of), &text);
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

    /// The colour scheme `window` reads the page in: one the page says it reads in, its root
    /// element's `color-scheme` saying so before its `<meta>`; `None` when it says none. The root's
    /// styles are those of a page in `window`, as a browser has `prefers-color-scheme` be what its
    /// reader prefers.
    fn read_in(&self, window: Window) -> Option<ColorScheme> {
        let bare = Tag { name: "html".to_owned(), ..Tag::default() };
        let tag = self.root.unwrap_or(&bare);
        let element = Element { root: true, ..element_of(tag) };
        let view = self.sheet.view(window);
        let matched = view.matching(&element, &VecDeque::new(), &[], &mut css::Budget::default()).unwrap_or_default();
        let (mut variables, around) = (Variables::default(), Declared::default());
        let cells = cascade::CellHints::default();
        let styled =
            cascade::styled(tag, false, &matched.element, &mut variables, (&around, Scale::ROOT), cells).declared;
        let root = styled.color_scheme.unwrap_or(ColorSchemes::NORMAL);
        let said = if root.is_normal() { self.meta } else { root };
        said.used(window.scheme)
    }
}

/// An element open, and what to undo when it closes.
#[derive(Debug)]
struct Open<'s> {
    /// It as selectors see it.
    element: Element<'s>,
    /// What its styles say, for what inside says `inherit`.
    declared: Rc<Declared>,
    /// Inherited CSS custom properties (`--*`).
    variables: Variables,
    computed: Computed,
    /// Preceding element children that already closed directly inside this element, kept only when
    /// the page's sheets use `+` or `~` combinators.
    closed_children: VecDeque<Element<'s>>,
    /// How many boxes were open where it stands: those above them are its own.
    containers: usize,
    ends: Ends,
    /// It opened the link it is in, in the lines around it.
    opens_link: bool,
    /// It set whether the lines around it may break.
    sets_breaks: bool,
    /// The room below it.
    below: Space,
    /// What a sheet writes after what it holds.
    after: Vec<&'s [Declaration]>,
}

/// What an element ends where it closes, besides the boxes it opened.
#[derive(Debug, Default)]
enum Ends {
    #[default]
    Nothing,
    /// The box drawn round its words.
    InlineBox,
    /// The line being written, with the inline boxes around it that go on after it.
    Line(Vec<OpenBox>),
    Paragraph(Vec<OpenBox>),
    Row,
    RowGroup,
    ColumnGroup,
}

/// Where a page's pictures come from and the typefaces it names, each once, whichever of its
/// readings shows them.
#[derive(Debug, Default)]
struct Names {
    sources: Vec<ImageSource>,
    source_ids: HashMap<ImageSource, SourceId>,
    families: Families,
}

impl Names {
    /// Naming on from those of `document`.
    fn on_from(document: &Document) -> Self {
        let sources = document.sources().to_vec();
        let source_ids = sources.iter().cloned().zip((0..).map(SourceId)).collect();
        Self { sources, source_ids, families: Families::on_from(document.families().to_vec()) }
    }
}

#[derive(Debug)]
struct Builder<'s> {
    /// The page's sheets as the window applies them, until matching them has spent its budget;
    /// `None` too when it has none.
    sheet: Option<View<'s>>,
    /// The window the page is read in.
    window: Window,
    budget: &'s mut css::Budget,
    open: Vec<Open<'s>>,
    page: Entry,
    /// The boxes open in the page, the innermost last, and how many of them count towards how deep
    /// a page may nest.
    containers: Vec<Entry>,
    levels: usize,
    /// Whether any box was set to a side yet, which others may stand below.
    has_floats: bool,
    names: Names,
    canvas: Canvas,
    /// Whether the document leaves out something of the page that a browser shows.
    is_partial: bool,
    /// What the page itself passes down.
    reader: Computed,
}

impl<'s> Builder<'s> {
    /// A builder reading a page in `window` with its sheets as `view` has them, naming its pictures
    /// and typefaces on from `names`.
    fn new(view: View<'s>, window: Window, names: Names, budget: &'s mut css::Budget) -> Self {
        Self {
            sheet: (!view.sheet().is_empty()).then_some(view),
            window,
            budget,
            open: Vec::new(),
            page: Entry::page(),
            containers: Vec::new(),
            levels: 0,
            has_floats: false,
            names,
            canvas: Canvas::default(),
            is_partial: false,
            reader: Computed::default(),
        }
    }

    /// What the innermost open element passes down.
    fn computed(&self) -> &Computed {
        self.open.last().map_or(&self.reader, |open| &open.computed)
    }

    /// The declarations of the rules in the page's sheets that `element` matches, inside the
    /// elements open; none once matching has spent its budget, from when on the sheets don't apply.
    fn matching(&mut self, element: &Element<'_>) -> Matched<'s> {
        let Some(sheet) = &self.sheet else { return Matched::default() };
        let empty = VecDeque::new();
        let siblings = self.open.last().map_or(&empty, |open| &open.closed_children);
        let nearest = self.open.len().saturating_sub(css::MAX_ANCESTORS);
        let ancestors: Vec<Ancestor<'_>> = self.open[nearest..]
            .iter()
            .map(|open| Ancestor { element: &open.element, closed_children: &open.closed_children })
            .collect();
        let matched = sheet.matching(element, siblings, &ancestors, self.budget);
        matched.unwrap_or_else(|| {
            self.sheet = None;
            self.is_partial = true;
            Matched::default()
        })
    }

    fn record_closed_sibling(&mut self, element: Element<'s>) {
        if !self.sheet.as_ref().is_some_and(|view| view.sheet().uses_siblings()) {
            return;
        }
        if let Some(parent) = self.open.last_mut() {
            if parent.closed_children.len() >= MAX_SIBLINGS {
                parent.closed_children.pop_front();
            }
            parent.closed_children.push_back(element);
        }
    }

    /// Opens the element `tag` starts, with the styles the cascade gives it: [`Enter::Past`] an
    /// element that holds nothing shown, hidden or written all at once (a picture, a line break).
    fn open_element(&mut self, tag: &'s Tag, content: Content) -> Enter {
        let name = tag.name.as_str();
        let is_poster = name == "video" && tag.attribute("poster").is_some();
        // A form around a table's rows holds nothing, as the parser reads it.
        let is_empty_form = name == "form" && matches!(self.container(), Container::Table(_));
        if UNSHOWN.contains(&name) && !is_poster || is_empty_form {
            self.record_closed_sibling(element_of(tag));
            return Enter::Past;
        }
        let element = Element { root: name == "html" && self.open.is_empty(), ..element_of(tag) };
        let Matched { element: matched, before, after } = self.matching(&element);
        let mut variables = self.open.last().map_or_else(Variables::default, |open| open.variables.clone());
        let link = (name == "a").then(|| tag.attribute("href").and_then(Href::parse)).flatten();
        let nothing = Declared::default();
        let around = (self.open.last().map_or(&nothing, |open| &*open.declared), self.computed().scale(self.window));
        let cells = self.computed().cells;
        let styled = cascade::styled(tag, link.is_some(), &matched, &mut variables, around, cells);
        if styled.declared.hidden() || tag.attribute("hidden").is_some() {
            self.record_closed_sibling(element);
            return Enter::Past;
        }
        self.is_partial |= !styled.declared.undrawn.is_empty();
        match name {
            "br" => self.line_break(&styled),
            "wbr" => {
                if self.here().flow.is_line_open() {
                    self.write("\u{200b}");
                }
            }
            "hr" if cascade::is_plain_rule(&styled.declared) && self.stands_in_flow() => self.rule(&styled.declared),
            "hr" => {
                self.place(place::Placing { tag, content, element, styled, variables, link: None }, Vec::new());
                self.close_last();
                return Enter::Past;
            }
            "img" | "image" | "video" => self.picture(tag, &styled),
            "input" if tag.attribute("type").is_some_and(|kind| kind.eq_ignore_ascii_case("image")) => {
                self.picture(tag, &styled);
            }
            "input" => {
                let Some(label) = cascade::button_label(tag) else { return Enter::Past };
                let placing = place::Placing { tag, content: Content::More, element, styled, variables, link };
                self.place(placing, Vec::new());
                self.write(label);
                self.close_last();
                return Enter::Past;
            }
            _ if VOID.contains(&name) && name != "col" => {}
            _ => {
                self.place(place::Placing { tag, content, element, styled, variables, link }, after);
                if name == "q" {
                    self.write("\u{201c}");
                }
                if !before.is_empty() {
                    self.write_generated(&before);
                }
                return Enter::Into;
            }
        }
        self.record_closed_sibling(element);
        Enter::Past
    }

    /// Writes the words a sheet puts before or after what the innermost open element holds, in a
    /// box of their own where `declarations` draw one.
    fn write_generated(&mut self, declarations: &[&[Declaration]]) {
        let Some(open) = self.open.last() else { return };
        let around = (&*open.declared, open.computed.scale(self.window));
        let styled = cascade::generated(declarations, &open.variables, around);
        let Some(words) = styled.declared.content.clone().filter(|_| !styled.declared.hidden()) else { return };
        self.is_partial |= !styled.declared.undrawn.is_empty();
        let tag = Tag { name: "::before".to_owned(), ..Tag::default() };
        let (element, variables) = (Element { name: "::before", ..Element::default() }, open.variables.clone());
        let placing = place::Placing { tag: &tag, content: Content::Words, element, styled, variables, link: None };
        self.place(placing, Vec::new());
        self.write(&words);
        self.close_last();
    }

    /// Adds `text`, written in the innermost open element.
    fn write(&mut self, text: &str) {
        let Computed { style, white_space, .. } = *self.computed();
        let is_blank = text.chars().all(is_collapsible);
        let is_dropped = match self.container() {
            // Among rows and boxes, space is only how the page is written.
            Container::Table(_) | Container::Flex(_) | Container::Grid(..) => is_blank,
            // So it is beside what stands loose among them.
            Container::Cell(_) | Container::Frame(Role::Item, _) => is_blank && self.holds_loose(),
            Container::List(_) => is_blank && !white_space.keeps_lines(),
            _ => false,
        };
        if is_dropped || text.is_empty() {
            return;
        }
        self.hold_loose();
        let mut text = text;
        // Text at no size takes no room but its lines', where they have any.
        if style.size.is_some_and(|size| size.is_zero()) {
            let has_lines = style.line.is_some_and(|line| line.resolve(0.0) > 0.0);
            if is_blank || !has_lines {
                return;
            }
            text = "\u{a0}";
        }
        if self.here().flow.drops(text, white_space) {
            return;
        }
        self.settle_line();
        if !self.computed().small_caps {
            self.here().flow.push(text, style, white_space);
            return;
        }
        let small = self.computed().small_capital();
        while let Some(first) = text.chars().next() {
            let is_small = first.is_lowercase();
            let end = text.find(|letter: char| letter.is_lowercase() != is_small).unwrap_or(text.len());
            self.here().flow.push(&text[..end], if is_small { small } else { style }, white_space);
            text = &text[end..];
        }
    }

    /// Has what is written next go on in a paragraph set as the innermost open element sets its
    /// lines: the one being written, or one after it.
    fn settle_line(&mut self) {
        let computed = self.computed();
        let setting = Setting { kind: computed.kind, base: computed.base, indent: computed.indent };
        if self.here().flow.setting() == setting {
            return;
        }
        if !self.here().flow.is_empty() {
            self.flush();
        }
        self.here().flow.set(setting);
    }

    /// `<br>`: ends the line being written, one with nothing on it included.
    fn line_break(&mut self, styled: &cascade::Styled) {
        self.hold_loose();
        let style = self.compute("br", &styled.declared, computed::Standing::Inline, None).style;
        self.settle_line();
        self.here().flow.line_break(style);
        let clear = styled.declared.clear.unwrap_or_default();
        if self.has_floats && clear != Clear::Nothing {
            self.add(Block::Frame(Frame { look: Look { clear, ..Look::default() }, ..Frame::default() }));
        }
    }

    /// Whether what is written here stands under what is before it, rather than as a part of a table,
    /// a row or a grid.
    fn stands_in_flow(&self) -> bool {
        !matches!(self.container(), Container::Table(_) | Container::Flex(_) | Container::Grid(..) | Container::List(_))
    }

    /// `<hr>`: a line across, apart from what is around it.
    fn rule(&mut self, declared: &Declared) {
        let by = self.by(self.computed());
        let (above, below) = look::room(declared, cascade::own_room("hr", false), by);
        self.add_room(above);
        self.add(Block::Rule);
        self.add_room(below);
    }

    fn close_last(&mut self) {
        let after = self.open.last_mut().map(|open| std::mem::take(&mut open.after)).unwrap_or_default();
        if !after.is_empty() {
            self.write_generated(&after);
        }
        if self.open.last().is_some_and(|open| open.element.name == "q") {
            self.write("\u{201d}");
        }
        let Some(open) = self.open.pop() else { return };
        while self.containers.len() > open.containers {
            self.close_container();
        }
        match open.ends {
            Ends::Nothing => {}
            Ends::InlineBox => self.here().flow.close_box(),
            Ends::Line(around) => {
                self.end_line(open.computed.indent.is_zero());
                self.here().flow.resume(around);
            }
            Ends::Paragraph(around) => {
                self.flush();
                self.here().flow.resume(around);
            }
            Ends::Row | Ends::RowGroup | Ends::ColumnGroup => {
                if let Container::Table(parts) = &mut self.here().container {
                    match open.ends {
                        Ends::Row => parts.close_row(),
                        Ends::RowGroup => parts.close_group(),
                        _ => parts.close_column_group(),
                    }
                }
            }
        }
        if open.opens_link {
            let link = self.computed().link.clone();
            self.here().flow.within_link(link.as_deref());
        }
        if open.sets_breaks {
            let wraps = self.computed().white_space.wraps();
            self.here().flow.keep_unbroken(!wraps);
        }
        self.add_room(open.below);
        self.record_closed_sibling(open.element);
    }

    /// Ends the line being written; the next goes on in its paragraph where `joins`.
    fn end_line(&mut self, joins: bool) {
        if joins { self.here().flow.end_line() } else { self.flush() }
    }
}

/// The builder reads a page's tree element by element.
impl<'s> Reader<'s> for Builder<'s> {
    fn start(&mut self, tag: &'s Tag, content: Content) -> Enter {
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
fn element_of(tag: &Tag) -> Element<'_> {
    let classes = tag.attribute("class").map(|classes| classes.split_whitespace().collect()).unwrap_or_default();
    Element {
        attributes: &tag.attributes,
        link: tag.name == "a" && tag.attribute("href").is_some(),
        empty: tag.meta.empty,
        child_index: tag.meta.child_index,
        child_count: tag.meta.child_count,
        type_index: tag.meta.type_index,
        type_count: tag.meta.type_count,
        ..Element::named(&tag.name, tag.attribute("id"), classes)
    }
}

#[cfg(test)]
mod tests;
