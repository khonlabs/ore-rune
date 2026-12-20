//! What an element's styles declare: from its `style` attribute and the page's style sheets, in
//! the order CSS applies them. What is kept is what lays a message's page out and shows it: what
//! hides, how boxes take room, frame and fill, how text is set, and the colour schemes the page
//! reads in. What would run, load fonts, animate or reach outside the message's own area (scripts,
//! positions, transforms) is not read, but what of the page's layout its drawing only comes near
//! is noted ([`Declared::approximations`]).

mod media;
mod schemes;
mod selectors;
mod sheet;
mod values;
mod variables;

use ore_core::document::{Approximation, Approximations, BackdropFit, Color, Cross, Justify, Side, VerticalAlign};

pub(crate) use media::Media;
pub(crate) use schemes::ColorSchemes;
pub(crate) use selectors::Ancestor;
pub(crate) use sheet::{
    Budget, Element, MAX_ANCESTORS, MAX_MEDIA_NESTING, MAX_SIBLINGS, Sheet, block_end, skip_at_rule, without_comments,
};
pub(crate) use values::{Dimension, color, dimension, legacy_color, length};
pub(crate) use variables::Variables;

/// One `property: value` of a declaration block.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Declaration {
    /// In lowercase.
    pub property: String,
    /// Trimmed, as written: a picture's address keeps its case.
    pub value: String,
    pub important: bool,
}

/// The declarations of a block (`a: b; c: d !important`). A `;` inside brackets or quotes (a
/// `data:` address) is part of its value.
pub(crate) fn declarations(block: &str) -> impl Iterator<Item = Declaration> + '_ {
    split_outside(block, ';').filter_map(|declaration| {
        let (property, value) = declaration.split_once(':')?;
        let property = property.trim().to_ascii_lowercase();
        let value = value.trim();
        let (value, important) = match value.len().checked_sub("!important".len()) {
            Some(at) if value.is_char_boundary(at) && value[at..].eq_ignore_ascii_case("!important") => {
                (value[..at].trim_end(), true)
            }
            _ => (value, false),
        };
        (!property.is_empty() && !value.is_empty()).then(|| Declaration {
            property,
            value: value.to_owned(),
            important,
        })
    })
}

/// `text` split at each `separator` that is outside brackets and quotes.
fn split_outside(text: &str, separator: char) -> impl Iterator<Item = &str> {
    let mut depth = 0usize;
    let mut quote = None;
    let mut start = 0;
    let mut pieces = Vec::new();
    for (index, c) in text.char_indices() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth = depth.saturating_sub(1),
            (None, c) if c == separator && depth == 0 => {
                pieces.push(&text[start..index]);
                start = index + c.len_utf8();
            }
            _ => {}
        }
    }
    pieces.push(&text[start..]);
    pieces.into_iter()
}

/// The words of a value, split at whitespace outside brackets: `1px solid rgb(0, 0, 0)` is three.
fn words(value: &str) -> Vec<&str> {
    let mut words = Vec::new();
    for piece in split_outside(value, ' ') {
        words.extend(piece.split(['\t', '\n', '\r']).filter(|word| !word.is_empty()));
    }
    words
}

/// How an element takes part in the page's layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Display {
    None,
    Block,
    Inline,
    InlineBlock,
    Flex,
    Table,
    InlineTable,
    HeaderGroup,
    RowGroup,
    FooterGroup,
    Row,
    Cell,
    ColumnGroup,
    Column,
    TableCaption,
    ListItem,
}

/// How large an element's text is, as declared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FontSize {
    Px(f32),
    /// Times the size of the text around it (`1.2em`, `120%`, `larger`).
    Times(f32),
    /// Times the reader's own size (`small`, `x-large`, `1rem`).
    Reading(f32),
}

/// How tall an element's lines are, as declared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LineValue {
    /// The text's own: what the reader sets.
    Normal,
    Times(f32),
    Px(f32),
    /// Times the element's font size, which an `em` or percentage is.
    Em(f32),
}

/// The room between an element's letters, as declared (`letter-spacing`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LetterValue {
    /// The font's own.
    Normal,
    Px(f32),
    /// Times the element's font size.
    Em(f32),
}

/// The case an element's text is drawn in, as declared (`text-transform`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaseValue {
    /// As written: `none`, and the transforms Ore can't draw (`capitalize`, `full-width`), which
    /// leave the words as the page wrote them rather than in a case around them.
    AsWritten,
    Upper,
    Lower,
}

/// What becomes of the spaces and line ends in an element's text, and where its lines may break
/// (`white-space`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum WhiteSpace {
    /// Spaces run together, and lines break where they must: `normal`.
    #[default]
    Normal,
    /// Spaces run together, and lines break only where written: `nowrap`.
    Unbroken,
    /// Spaces and line ends kept, and lines break only where written: `pre`.
    Kept,
    /// Spaces and line ends kept, and lines break where they must too: `pre-wrap`, `pre-line`,
    /// `break-spaces`.
    KeptWrapping,
}

impl WhiteSpace {
    /// Whether spaces and line ends are kept as written.
    pub(crate) fn keeps(self) -> bool {
        matches!(self, Self::Kept | Self::KeptWrapping)
    }

    /// Whether lines break where they must, as well as where written.
    pub(crate) fn wraps(self) -> bool {
        matches!(self, Self::Normal | Self::KeptWrapping)
    }
}

/// One side's frame line, as declared.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct BorderSide {
    pub width: Option<Dimension>,
    /// Whether its style draws a line: `none` and `hidden` don't, and CSS starts every side at none.
    pub drawn: Option<bool>,
    pub color: Option<Color>,
}

/// The declarations an element's styles make, `None` where they say nothing; the last of a
/// property wins, as [`Declared::apply`] is called in cascade order.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Declared {
    pub display: Option<Display>,
    visibility_hidden: bool,
    transparent: bool,
    mso_hidden: bool,
    /// Its `max-height` is zero.
    zero_max_height: bool,
    overflow_hidden: bool,
    pub color: Option<Color>,
    pub background: Option<Color>,
    /// The address of the picture behind it.
    pub backdrop: Option<String>,
    pub backdrop_fit: Option<BackdropFit>,
    pub font_size: Option<FontSize>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    /// In a fixed-width face.
    pub mono: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    pub white_space: Option<WhiteSpace>,
    pub align: Option<Side>,
    pub line: Option<LineValue>,
    pub letters: Option<LetterValue>,
    pub case: Option<CaseValue>,
    pub vertical: Option<VerticalAlign>,
    pub width: Option<Dimension>,
    pub min_width: Option<Dimension>,
    pub max_width: Option<Dimension>,
    pub height: Option<Dimension>,
    pub min_height: Option<Dimension>,
    /// Whether its width and height take in its padding and frame (`box-sizing: border-box`)
    /// rather than measure its content alone, as CSS starts out.
    pub border_box: Option<bool>,
    /// Top, right, bottom, left.
    pub padding: [Option<Dimension>; 4],
    pub margin: [Option<Dimension>; 4],
    pub border: [BorderSide; 4],
    /// Top left, top right, bottom right, bottom left.
    pub radius: [Option<Dimension>; 4],
    /// A flexible row runs down rather than across.
    pub column: Option<bool>,
    pub wrap: Option<bool>,
    pub justify: Option<Justify>,
    pub cross: Option<Cross>,
    /// Where it sits across the row it is in (`align-self`).
    pub cross_self: Option<Cross>,
    pub gap: Option<Dimension>,
    pub grow: Option<f32>,
    pub spacing: Option<Dimension>,
    pub collapse: Option<bool>,
    /// The colour schemes it reads in (`color-scheme`, or WebKit's first name for it,
    /// `supported-color-schemes`): the page's, on its root element.
    pub color_scheme: Option<ColorSchemes>,
    /// Placed by coordinates: `position: absolute` or `fixed`.
    positioned: bool,
    /// Set to one side, with the page flowing round it: `float`, or an HTML `align` that floats.
    pub floated: bool,
    /// Its children set on a grid: `display: grid` or `inline-grid`.
    grid: bool,
    /// Filled with colours blending into one another: a `*-gradient()` behind it.
    gradient: bool,
}

impl Declared {
    /// What a `style` attribute declares, its important declarations last.
    #[cfg(test)]
    pub fn read(style: &str) -> Self {
        let mut declared = Self::default();
        let all: Vec<Declaration> = declarations(style).collect();
        declared.apply_all(&all, false);
        declared.apply_all(&all, true);
        declared
    }

    /// Applies those of `declarations` that are `important` or not, in order.
    #[cfg(test)]
    pub fn apply_all(&mut self, declarations: &[Declaration], important: bool) {
        self.apply_all_with(declarations, important, &Variables::default());
    }

    /// Applies those of `declarations` that are `important` or not, substituting any `var(…)`
    /// custom properties from `vars`.
    pub fn apply_all_with(&mut self, declarations: &[Declaration], important: bool, vars: &Variables) {
        for declaration in declarations.iter().filter(|declaration| declaration.important == important) {
            if declaration.property.starts_with("--") {
                continue;
            }
            if let Some(resolved) = vars.resolve(&declaration.value) {
                self.apply(&declaration.property, &resolved);
            }
        }
    }

    /// Whether nothing of the element shows: `display: none`, `visibility: hidden`, `opacity: 0`,
    /// Outlook's `mso-hide: all`, or a height of zero with its overflow hidden.
    pub fn hidden(&self) -> bool {
        self.display == Some(Display::None)
            || self.visibility_hidden
            || self.transparent
            || self.mso_hidden
            || ((self.zero_max_height || self.height.is_some_and(is_zero_length)) && self.overflow_hidden)
    }

    /// What drawing the element comes near rather than lays it out as declared. A box floated
    /// across the whole of what holds it sits on lines of its own as drawn.
    pub fn approximations(&self) -> Approximations {
        let floated = self.floated && self.width != Some(Dimension::Percent(100.0));
        let kinds = [
            (self.positioned, Approximation::Positioned),
            (floated, Approximation::Floated),
            (self.grid, Approximation::Grid),
            (self.gradient, Approximation::Gradient),
        ];
        kinds.into_iter().filter_map(|(made, kind)| made.then_some(kind)).collect()
    }

    /// Applies one declaration.
    pub fn apply(&mut self, property: &str, value: &str) {
        let lower = value.to_ascii_lowercase();
        let keyword = lower.as_str();
        match property {
            "display" => {
                if let Some(display) = display(keyword) {
                    self.display = Some(display);
                    self.grid = matches!(keyword, "grid" | "inline-grid");
                }
            }
            "position" => self.positioned = matches!(keyword, "absolute" | "fixed"),
            "float" => self.floated = matches!(keyword, "left" | "right" | "inline-start" | "inline-end"),
            "visibility" => self.visibility_hidden = matches!(keyword, "hidden" | "collapse"),
            "opacity" => self.transparent = values::number(keyword) == Some(0.0),
            "mso-hide" => self.mso_hidden = keyword == "all",
            "max-height" => self.zero_max_height = dimension(keyword).is_some_and(is_zero_length),
            "height" | "block-size" => self.height = dimension(keyword),
            "overflow" | "overflow-y" => self.overflow_hidden = matches!(keyword, "hidden" | "clip"),
            "color" => self.color = color(keyword).or(self.color),
            "background-color" => self.background = color(keyword).or(self.background),
            "background-image" => {
                self.backdrop = picture_address(value).or(self.backdrop.take());
                self.gradient = keyword.contains("gradient(");
            }
            "background-size" => self.backdrop_fit = backdrop_fit(keyword).or(self.backdrop_fit),
            "background-repeat" if keyword == "no-repeat" => {
                self.backdrop_fit = self.backdrop_fit.or(Some(BackdropFit::Cover));
            }
            "background" => self.background_shorthand(value),
            "font-size" => self.font_size = font_size(keyword).or(self.font_size),
            "font-weight" => self.bold = weight(keyword).or(self.bold),
            "font-style" => self.italic = Some(keyword == "italic" || keyword.starts_with("oblique")),
            "font-family" => self.mono = Some(is_monospace(keyword)),
            "font" => self.font_shorthand(keyword),
            "text-decoration" | "text-decoration-line" => {
                self.underline = Some(keyword.contains("underline"));
                self.strike = Some(keyword.contains("line-through"));
            }
            "white-space" => self.white_space = white_space(keyword).or(self.white_space),
            "text-align" => self.align = side(keyword).or(self.align),
            "line-height" => self.line = line_value(keyword).or(self.line),
            "letter-spacing" => self.letters = letter_value(keyword).or(self.letters),
            "text-transform" => self.case = case_value(keyword).or(self.case),
            "vertical-align" => self.vertical = vertical(keyword).or(self.vertical),
            "width" | "inline-size" => self.width = dimension(keyword),
            "min-width" | "min-inline-size" => self.min_width = dimension(keyword),
            "min-height" | "min-block-size" => self.min_height = dimension(keyword),
            "max-width" | "max-inline-size" => self.max_width = dimension(keyword).filter(|d| *d != Dimension::Auto),
            "box-sizing" => self.border_box = Some(keyword == "border-box"),
            "padding" => sides(keyword, &mut self.padding),
            "margin" => sides(keyword, &mut self.margin),
            "border" => {
                let side = border_side(keyword);
                self.border = [side; 4];
            }
            "border-width" => each_side(keyword, |index, word| self.border[index].width = border_width(word)),
            "border-style" => each_side(keyword, |index, word| self.border[index].drawn = Some(drawn(word))),
            "border-color" => each_side(keyword, |index, word| self.border[index].color = color(word)),
            "border-radius" => {
                let before_slash = keyword.split('/').next().unwrap_or_default();
                let corners = words(before_slash);
                if let Some(radii) = four(&corners) {
                    self.radius = radii.map(dimension);
                }
            }
            "border-collapse" => self.collapse = Some(keyword == "collapse"),
            "border-spacing" => self.spacing = words(keyword).first().and_then(|word| dimension(word)),
            "flex-direction" => self.column = Some(keyword.starts_with("column")),
            "flex-wrap" => self.wrap = Some(keyword.starts_with("wrap")),
            "flex-flow" => {
                for word in words(keyword) {
                    match word {
                        "row" | "row-reverse" => self.column = Some(false),
                        "column" | "column-reverse" => self.column = Some(true),
                        "wrap" | "wrap-reverse" => self.wrap = Some(true),
                        "nowrap" => self.wrap = Some(false),
                        _ => {}
                    }
                }
            }
            "justify-content" => self.justify = justify(keyword).or(self.justify),
            "align-items" => self.cross = cross(keyword).or(self.cross),
            "align-self" => self.cross_self = cross(keyword).or(self.cross_self),
            "gap" | "column-gap" | "grid-gap" => self.gap = words(keyword).last().and_then(|word| dimension(word)),
            "flex-grow" => self.grow = values::number(keyword),
            "flex" => self.grow = flex_grow(keyword).or(self.grow),
            "color-scheme" | "supported-color-schemes" => {
                self.color_scheme = ColorSchemes::parse(keyword).or(self.color_scheme);
            }
            property => self.apply_side(property, keyword),
        }
    }

    /// `margin-top`, `padding-inline`, `border-left-color`, `border-top-right-radius` and the like.
    fn apply_side(&mut self, property: &str, keyword: &str) {
        const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];
        const CORNERS: [&str; 4] = ["top-left", "top-right", "bottom-right", "bottom-left"];
        let side_of = |rest: &str| match rest {
            "block-start" => Some(0),
            "inline-end" => Some(1),
            "block-end" => Some(2),
            "inline-start" => Some(3),
            rest => SIDES.iter().position(|side| *side == rest),
        };
        if let Some(rest) = property.strip_prefix("padding-") {
            if !apply_axis(rest, keyword, &mut self.padding)
                && let Some(index) = side_of(rest)
            {
                self.padding[index] = dimension(keyword);
            }
        } else if let Some(rest) = property.strip_prefix("margin-") {
            if !apply_axis(rest, keyword, &mut self.margin)
                && let Some(index) = side_of(rest)
            {
                self.margin[index] = dimension(keyword);
            }
        } else if let Some(rest) = property.strip_prefix("border-") {
            if let Some(corner) = rest.strip_suffix("-radius").and_then(|c| CORNERS.iter().position(|k| *k == c)) {
                self.radius[corner] = words(keyword).first().and_then(|word| dimension(word));
                return;
            }
            if apply_border_axis(rest, keyword, &mut self.border) {
                return;
            }
            let (side, part) = rest
                .strip_prefix("block-start")
                .map(|r| ("block-start", r.strip_prefix('-').unwrap_or(r)))
                .or_else(|| rest.strip_prefix("block-end").map(|r| ("block-end", r.strip_prefix('-').unwrap_or(r))))
                .or_else(|| {
                    rest.strip_prefix("inline-start").map(|r| ("inline-start", r.strip_prefix('-').unwrap_or(r)))
                })
                .or_else(|| rest.strip_prefix("inline-end").map(|r| ("inline-end", r.strip_prefix('-').unwrap_or(r))))
                .unwrap_or_else(|| rest.split_once('-').map_or((rest, ""), |(side, part)| (side, part)));
            let Some(index) = side_of(side) else { return };
            apply_border_part(&mut self.border[index], part, keyword);
        }
    }

    /// `background: #fff url(a.png) center / cover no-repeat`: its colour, picture and fit.
    fn background_shorthand(&mut self, value: &str) {
        let lower = value.to_ascii_lowercase();
        self.gradient = lower.contains("gradient(");
        if lower.trim() == "none" {
            self.background = None;
            self.backdrop = None;
            return;
        }
        for word in words(value) {
            let lower = word.to_ascii_lowercase();
            if let Some(address) = picture_address(word) {
                self.backdrop = Some(address);
            } else if let Some(fit) = backdrop_fit(&lower) {
                self.backdrop_fit = Some(fit);
            } else if lower == "no-repeat" {
                self.backdrop_fit = self.backdrop_fit.or(Some(BackdropFit::Cover));
            } else if let Some(color) = color(&lower) {
                self.background = Some(color);
            }
        }
    }

    /// `font: italic bold 12px/16px Roboto, sans-serif`: its style, weight, size, line height and
    /// whether its face is fixed-width.
    /// `font: [style] [weight] size[/line] family`. A bare number before the size is its weight:
    /// a size in the shorthand always has a unit or is a keyword.
    fn font_shorthand(&mut self, keyword: &str) {
        let all = words(keyword);
        let is_size = |word: &&str| {
            let size = word.split('/').next().unwrap_or(word);
            values::number(size).is_none() && font_size(size).is_some()
        };
        let Some(size_at) = all.iter().position(is_size) else {
            return;
        };
        for word in &all[..size_at] {
            match *word {
                "italic" | "oblique" => self.italic = Some(true),
                word => self.bold = weight(word).or(self.bold),
            }
        }
        let (size, line) = all[size_at].split_once('/').map_or((all[size_at], None), |(s, l)| (s, Some(l)));
        self.font_size = font_size(size);
        self.line = line.and_then(line_value).or(Some(LineValue::Normal));
        self.mono = Some(is_monospace(&all[size_at + 1..].join(" ")));
    }
}

fn apply_axis(axis: &str, keyword: &str, into: &mut [Option<Dimension>; 4]) -> bool {
    let indices = match axis {
        "inline" => [3, 1],
        "block" => [0, 2],
        _ => return false,
    };
    match words(keyword).as_slice() {
        [both] => {
            let dim = dimension(both);
            into[indices[0]] = dim;
            into[indices[1]] = dim;
        }
        [start, end] => {
            into[indices[0]] = dimension(start);
            into[indices[1]] = dimension(end);
        }
        _ => {}
    }
    true
}

fn apply_border_axis(rest: &str, keyword: &str, border: &mut [BorderSide; 4]) -> bool {
    let (indices, part) = if let Some(after) = rest.strip_prefix("inline") {
        if after.starts_with("-start") || after.starts_with("-end") {
            return false;
        }
        ([3, 1], after.strip_prefix('-').unwrap_or(after))
    } else if let Some(after) = rest.strip_prefix("block") {
        if after.starts_with("-start") || after.starts_with("-end") {
            return false;
        }
        ([0, 2], after.strip_prefix('-').unwrap_or(after))
    } else {
        return false;
    };
    for idx in indices {
        apply_border_part(&mut border[idx], part, keyword);
    }
    true
}

fn apply_border_part(target: &mut BorderSide, part: &str, keyword: &str) {
    match part {
        "" => *target = border_side(keyword),
        "width" => target.width = border_width(keyword),
        "style" => target.drawn = Some(drawn(keyword)),
        "color" => target.color = color(keyword),
        _ => {}
    }
}

fn display(keyword: &str) -> Option<Display> {
    Some(match keyword {
        "none" => Display::None,
        "inline" => Display::Inline,
        "inline-block" | "inline-flex" | "inline-grid" => Display::InlineBlock,
        "inline-table" => Display::InlineTable,
        "flex" => Display::Flex,
        "table" => Display::Table,
        "table-header-group" => Display::HeaderGroup,
        "table-row-group" => Display::RowGroup,
        "table-footer-group" => Display::FooterGroup,
        "table-row" => Display::Row,
        "table-cell" => Display::Cell,
        "table-column-group" => Display::ColumnGroup,
        "table-column" => Display::Column,
        "table-caption" => Display::TableCaption,
        "list-item" => Display::ListItem,
        "block" | "grid" | "flow-root" => Display::Block,
        _ => return None,
    })
}

fn is_zero_length(length: Dimension) -> bool {
    length.px(16.0) == Some(0.0)
}

/// The address in `url(…)`, its quotes taken off.
fn picture_address(value: &str) -> Option<String> {
    let start = value.to_ascii_lowercase().find("url(")? + 4;
    let end = start + value[start..].find(')')?;
    let address = value[start..end].trim().trim_matches(['"', '\'']).trim();
    (!address.is_empty()).then(|| address.to_owned())
}

fn backdrop_fit(keyword: &str) -> Option<BackdropFit> {
    match keyword {
        "cover" => Some(BackdropFit::Cover),
        "contain" => Some(BackdropFit::Contain),
        _ => None,
    }
}

fn font_size(keyword: &str) -> Option<FontSize> {
    let reading = |px: f32| Some(FontSize::Reading(px / 16.0));
    match keyword {
        "xx-small" => reading(9.0),
        "x-small" => reading(10.0),
        "small" => reading(13.0),
        "medium" => reading(16.0),
        "large" => reading(18.0),
        "x-large" => reading(24.0),
        "xx-large" => reading(32.0),
        "xxx-large" => reading(48.0),
        "smaller" => Some(FontSize::Times(5.0 / 6.0)),
        "larger" => Some(FontSize::Times(1.2)),
        _ if keyword.ends_with("rem") => values::number(&keyword[..keyword.len() - 3]).map(FontSize::Reading),
        _ => match dimension(keyword)? {
            Dimension::Px(px) if px >= 0.0 => Some(FontSize::Px(px)),
            Dimension::Em(em) if em >= 0.0 => Some(FontSize::Times(em)),
            Dimension::Percent(percent) if percent >= 0.0 => Some(FontSize::Times(percent / 100.0)),
            _ => None,
        },
    }
}

/// `font-weight` as bold or not.
fn weight(keyword: &str) -> Option<bool> {
    match keyword {
        "bold" | "bolder" => Some(true),
        "normal" | "lighter" => Some(false),
        _ => values::number(keyword).map(|n| n >= 600.0),
    }
}

fn is_monospace(families: &str) -> bool {
    ["monospace", "courier", "consolas", "menlo", "monaco", "lucida console"].iter().any(|face| families.contains(face))
}

fn side(keyword: &str) -> Option<Side> {
    match keyword {
        "left" | "start" | "justify" | "-webkit-left" => Some(Side::Left),
        "center" | "-webkit-center" | "-moz-center" => Some(Side::Center),
        "right" | "end" | "-webkit-right" => Some(Side::Right),
        _ => None,
    }
}

fn line_value(keyword: &str) -> Option<LineValue> {
    if keyword == "normal" {
        return Some(LineValue::Normal);
    }
    if let Some(n) = values::number(keyword) {
        return Some(LineValue::Times(n.max(0.0)));
    }
    match dimension(keyword)? {
        Dimension::Px(px) => Some(LineValue::Px(px.max(0.0))),
        Dimension::Em(em) => Some(LineValue::Em(em.max(0.0))),
        Dimension::Percent(percent) => Some(LineValue::Em(percent.max(0.0) / 100.0)),
        Dimension::Auto => None,
    }
}

fn letter_value(keyword: &str) -> Option<LetterValue> {
    if keyword == "normal" {
        return Some(LetterValue::Normal);
    }
    match dimension(keyword)? {
        Dimension::Px(px) => Some(LetterValue::Px(px)),
        Dimension::Em(em) => Some(LetterValue::Em(em)),
        Dimension::Percent(_) | Dimension::Auto => None,
    }
}

fn white_space(keyword: &str) -> Option<WhiteSpace> {
    match keyword {
        "normal" => Some(WhiteSpace::Normal),
        "nowrap" => Some(WhiteSpace::Unbroken),
        "pre" => Some(WhiteSpace::Kept),
        "pre-wrap" | "pre-line" | "break-spaces" => Some(WhiteSpace::KeptWrapping),
        _ => None,
    }
}

fn case_value(keyword: &str) -> Option<CaseValue> {
    match keyword {
        "uppercase" => Some(CaseValue::Upper),
        "lowercase" => Some(CaseValue::Lower),
        "none" | "capitalize" | "full-width" | "full-size-kana" => Some(CaseValue::AsWritten),
        _ => None,
    }
}

fn vertical(keyword: &str) -> Option<VerticalAlign> {
    match keyword {
        "top" | "text-top" => Some(VerticalAlign::Top),
        "middle" | "center" => Some(VerticalAlign::Middle),
        "bottom" | "text-bottom" => Some(VerticalAlign::Bottom),
        _ => None,
    }
}

/// The four sides' values of a shorthand of one to four words.
fn four<'a>(words: &[&'a str]) -> Option<[&'a str; 4]> {
    match *words {
        [all] => Some([all; 4]),
        [vertical, horizontal] => Some([vertical, horizontal, vertical, horizontal]),
        [top, horizontal, bottom] => Some([top, horizontal, bottom, horizontal]),
        [top, right, bottom, left] => Some([top, right, bottom, left]),
        _ => None,
    }
}

fn sides(keyword: &str, into: &mut [Option<Dimension>; 4]) {
    if let Some(sides) = four(&words(keyword)) {
        *into = sides.map(dimension);
    }
}

fn each_side(keyword: &str, mut set: impl FnMut(usize, &str)) {
    if let Some(sides) = four(&words(keyword)) {
        sides.iter().enumerate().for_each(|(index, word)| set(index, word));
    }
}

fn border_width(word: &str) -> Option<Dimension> {
    match word {
        "thin" => Some(Dimension::Px(1.0)),
        "medium" => Some(Dimension::Px(3.0)),
        "thick" => Some(Dimension::Px(5.0)),
        word => dimension(word),
    }
}

fn drawn(word: &str) -> bool {
    !matches!(word, "none" | "hidden")
}

const BORDER_STYLES: [&str; 10] =
    ["none", "hidden", "solid", "dashed", "dotted", "double", "groove", "ridge", "inset", "outset"];

/// `1px solid #ddd`, in any order; what it leaves out is reset, as the shorthand does.
fn border_side(keyword: &str) -> BorderSide {
    let mut side = BorderSide { width: Some(Dimension::Px(3.0)), drawn: Some(false), color: None };
    for word in words(keyword) {
        if BORDER_STYLES.contains(&word) {
            side.drawn = Some(drawn(word));
        } else if let Some(width) = border_width(word) {
            side.width = Some(width);
        } else if let Some(color) = color(word) {
            side.color = Some(color);
        }
    }
    side
}

fn justify(keyword: &str) -> Option<Justify> {
    Some(match keyword {
        "flex-start" | "start" | "left" | "normal" => Justify::Start,
        "center" => Justify::Center,
        "flex-end" | "end" | "right" => Justify::End,
        "space-between" => Justify::Between,
        "space-around" => Justify::Around,
        "space-evenly" => Justify::Evenly,
        _ => return None,
    })
}

fn cross(keyword: &str) -> Option<Cross> {
    Some(match keyword {
        "stretch" | "normal" => Cross::Stretch,
        "flex-start" | "start" | "baseline" => Cross::Start,
        "center" => Cross::Center,
        "flex-end" | "end" => Cross::End,
        _ => return None,
    })
}

/// `flex: 1`, `flex: 1 1 0`, `flex: auto`, `flex: none`: its grow factor.
fn flex_grow(keyword: &str) -> Option<f32> {
    match keyword {
        "none" | "initial" => Some(0.0),
        "auto" => Some(1.0),
        _ => words(keyword).first().and_then(|word| values::number(word)),
    }
}

#[cfg(test)]
mod tests;
