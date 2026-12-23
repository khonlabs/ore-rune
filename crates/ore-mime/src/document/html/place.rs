//! Where an element's box stands, as CSS makes boxes: in a line, on lines of its own, set to a side
//! or placed, or as a part of the table, list, row or grid right around it; and the boxes CSS makes
//! round what stands loose where only such parts do.

use std::rc::Rc;

use ore_core::document::{
    Alignment, Anchor, Approximation, Cell, Clear, Columns, Direction, Extent, Flex, Frame, Gap, Grid, Href, Item,
    Length, List, ListKind, Look, Marker, Px, Share, Side, Sides, Space, Table, VerticalAlign,
};

use super::super::css::{Declared, Dimension, Display, Placement, Stroke, VerticalValue};
use super::super::flow::{LinesKind, stands_alike};
use super::super::tree::{Content, Tag};
use super::boxes::{Container, Role};
use super::cascade::{CellHints, INDENT, Styled, own_room};
use super::computed::{Computed, Standing};
use super::look::{self, By};
use super::stack::{Stack, Stacked};
use super::tables::{RowLook, Section, TableParts, span};
use super::{Builder, Declaration, Element, Ends, Open, Variables};

/// The element being opened.
pub(super) struct Placing<'t> {
    pub tag: &'t Tag,
    pub content: Content,
    pub element: Element,
    pub styled: Styled,
    pub variables: Variables,
    /// Where it goes, where it is a link.
    pub link: Option<Href>,
}

/// Where an element's box stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// Nowhere: it has none of its own.
    Nowhere,
    /// Round its words, in their line.
    Inline,
    /// As a part of the table right around it.
    Part,
    /// As an item of the list right around it.
    Item,
    /// As a box of its own, so.
    Boxed(Role),
}

impl<'s> Builder<'s> {
    /// Opens the element `placing` says, `after` being what a sheet writes after what it holds.
    pub(super) fn place(&mut self, placing: Placing<'_>, after: Vec<&'s [Declaration]>) {
        let Placing { tag, content, element, styled: Styled { declared, display }, variables, link } = placing;
        let name = tag.name.as_str();
        let (place, display) = self.place_of(&declared, display, content);
        let standing = match place {
            Place::Nowhere | Place::Inline => Standing::Inline,
            Place::Boxed(Role::Atom | Role::Aside) => Standing::Apart,
            Place::Part | Place::Item | Place::Boxed(Role::Block | Role::Item) => Standing::Block,
        };
        let opens_link = link.is_some();
        let mut computed = self.compute(name, &declared, standing, link.map(Rc::new));
        if name == "table" {
            computed.cells = CellHints::of(tag);
        }
        let wraps = self.computed().white_space.wraps();
        let sets_breaks = computed.white_space.wraps() != wraps;
        let containers = self.containers.len();
        // It is open as its boxes open: what they start with is its own.
        self.open.push(Open {
            element,
            declared: Declared::default(),
            variables,
            computed,
            closed_children: Default::default(),
            containers,
            ends: Ends::Nothing,
            opens_link: false,
            sets_breaks: false,
            below: Space::default(),
            after,
        });
        let (ends, below) = match place {
            Place::Nowhere => (Ends::Nothing, Space::default()),
            Place::Inline => (self.open_inline(&declared), Space::default()),
            Place::Part => (self.open_part(tag, &declared, display), Space::default()),
            Place::Item => (self.open_item(tag, &declared), Space::default()),
            Place::Boxed(role) => self.open_boxed(role, tag, &declared, display),
        };
        // A box of its own starts with the link and the breaks it is in; else they change here.
        let is_boxed = self.containers.len() > containers;
        if !is_boxed && opens_link {
            let link = self.computed().link.clone();
            self.here().flow.within_link(link.as_deref());
        }
        if !is_boxed && sets_breaks {
            self.here().flow.keep_unbroken(wraps);
        }
        if let Some(open) = self.open.last_mut() {
            open.declared = declared;
            (open.ends, open.below) = (ends, below);
            (open.opens_link, open.sets_breaks) = (opens_link && !is_boxed, sets_breaks && !is_boxed);
        }
    }

    /// What element `name` passes down, standing so in the innermost open one.
    pub(super) fn compute(
        &mut self,
        name: &str,
        declared: &Declared,
        standing: Standing,
        link: Option<Rc<Href>>,
    ) -> Computed {
        let around = self.open.last().map_or(&self.reader, |open| &open.computed);
        around.inside(name, declared, standing, link, self.window, &mut self.names.families)
    }

    /// Where an element shown as `display`, declaring `declared`, stands, and how it is shown there;
    /// closes and opens the boxes no tag did that it doesn't stand in, or does.
    pub(super) fn place_of(&mut self, declared: &Declared, display: Display, content: Content) -> (Place, Display) {
        self.leave_loose(display);
        if display == Display::Contents {
            return (Place::Nowhere, display);
        }
        let is_arranged = matches!(self.container(), Container::Flex(_) | Container::Grid(..));
        let is_aside = declared.position == Some(Placement::Around) || declared.float.flatten().is_some();
        let display = if is_aside || is_arranged { display.blockified() } else { display };
        if display.is_table_part() {
            if !matches!(self.container(), Container::Table(_)) {
                if !self.has_room() {
                    self.approximations.insert(Approximation::NestingCut);
                    return (Place::Boxed(Role::Block), Display::Block);
                }
                self.hold_loose_box();
                self.flush();
                self.open_anonymous(Container::Table(Box::default()));
            }
            return (Place::Part, display);
        }
        if display == Display::ListItem && !is_aside && matches!(self.container(), Container::List(_)) {
            return (Place::Item, display);
        }
        self.hold_loose_box();
        let place = match display {
            _ if is_arranged => Place::Boxed(Role::Item),
            _ if is_aside => Place::Boxed(Role::Aside),
            Display::Inline if self.stands_apart(declared, content) => Place::Boxed(Role::Atom),
            Display::Inline => Place::Inline,
            Display::InlineBlock if self.is_words_alone(declared, content) => Place::Inline,
            Display::InlineBlock | Display::InlineFlex | Display::InlineGrid | Display::InlineTable => {
                Place::Boxed(Role::Atom)
            }
            _ => Place::Boxed(Role::Block),
        };
        (place, display.blockified())
    }

    /// Whether an inline element of words is set down its line by its edges (`vertical-align: top`)
    /// in a size other than the words' around it, which only a box of its own can be.
    fn stands_apart(&mut self, declared: &Declared, content: Content) -> bool {
        let by_edges = matches!(
            declared.vertical,
            Some(VerticalValue::At(
                VerticalAlign::Top
                    | VerticalAlign::Middle
                    | VerticalAlign::Bottom
                    | VerticalAlign::TextTop
                    | VerticalAlign::TextBottom
            ))
        );
        let around = self.computed().font;
        by_edges
            && content == Content::Words
            && (self.compute("", declared, Standing::Inline, None).font - around).abs() > 1.0
    }

    /// Whether a box in a line is no more than the words in it: it draws nothing, has no size and
    /// stands on their baseline. As words, their line may break inside it.
    fn is_words_alone(&mut self, declared: &Declared, content: Content) -> bool {
        let is_level = matches!(declared.vertical, None | Some(VerticalValue::At(VerticalAlign::Baseline)));
        if content != Content::Words || !is_level {
            return false;
        }
        let computed = self.compute("", declared, Standing::Inline, None);
        let by = self.by(&computed);
        let look = Look { position: None, ..look::with_margins(look::look(declared, by), declared, 0.0, by) };
        !look.shows() && declared.layers.is_empty()
    }

    /// Whether what is written here goes in a box no tag opened, round what stands loose right in the
    /// innermost open element.
    pub(super) fn holds_loose(&self) -> bool {
        self.containers.last().is_some_and(|entry| entry.is_anonymous && entry.depth == self.open.len())
    }

    /// Closes the boxes no tag opened here that an element shown as `display` doesn't stand in: one
    /// round loose text before a box of its own, and a table round stray cells after the last.
    fn leave_loose(&mut self, display: Display) {
        while let Some(entry) = self.containers.last().filter(|_| self.holds_loose()) {
            let is_part = display.is_table_part();
            let stays = match &entry.container {
                Container::Table(_) => is_part,
                Container::Cell(_) => !is_part,
                Container::Item(_) => display != Display::ListItem,
                _ => false,
            };
            if stays {
                break;
            }
            self.close_container();
        }
    }

    /// Opens the box CSS makes round text that stands right in a table, a row, a grid or a list.
    pub(super) fn hold_loose(&mut self) {
        // Text after stray cells is no part of the table round them.
        while self.holds_loose() && matches!(self.container(), Container::Table(_)) {
            self.close_container();
        }
        if matches!(self.container(), Container::Flex(_) | Container::Grid(..)) {
            return self.open_anonymous(Container::Frame(Role::Item, Frame::default()));
        }
        self.hold_loose_box();
    }

    /// As [`hold_loose`](Self::hold_loose), for a box, which a row or a grid takes as it is.
    fn hold_loose_box(&mut self) {
        match self.container() {
            Container::Table(parts) => {
                let vertical = parts.vertical().unwrap_or(VerticalAlign::Baseline);
                self.open_anonymous(Container::Cell(Cell { vertical, ..Cell::new(Vec::new()) }));
            }
            Container::List(_) => self.go_on_last_item(),
            _ => {}
        }
    }

    /// What stands loose in a list is under its last item, or, before any, under no marker.
    fn go_on_last_item(&mut self) {
        let last = match &mut self.here().container {
            Container::List(list) => list.items.pop(),
            _ => return,
        };
        let mut item = last.unwrap_or_else(|| Item { marker: Marker::Nothing, ..Item::default() });
        let stacked = Stacked {
            blocks: std::mem::take(&mut item.blocks),
            lead: std::mem::take(&mut item.above),
            trail: std::mem::take(&mut item.below),
        };
        self.open_anonymous(Container::Item(item));
        self.here().stack = Stack::reopened(stacked);
    }

    /// What the lengths and colours of a box whose text is `computed` are measured by.
    pub(super) fn by(&self, computed: &Computed) -> By {
        By { scale: computed.scale(self.window), ink: computed.color, window: self.window }
    }

    /// The box `declared` gives the innermost open element, but for its margins above and below.
    pub(super) fn look(&mut self, declared: &Declared) -> Look {
        let by = self.by(self.computed());
        let mut look = look::look(declared, by);
        // With nothing set to a side before it, there is nothing for it to stand below.
        look.clear = if self.has_floats { look.clear } else { Clear::Nothing };
        self.paint(declared, &mut look);
        look
    }

    /// Sets how the innermost open element sets what is in it across it, where the box around it
    /// doesn't already.
    pub(super) fn align(&mut self, look: &mut Look) {
        let (alignment, direction) = (self.computed().alignment, self.computed().direction);
        let here = self.here();
        look.alignment = (!sits_alike(alignment, here.alignment, direction)).then_some(alignment);
        look.direction = (direction != here.direction).then_some(direction);
    }

    /// Opens the innermost open element's own box.
    pub(super) fn open_own(&mut self, mut container: Container) {
        let look = container.look_mut();
        let (alignment, direction) = look.map_or((None, None), |look| (look.alignment, look.direction));
        let here = self.here();
        let (alignment, direction) = (alignment.unwrap_or(here.alignment), direction.unwrap_or(here.direction));
        self.open_container(container, alignment, direction);
    }

    /// An inline element: its words are its parent's lines, in a box where it draws one.
    fn open_inline(&mut self, declared: &Declared) -> Ends {
        let whole = self.look(declared);
        // How far it is moved from its line, down it alone.
        if let Some(moved) = whole.position.filter(|position| position.from == Anchor::Itself) {
            let px = |side: Option<Length>| side.map(|side| side.of(0.0));
            let up = px(moved.inset.top).map(|down| -down).or(px(moved.inset.bottom)).unwrap_or(0.0);
            if let Some(open) = self.open.last_mut() {
                let raised = &mut open.computed.style.raised;
                *raised = Px::new(raised.get() + up);
            }
        }
        let look = Look {
            fill: whole.fill,
            layers: whole.layers,
            border: whole.border,
            radius: whole.radius,
            shadows: whole.shadows,
            opacity: whole.opacity,
            padding: whole.padding,
            margin: Sides { left: whole.margin.left, right: whole.margin.right, ..Sides::default() },
            ..Look::default()
        };
        let style = self.computed().style;
        let opens = look.shows() || self.sets_its_line();
        if opens && self.here().flow.open_box(look, style) { Ends::InlineBox } else { Ends::Nothing }
    }

    /// Whether the lines of the innermost open element's text are as tall as those of the text around
    /// it: what it says of them holds on every line it is on, whatever is in it there.
    fn sets_its_line(&self) -> bool {
        let around = self.open.len().checked_sub(2).and_then(|around| self.open.get(around));
        let around = around.map_or(self.reader.style, |open| open.computed.style);
        !stands_alike(&self.computed().style, &around)
    }

    /// A part of the table right around it.
    fn open_part(&mut self, tag: &Tag, declared: &Declared, display: Display) -> Ends {
        let mut look = self.look(declared);
        let by = self.by(self.computed());
        let vertical =
            declared.vertical.map(|_| look::vertical(declared.vertical, by).unwrap_or(VerticalAlign::Baseline));
        if display == Display::Caption {
            self.open_own(Container::Caption);
            look.margin = Sides::default();
            self.align(&mut look);
            self.open_own(Container::Frame(Role::Block, Frame { look, ..Frame::default() }));
            return Ends::Nothing;
        }
        if display == Display::Cell {
            self.align(&mut look);
            (look.margin, look.float, look.clear) = (Sides::default(), None, Clear::Nothing);
            let Container::Table(parts) = self.container() else { return Ends::Nothing };
            let is_html = matches!(tag.name.as_str(), "td" | "th");
            let own = if is_html { VerticalAlign::Middle } else { VerticalAlign::Baseline };
            let vertical = vertical.or(parts.vertical()).unwrap_or(own);
            let (across, down) = if is_html { (span(tag, "colspan"), span(tag, "rowspan")) } else { (1, 1) };
            let cell = Cell { look, header: tag.name == "th", span: across, rows: down, vertical, blocks: Vec::new() };
            self.open_own(Container::Cell(cell));
            return Ends::Nothing;
        }
        let Container::Table(parts) = &mut self.here().container else { return Ends::Nothing };
        match display {
            Display::Column => {
                parts.add_column(tag, &look);
                Ends::Nothing
            }
            Display::ColumnGroup => {
                parts.open_column_group(tag, &look);
                Ends::ColumnGroup
            }
            Display::Row => {
                parts.open_row(RowLook::new(look, vertical));
                Ends::Row
            }
            _ => {
                let section = match display {
                    Display::HeaderGroup => Section::Head,
                    Display::FooterGroup => Section::Foot,
                    _ => Section::Body,
                };
                parts.open_group(section, RowLook::new(look, vertical));
                Ends::RowGroup
            }
        }
    }

    /// An item of the list right around it.
    fn open_item(&mut self, tag: &Tag, declared: &Declared) -> Ends {
        let mut look = self.look(declared);
        let by = self.by(self.computed());
        let (above, below) = look::room(declared, 0.0, by);
        self.align(&mut look);
        let computed = self.computed();
        let (marker, inside) = (computed.marker.unwrap_or_default(), computed.inside);
        let number = tag.attribute("value").and_then(|value| value.trim().parse().ok());
        let Container::List(list) = &mut self.here().container else { return Ends::Nothing };
        // The first counts from where the list does, whatever stands loose before it.
        let start = match list.kind {
            ListKind::Numbers { start } if list.items.len() == 1 && list.items[0].marker == Marker::Nothing => {
                Some(start)
            }
            _ => None,
        };
        let number = number.or(start).filter(|_| list.kind != ListKind::Bullets);
        self.open_own(Container::Item(Item { above, below, look, marker, inside, number, blocks: Vec::new() }));
        Ends::Nothing
    }

    /// An element with a box of its own, or, where that draws nothing and takes no room, on lines
    /// of its own: what it ends, and the room below it.
    fn open_boxed(&mut self, role: Role, tag: &Tag, declared: &Declared, display: Display) -> (Ends, Space) {
        let name = tag.name.as_str();
        let by = self.by(self.computed());
        if matches!(name, "html" | "body") && role == Role::Block && self.containers.is_empty() {
            return (self.open_page(tag, declared, Inner::of(tag, declared, display)), Space::default());
        }
        let own = own_room(name, self.open.iter().rev().skip(1).any(|open| is_list(&open.element.name)));
        let mut look = self.look(declared);
        let inner = Inner::of(tag, declared, display);
        let is_level = role != Role::Item;
        if !self.has_room() && (is_level || inner.is_container()) {
            let is_cut = role != Role::Block || inner.is_container() || look.shows();
            if is_cut {
                self.approximations.insert(Approximation::NestingCut);
            }
            if role == Role::Item {
                self.open_own(Container::Frame(role, Frame { look, ..Frame::default() }));
                return (Ends::Nothing, Space::default());
            }
            return self.open_lines(name, look::room(declared, own, by));
        }
        self.align(&mut look);
        if role != Role::Block {
            look = look::with_margins(look, declared, own, by);
            if role == Role::Item {
                self.arrange(declared, &mut look);
            }
            if role == Role::Aside {
                self.note_aside(&look);
            }
            let vertical = look::vertical(declared.vertical, by).filter(|_| role == Role::Atom);
            let (outer, held) = if inner.is_container() { inner.split(look) } else { (look, Look::default()) };
            let frame = Frame { look: outer, link: self.box_link(), vertical, blocks: Vec::new() };
            self.open_own(Container::Frame(role, frame));
            if inner.is_container() {
                self.open_inner(inner, tag, declared, held);
            }
            return (Ends::Nothing, Space::default());
        }
        let (above, below) = look::room(declared, own, by);
        if inner == Inner::Lines && !look.shows() && look.alignment.is_none() && look.direction.is_none() {
            return self.open_lines(name, (above, below));
        }
        self.flush();
        self.add_room(above);
        match inner {
            Inner::Lines => {
                let link = self.box_link();
                self.open_own(Container::Frame(role, Frame { look, link, ..Frame::default() }));
            }
            Inner::Quote => {
                let link = self.box_link();
                self.open_own(Container::Quote(Frame { look, link, ..Frame::default() }));
            }
            _ => self.open_inner(inner, tag, declared, look),
        }
        (Ends::Nothing, below)
    }

    /// An element with no box of its own: its lines are apart from what is around it by `room`, or
    /// go on in the paragraph around them.
    fn open_lines(&mut self, name: &str, (above, below): (Space, Space)) -> (Ends, Space) {
        let is_paragraph = name == "p"
            || !above.is_none()
            || !below.is_none()
            || matches!(name.as_bytes(), [b'h', b'1'..=b'6'])
            || self.computed().kind == LinesKind::Preformatted && matches!(name, "pre" | "listing");
        if is_paragraph {
            self.flush();
            self.add_room(above);
        } else {
            let joins = self.computed().indent.is_zero();
            self.end_line(joins);
        }
        let around = self.here().flow.suspend();
        (if is_paragraph { Ends::Paragraph(around) } else { Ends::Line(around) }, below)
    }

    /// Opens what `inner` arranges what it holds in, in the box `look`.
    pub(super) fn open_inner(&mut self, inner: Inner, tag: &Tag, declared: &Declared, look: Look) {
        let by = self.by(self.computed());
        let px = |length: Option<Dimension>| length.map_or(Default::default(), |length| look::px(length, by.scale));
        let gap = Gap { across: px(declared.gap[1]), down: px(declared.gap[0]) };
        let container = match inner {
            Inner::Table => {
                let collapse = declared.collapse == Some(true);
                let [across, down] = declared.spacing.filter(|_| !collapse).unwrap_or([Dimension::ZERO; 2]);
                let spacing = Gap { across: look::px(across, by.scale), down: look::px(down, by.scale) };
                let fixed = declared.fixed == Some(true);
                Container::Table(Box::new(TableParts::new(Table {
                    look,
                    spacing,
                    collapse,
                    fixed,
                    ..Table::default()
                })))
            }
            Inner::Flex => {
                let (axis, reversed) = declared.axis.unwrap_or_default();
                Container::Flex(Flex {
                    look,
                    items: Vec::new(),
                    axis,
                    reversed,
                    wrap: declared.wrap.unwrap_or(false),
                    justify: declared.justify.unwrap_or_default(),
                    cross: declared.cross.unwrap_or_default(),
                    gap,
                })
            }
            Inner::Grid => {
                let grid = Grid {
                    look,
                    items: Vec::new(),
                    columns: declared.columns.clone().unwrap_or_default(),
                    rows: declared.rows.clone().unwrap_or_default(),
                    across: declared.across.unwrap_or_default(),
                    down: declared.cross.unwrap_or_default(),
                    gap,
                };
                Container::Grid(grid, declared.areas.clone())
            }
            Inner::List | Inner::Lines | Inner::Quote => Container::List(self.list(tag, declared, look)),
        };
        self.open_own(container);
    }

    fn list(&mut self, tag: &Tag, declared: &Declared, mut look: Look) -> List {
        let kind = if tag.name == "ol" {
            let start = tag.attribute("start").and_then(|n| n.trim().parse().ok()).unwrap_or(1);
            ListKind::Numbers { start }
        } else {
            ListKind::Bullets
        };
        // Its markers stand in its padding, on the side its lines start from.
        let is_rtl = self.computed().direction == Direction::RightToLeft;
        let start = if is_rtl { 1 } else { 3 };
        let side = if is_rtl { &mut look.padding.right } else { &mut look.padding.left };
        let indent = match (declared.padding[start], declared.margin[start]) {
            (Some(_), _) => Some(std::mem::take(side)),
            (None, Some(_)) => INDENT.length(super::Scale::ROOT),
            (None, None) => None,
        };
        List { kind, look, indent, items: Vec::new() }
    }

    /// The link the innermost open element is in, for the first box round what goes there.
    fn box_link(&mut self) -> Option<Href> {
        let computed = self.open.last_mut().map(|open| &mut open.computed)?;
        if std::mem::replace(&mut computed.is_link_boxed, true) {
            return None;
        }
        computed.link.as_deref().cloned()
    }

    /// Sets how a box stands in the row or the grid right around it, as `declared` says: set to no
    /// side, though it may be placed.
    pub(super) fn arrange(&mut self, declared: &Declared, look: &mut Look) {
        (look.float, look.clear) = (None, Clear::Nothing);
        look.share = look::share(declared, self.by(self.computed()));
        self.note_aside(look);
        let Container::Grid(grid, areas) = self.container() else { return };
        let columns = match &grid.columns {
            Columns::Named(tracks) => tracks.len(),
            Columns::Repeated { .. } => 0,
        };
        let named = declared.area.as_deref().and_then(|name| areas.as_ref()?.place(name));
        let lines = [declared.column.tracks(columns), declared.row.tracks(grid.rows.len())];
        [look.share.column, look.share.row] = named.unwrap_or(lines);
    }

    /// Notes a box out of the page's flow: what follows one set to a side may stand below it, and
    /// what a placed one is placed by is a box, whatever it draws.
    pub(super) fn note_aside(&mut self, look: &Look) {
        self.has_floats |= look.float.is_some();
        if !look.is_placed() {
            return;
        }
        for entry in self.containers.iter_mut().rev() {
            if entry.container.look_mut().is_some_and(|look| look.position.is_some()) {
                entry.anchors = true;
                return;
            }
        }
    }
}

/// How a box arranges what it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Inner {
    Lines,
    Quote,
    List,
    Table,
    Flex,
    Grid,
}

impl Inner {
    fn of(tag: &Tag, declared: &Declared, display: Display) -> Self {
        let name = tag.name.as_str();
        match display {
            Display::Table | Display::InlineTable => Self::Table,
            Display::Flex | Display::InlineFlex => Self::Flex,
            Display::Grid | Display::InlineGrid => Self::Grid,
            _ if is_list(name) => Self::List,
            _ if name == "blockquote" && !is_indent(tag, declared) => Self::Quote,
            _ => Self::Lines,
        }
    }

    pub fn is_container(self) -> bool {
        matches!(self, Self::List | Self::Table | Self::Flex | Self::Grid)
    }

    /// `look` as that of a frame that says where a box stands, and that of the box inside it.
    fn split(self, look: Look) -> (Look, Look) {
        if self == Self::Table {
            return standing_apart(look);
        }
        // As tall as the frame, for what it holds to be set down it.
        let height = look.height.map(|_| Length::FULL);
        let min_height = look.min_height.filter(|_| height.is_none());
        (look, Look { height, min_height, ..Look::default() })
    }
}

/// Whether the `<blockquote>` `tag` is words set in from the side rather than anyone else's: what the
/// editors of Gmail and Apple Mail indent with, a quote that says it has no line beside it.
fn is_indent(tag: &Tag, declared: &Declared) -> bool {
    let is_cited = tag.attribute("type").is_some_and(|kind| kind.eq_ignore_ascii_case("cite"));
    !is_cited && declared.border[3].stroke == Some(Stroke::Nothing)
}

/// `look` as that of a frame that only says where a table or a picture stands, and that of the table
/// or picture: a share of the room it is in is the frame's to take.
pub(super) fn standing_apart(look: Look) -> (Look, Look) {
    let is_share = look.width.and_then(Extent::length).is_some_and(Length::is_share);
    let outer = Look {
        margin: look.margin,
        float: look.float,
        clear: look.clear,
        position: look.position,
        share: look.share,
        width: look.width.filter(|_| is_share),
        ..Look::default()
    };
    let held = Look {
        margin: Sides::default(),
        float: None,
        clear: Clear::Nothing,
        position: None,
        share: Share::default(),
        width: if is_share { Some(Extent::Length(Length::FULL)) } else { look.width },
        ..look
    };
    (outer, held)
}

fn is_list(name: &str) -> bool {
    matches!(name, "ul" | "ol" | "menu" | "dir")
}

/// Whether what a box that runs `direction` holds sits alike set as `a` and as `b`: against the side
/// its lines start from, it is where it would be anyway.
fn sits_alike(a: Alignment, b: Alignment, direction: Direction) -> bool {
    let start = if direction == Direction::LeftToRight { Side::Left } else { Side::Right };
    let sits = |alignment: Alignment| match alignment.side {
        Side::Start => (start, false),
        side => (side, alignment.boxes && side != start),
    };
    sits(a) == sits(b)
}
