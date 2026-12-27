//! The declarations an element's styles make, property by property, as values still relative to what
//! the element is in ([`Declared`]).

mod arranging;
mod backgrounds;
mod boxes;
mod text;
mod undrawn;
mod wide;

use ore_core::document::{
    Alignment, Axis, Clear, Columns, Cross, Direction, Float, Justify, Marker, Overflow, PictureFit, Split, Track,
};

pub(crate) use arranging::{Areas, Between};
pub(crate) use backgrounds::{LayerPaint, LayerSizeValue, ShadowValue};
pub(crate) use boxes::{BorderSide, Placement, Stroke};
pub(crate) use text::{CaseValue, FamilyValue, FontSize, LineValue, VerticalValue, WeightValue, WhiteSpace};
use undrawn::Undrawn;

use super::{ColorSchemes, Declaration, Dimension, Ink, Scale, Variables};

/// How an element takes part in the page's layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Display {
    None,
    /// No box of its own: what it holds stands where it does.
    Contents,
    Block,
    Inline,
    InlineBlock,
    Flex,
    InlineFlex,
    Grid,
    InlineGrid,
    Table,
    InlineTable,
    HeaderGroup,
    RowGroup,
    FooterGroup,
    Row,
    Cell,
    ColumnGroup,
    Column,
    Caption,
    ListItem,
}

impl Display {
    /// As a box out of the line it was written in takes part: one set to a side or placed, or one
    /// of a flexible row's.
    pub fn blockified(self) -> Self {
        match self {
            Self::Inline | Self::InlineBlock => Self::Block,
            Self::InlineFlex => Self::Flex,
            Self::InlineGrid => Self::Grid,
            Self::InlineTable => Self::Table,
            Self::Block | Self::Flex | Self::Grid | Self::Table | Self::ListItem | Self::None | Self::Contents => self,
            _ => Self::Block,
        }
    }

    /// Whether it is a part of a table, which only a table holds.
    pub fn is_table_part(self) -> bool {
        matches!(
            self,
            Self::HeaderGroup
                | Self::RowGroup
                | Self::FooterGroup
                | Self::Row
                | Self::Cell
                | Self::ColumnGroup
                | Self::Column
                | Self::Caption
        )
    }
}

/// The declarations an element's styles make, `None` where they say nothing; the last of a
/// property wins, as [`Declared::apply`] is called in cascade order.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Declared {
    pub display: Option<Display>,
    pub(in crate::document) visibility_hidden: Option<bool>,
    pub opacity: Option<f32>,
    /// Cut to nothing (`clip: rect(0, 0, 0, 0)`), as a page hides what only a screen reader says.
    pub(in crate::document) clipped: bool,

    pub color: Option<Ink>,
    /// What its letters are filled with, where that isn't its colour (`-webkit-text-fill-color`).
    pub letter_ink: Option<Ink>,
    pub background: Option<Ink>,
    /// What is painted over it, the first over the rest, and how: a list shorter than the paints
    /// starts over.
    pub layers: Vec<LayerPaint>,
    pub layer_sizes: Vec<LayerSizeValue>,
    pub layer_places: Vec<[Dimension; 2]>,
    pub layer_repeats: Vec<[bool; 2]>,
    pub shadows: Vec<ShadowValue>,

    pub font_size: Option<FontSize>,
    pub weight: Option<WeightValue>,
    pub italic: Option<bool>,
    /// Whether its small letters are drawn as small capitals.
    pub small_caps: Option<bool>,
    pub family: Option<FamilyValue>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    pub overline: Option<bool>,
    /// The colour of the lines under, through and over it.
    pub rule: Option<Ink>,
    pub white_space: Option<WhiteSpace>,
    pub align: Option<Alignment>,
    pub direction: Option<Direction>,
    pub indent: Option<Dimension>,
    pub line: Option<LineValue>,
    pub letters: Option<Dimension>,
    pub words: Option<Dimension>,
    /// Whether its lines may break inside its words.
    pub split: Option<Split>,
    pub case: Option<CaseValue>,
    pub vertical: Option<VerticalValue>,

    pub width: Option<Dimension>,
    pub min_width: Option<Dimension>,
    pub max_width: Option<Dimension>,
    pub height: Option<Dimension>,
    pub min_height: Option<Dimension>,
    pub max_height: Option<Dimension>,
    /// Whether its width and height take in its padding and frame (`box-sizing: border-box`)
    /// rather than measure its content alone, as CSS starts out.
    pub border_box: Option<bool>,
    /// Top, right, bottom, left.
    pub padding: [Option<Dimension>; 4],
    pub margin: [Option<Dimension>; 4],
    pub border: [BorderSide; 4],
    /// Top left, top right, bottom right, bottom left.
    pub radius: [Option<Dimension>; 4],
    pub overflow: Option<Overflow>,
    /// The side it is set to; `Some(None)` where it is said to be set to none.
    pub float: Option<Option<Float>>,
    pub clear: Option<Clear>,
    pub position: Option<Placement>,
    /// Top, right, bottom, left.
    pub inset: [Option<Dimension>; 4],
    pub layer: Option<i16>,
    pub fit: Option<PictureFit>,

    /// The way a flexible row runs, and whether from its end.
    pub axis: Option<(Axis, bool)>,
    pub wrap: Option<bool>,
    pub justify: Option<Justify>,
    pub cross: Option<Cross>,
    /// Where a grid's boxes sit across their places.
    pub across: Option<Cross>,
    /// Where it sits across the row it is in (`align-self`).
    pub cross_self: Option<Cross>,
    /// The room between rows, and between columns.
    pub gap: [Option<Dimension>; 2],
    pub grow: Option<f32>,
    pub shrink: Option<f32>,
    /// How long it is along its row before either, `auto` for its own size.
    pub basis: Option<Dimension>,
    pub order: Option<i16>,
    pub columns: Option<Columns>,
    pub rows: Option<Vec<Track>>,
    pub areas: Option<Areas>,
    /// The lines of its grid it stands between.
    pub column: Between,
    pub row: Between,
    /// The area of its grid it stands in, by its name.
    pub area: Option<String>,

    /// The room between a table's cells, across and down.
    pub spacing: Option<[Dimension; 2]>,
    pub collapse: Option<bool>,
    /// Its columns are as wide as its first row says (`table-layout: fixed`).
    pub fixed: Option<bool>,
    pub marker: Option<Marker>,
    pub inside: Option<bool>,
    /// The words a sheet writes in a box it makes (`content`).
    pub content: Option<String>,
    /// What is painted behind it shows through its letters alone (`background-clip: text`).
    pub clips_to_text: bool,
    /// The colour schemes it reads in (`color-scheme`, or WebKit's first name for it,
    /// `supported-color-schemes`): the page's, on its root element.
    pub color_scheme: Option<ColorSchemes>,
    /// What it asks for that Ore doesn't draw.
    pub undrawn: Undrawn,
}

/// What a declaration's `inherit` and `revert` stand for.
#[derive(Clone, Copy)]
pub(crate) struct Around<'a> {
    /// What the element around says, and what its lengths are measured by.
    pub parent: &'a Declared,
    pub by: Scale,
    /// A browser's own styles for the element.
    pub defaults: &'a dyn Fn() -> Declared,
}

impl Declared {
    /// What a `style` attribute declares, its important declarations last.
    pub fn read(style: &str) -> Self {
        let mut declared = Self::default();
        let all = super::declarations(style);
        let nothing = Self::default();
        let around = Around { parent: &nothing, by: Scale::ROOT, defaults: &Self::default };
        for important in [false, true] {
            declared.apply_all(&all, important, &Variables::default(), around);
        }
        declared
    }

    /// Applies those of `declarations` that are `important` or not, in order, any `var(…)` custom
    /// properties in them from `variables`.
    pub fn apply_all(
        &mut self,
        declarations: &[Declaration],
        important: bool,
        variables: &Variables,
        around: Around<'_>,
    ) {
        for declaration in declarations.iter().filter(|declaration| declaration.important == important) {
            if declaration.property.starts_with("--") {
                continue;
            }
            let Some(value) = variables.resolve(&declaration.value) else { continue };
            if !self.apply_wide(&declaration.property, value.trim(), around) {
                self.apply(&declaration.property, value.trim());
            }
        }
    }

    /// Whether nothing of the element shows: `display: none`, `visibility: hidden`, `opacity: 0`,
    /// or a height or width of zero with its overflow hidden. Not Outlook's own `mso-hide: all`,
    /// which hides from it alone what another program shows.
    pub fn hidden(&self) -> bool {
        let none = |size: Option<Dimension>| size.is_some_and(Dimension::is_zero);
        let [top, right, bottom, left] = self.padding.map(|side| side.is_none_or(Dimension::is_zero));
        let flat = (none(self.max_height) || none(self.height)) && top && bottom;
        let thin = (none(self.max_width) || none(self.width)) && right && left;
        self.display == Some(Display::None)
            || self.visibility_hidden == Some(true)
            || self.opacity == Some(0.0)
            || self.clipped && self.position == Some(Placement::Around)
            || (flat || thin) && self.overflow.is_some_and(|overflow| overflow != Overflow::Shows)
    }

    /// Applies one declaration, leaving what was declared before it where it is no value of
    /// `property`.
    pub fn apply(&mut self, property: &str, value: &str) {
        let lower = value.to_ascii_lowercase();
        // WebKit's first names for what CSS has since taken up.
        let property = property.strip_prefix("-webkit-").unwrap_or(property);
        self.undrawn.note(property, &lower);
        let _read = self.apply_kind(property, &lower)
            || self.apply_text(property, value, &lower)
            || self.apply_background(property, value, &lower)
            || self.apply_arranging(property, value, &lower)
            || self.apply_box(property, &lower);
    }

    /// What the element is and whether it shows.
    fn apply_kind(&mut self, property: &str, keyword: &str) -> bool {
        match property {
            "display" => self.display = display(keyword).or(self.display),
            "visibility" => {
                self.visibility_hidden = match keyword {
                    "hidden" | "collapse" => Some(true),
                    "visible" => Some(false),
                    _ => self.visibility_hidden,
                }
            }
            "opacity" => {
                let share = match keyword.strip_suffix('%') {
                    Some(percent) => super::number(percent).map(|n| n / 100.0),
                    None => super::number(keyword),
                };
                self.opacity = share.map(|share| share.clamp(0.0, 1.0)).or(self.opacity);
            }
            "clip" => {
                let zero = |arguments: &str| {
                    let mut sides = arguments.split([',', ' ']).filter(|side| !side.is_empty()).peekable();
                    sides.peek().is_some() && sides.all(|side| matches!(side, "0" | "0px" | "1px" | "auto"))
                };
                self.clipped = super::function(keyword).is_some_and(|(name, sides)| name == "rect" && zero(sides));
            }
            "clip-path" => {
                self.clipped = matches!(keyword, "inset(50%)" | "inset(100%)" | "circle(0)" | "circle(0px)");
            }
            "color-scheme" | "supported-color-schemes" => {
                self.color_scheme = ColorSchemes::parse(keyword).or(self.color_scheme);
            }
            _ => return false,
        }
        true
    }
}

fn display(keyword: &str) -> Option<Display> {
    Some(match keyword {
        "none" => Display::None,
        "contents" => Display::Contents,
        "inline" => Display::Inline,
        "inline-block" => Display::InlineBlock,
        "inline-flex" | "-webkit-inline-flex" | "-webkit-inline-box" | "inline flex" => Display::InlineFlex,
        "inline-grid" | "inline grid" => Display::InlineGrid,
        "inline-table" | "inline table" => Display::InlineTable,
        "flex" | "-webkit-flex" | "-webkit-box" | "block flex" => Display::Flex,
        "grid" | "block grid" => Display::Grid,
        "table" | "block table" => Display::Table,
        "table-header-group" => Display::HeaderGroup,
        "table-row-group" => Display::RowGroup,
        "table-footer-group" => Display::FooterGroup,
        "table-row" => Display::Row,
        "table-cell" => Display::Cell,
        "table-column-group" => Display::ColumnGroup,
        "table-column" => Display::Column,
        "table-caption" => Display::Caption,
        "list-item" => Display::ListItem,
        "block" | "flow-root" | "block flow" | "block flow-root" => Display::Block,
        _ => return None,
    })
}
