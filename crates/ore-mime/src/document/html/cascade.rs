//! What an element's styles say: the cascade of a browser's own defaults, the page's HTML attributes
//! that style (`bgcolor`, `align`, `<font color>`…), its style sheets and its `style` attribute.

use std::rc::Rc;

use ore_core::document::{Alignment, Clear, Color, Float, Line, Marker, Side, VerticalAlign};

use super::super::css::{
    self, Around, BorderSide, CaseValue, Declaration, Declared, Dimension, Display, FamilyValue, FontSize, Ink,
    LineValue, Scale, Stroke, Variables, VerticalValue, WeightValue, WhiteSpace, attribute_dimension,
};
use super::super::tree::Tag;

/// Elements a browser shows as blocks; any other is inline.
const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "body",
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
    "html",
    "legend",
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
    "ul",
];

/// Lists, which a browser doesn't set apart inside another.
const LISTS: &[&str] = &["dir", "dl", "menu", "ol", "ul"];

/// How far in a browser sets a quote, a figure and a definition from the sides of the page.
pub(super) const INDENT: Dimension = Dimension::px(40.0);

/// What an element's styles come to, before its place in the document is known.
#[derive(Debug)]
pub(super) struct Styled {
    pub declared: Rc<Declared>,
    pub display: Display,
}

impl Styled {
    fn of(declared: Declared) -> Self {
        Self { display: declared.display.unwrap_or(Display::Inline), declared: Rc::new(declared) }
    }
}

/// What the attributes of the table around it ask of a cell (`cellpadding`, `border`, `rules`),
/// until its own styles say otherwise.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct CellHints {
    padding: Option<Dimension>,
    border: [BorderSide; 4],
}

impl CellHints {
    /// Of the table `tag`.
    pub fn of(tag: &Tag) -> Self {
        let padding = tag.attribute("cellpadding").and_then(attribute_dimension);
        let ink = tag.attribute("bordercolor").and_then(css::legacy_color);
        let bordered = table_border(tag).is_some_and(|width| !width.is_zero());
        let line = if ink.is_some() { Line::Solid } else { Line::Inset };
        let sides = match tag.attribute("rules").map(str::to_ascii_lowercase).as_deref() {
            Some("all") => [true; 4],
            Some("rows") => [true, false, true, false],
            Some("cols") => [false, true, false, true],
            Some("none" | "groups") => [false; 4],
            _ => [bordered; 4],
        };
        let side = side(Dimension::px(1.0), line, ink.map_or(Ink::Line, Ink::Color));
        Self { padding, border: sides.map(|drawn| if drawn { side } else { BorderSide::default() }) }
    }
}

fn side(width: Dimension, line: Line, ink: Ink) -> BorderSide {
    BorderSide { width: Some(width), stroke: Some(Stroke::Line(line)), ink: Some(ink) }
}

/// The cascade for the element `tag`, which `is_link` or not: a browser's defaults, the HTML attributes that style, then
/// the rules of the page's sheets it `matched` and its `style` attribute, important declarations
/// last, updating and resolving `variables` (`--*` and `var(…)`). `parent` is what the element
/// around it declares, and what its lengths are measured by.
pub(super) fn styled(
    tag: &Tag,
    is_link: bool,
    matched: &[&[Declaration]],
    variables: &mut Variables,
    parent: (&Declared, Scale),
    cells: CellHints,
) -> Styled {
    let name = tag.name.as_str();
    let defaults = || defaults(name, tag, is_link);
    let mut declared = defaults();
    attributes(name, tag, cells, &mut declared);
    let inline = tag.attribute("style").map(css::declarations).unwrap_or_default();
    variables.extend(matched, &inline);
    let around = Around { parent: parent.0, by: parent.1, defaults: &defaults };
    for important in [false, true] {
        for declarations in matched.iter().copied().chain([inline.as_slice()]) {
            declared.apply_all(declarations, important, variables, around);
        }
    }
    Styled::of(declared)
}

/// The cascade for a box a sheet makes in an element (`::before`): `matched` alone, over nothing.
pub(super) fn generated(matched: &[&[Declaration]], variables: &Variables, parent: (&Declared, Scale)) -> Styled {
    let around = Around { parent: parent.0, by: parent.1, defaults: &Declared::default };
    let mut declared = Declared::default();
    for important in [false, true] {
        matched.iter().for_each(|all| declared.apply_all(all, important, variables, around));
    }
    Styled::of(declared)
}

/// How a browser shows `name` until the page says otherwise.
fn default_display(name: &str) -> Display {
    match name {
        "table" => Display::Table,
        "thead" => Display::HeaderGroup,
        "tbody" => Display::RowGroup,
        "tfoot" => Display::FooterGroup,
        "tr" => Display::Row,
        "td" | "th" => Display::Cell,
        "colgroup" => Display::ColumnGroup,
        "col" => Display::Column,
        "caption" => Display::Caption,
        "li" => Display::ListItem,
        "button" => Display::InlineBlock,
        name if BLOCKS.contains(&name) => Display::Block,
        _ => Display::Inline,
    }
}

/// The room a browser leaves above and below `name`, times its text's size, where the page says
/// nothing of it. A list inside another has none.
pub(super) fn own_room(name: &str, within_list: bool) -> f32 {
    if within_list && LISTS.contains(&name) {
        return 0.0;
    }
    match name {
        "p" | "blockquote" | "figure" | "ul" | "ol" | "dl" | "menu" | "dir" | "h3" => 1.0,
        // The size of its own code, a little under the text's.
        "pre" | "listing" => 13.0 / 14.0,
        "h1" => 0.67,
        "h2" => 0.83,
        "h4" => 1.33,
        "h5" => 1.67,
        "h6" => 2.33,
        "hr" => 0.5,
        _ => 0.0,
    }
}

/// Whether `tag` is a button a browser draws, and what its attributes write on it: an `<input>`'s
/// value.
pub(super) fn button_label(tag: &Tag) -> Option<&str> {
    let kind = tag.attribute("type").unwrap_or_default().to_ascii_lowercase();
    if tag.name != "input" {
        return None;
    }
    match kind.as_str() {
        "submit" => Some(tag.attribute("value").unwrap_or("Submit")),
        "reset" => Some(tag.attribute("value").unwrap_or("Reset")),
        "button" => Some(tag.attribute("value").unwrap_or_default()),
        _ => None,
    }
}

/// A browser's own styles for the element of `tag`, but for the room above and below it
/// ([`own_room`]) and a heading's size, which the document's kinds say.
fn defaults(name: &str, tag: &Tag, is_link: bool) -> Declared {
    let mut declared = Declared { display: Some(default_display(name)), ..Declared::default() };
    let code = FamilyValue { list: String::new(), mono: true };
    match name {
        _ if is_link => {
            (declared.color, declared.underline) = (Some(Ink::Link), Some(true));
        }
        "b" | "strong" => declared.weight = Some(WeightValue::Bolder),
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => declared.weight = Some(WeightValue::BOLD),
        "i" | "em" | "cite" | "var" | "dfn" | "address" => declared.italic = Some(true),
        "u" | "ins" => declared.underline = Some(true),
        "s" | "strike" | "del" => declared.strike = Some(true),
        "code" | "kbd" | "samp" | "tt" => declared.family = Some(code),
        "small" => declared.font_size = Some(FontSize::Times(5.0 / 6.0)),
        "big" => declared.font_size = Some(FontSize::Times(1.2)),
        "sub" | "sup" => {
            declared.font_size = Some(FontSize::Times(5.0 / 6.0));
            let at = if name == "sub" { VerticalAlign::Sub } else { VerticalAlign::Super };
            declared.vertical = Some(VerticalValue::At(at));
        }
        "mark" => {
            declared.background = Some(Ink::Color(Color::rgb(255, 255, 0)));
            declared.color = Some(Ink::Color(Color::BLACK));
        }
        "pre" | "listing" => (declared.family, declared.white_space) = (Some(code), Some(WhiteSpace::Kept)),
        "nobr" => declared.white_space = Some(WhiteSpace::Unbroken),
        "center" => declared.align = Some(Alignment::of_boxes(Side::Center)),
        "caption" => declared.align = Some(Alignment::of_boxes(Side::Center)),
        "table" => {
            (declared.border_box, declared.indent) = (Some(true), Some(Dimension::ZERO));
            declared.spacing = Some([Dimension::px(2.0); 2]);
        }
        "td" | "th" => {
            declared.padding = [Some(Dimension::px(1.0)); 4];
            declared.weight = (name == "th").then_some(WeightValue::BOLD);
        }
        "figure" | "blockquote" => (declared.margin[1], declared.margin[3]) = (Some(INDENT), Some(INDENT)),
        "dd" => declared.margin[3] = Some(INDENT),
        "fieldset" => {
            declared.margin = [0.0, 2.0, 0.0, 2.0].map(|room| Some(Dimension::px(room)));
            declared.padding = [0.35, 0.75, 0.625, 0.75].map(|room| Some(Dimension::em(room)));
            declared.border = [side(Dimension::px(2.0), Line::Groove, Ink::Line); 4];
        }
        "legend" => (declared.padding[1], declared.padding[3]) = (Some(Dimension::px(2.0)), Some(Dimension::px(2.0))),
        "button" => button(&mut declared),
        "input" if button_label(tag).is_some() => {
            button(&mut declared);
            declared.white_space = Some(WhiteSpace::Kept);
        }
        "hr" => {
            declared.border = [side(Dimension::px(1.0), Line::Inset, Ink::Line); 4];
            (declared.margin[1], declared.margin[3]) = (Some(Dimension::Auto), Some(Dimension::Auto));
        }
        _ => {}
    }
    declared
}

/// Whether `declared` is what a browser has a rule across the page be until it is styled, wherever
/// it stands down the page.
pub(super) fn is_plain_rule(declared: &Declared) -> bool {
    let plain = defaults("hr", &Tag::default(), false);
    let is_full = declared.width.is_none_or(|width| width == Dimension::percent(100.0));
    let is_thin = declared.height.is_none_or(Dimension::is_zero);
    let [_, right, _, left] = declared.margin;
    // As wide as there is room, it keeps none beside it either way.
    let has_sides = [right, left].into_iter().flatten().any(|side| side != Dimension::Auto && !side.is_zero());
    let own = Declared {
        width: declared.width,
        height: declared.height,
        margin: declared.margin,
        display: declared.display,
        ..plain
    };
    is_full && is_thin && !has_sides && *declared == own
}

/// A button as a browser draws one.
fn button(declared: &mut Declared) {
    declared.display = Some(Display::InlineBlock);
    declared.border_box = Some(true);
    declared.align = Some(Alignment::of_lines(Side::Center));
    declared.font_size = Some(FontSize::Reading(5.0 / 6.0));
    declared.weight = Some(WeightValue::Of(400));
    declared.family = Some(FamilyValue::default());
    (declared.line, declared.case) = (Some(LineValue::Normal), Some(CaseValue::AsWritten));
    (declared.letters, declared.words, declared.indent) =
        (Some(Dimension::ZERO), Some(Dimension::ZERO), Some(Dimension::ZERO));
    declared.color = Some(Ink::Color(Color::BLACK));
    declared.background = Some(Ink::Color(Color::rgb(0xef, 0xef, 0xef)));
    declared.border = [side(Dimension::px(2.0), Line::Outset, Ink::Color(Color::rgb(0x76, 0x76, 0x76))); 4];
    declared.padding = [1.0, 6.0, 1.0, 6.0].map(|room| Some(Dimension::px(room)));
}

/// Applies the HTML attributes that style an element, as a browser reads them under the page's own
/// styles.
fn attributes(name: &str, tag: &Tag, cells: CellHints, declared: &mut Declared) {
    let attribute = |key: &str| tag.attribute(key).map(str::trim).filter(|value| !value.is_empty());
    let color = |key: &str| attribute(key).and_then(css::legacy_color).map(Ink::Color);
    let is_part = matches!(name, "thead" | "tbody" | "tfoot" | "tr" | "td" | "th" | "col" | "colgroup");
    let is_cell = matches!(name, "td" | "th");
    if is_cell {
        if let Some(padding) = cells.padding {
            declared.padding = [Some(padding); 4];
        }
        for (side, hint) in declared.border.iter_mut().zip(cells.border) {
            *side = if hint.stroke.is_some() { hint } else { *side };
        }
        if tag.attribute("nowrap").is_some() {
            declared.white_space = Some(WhiteSpace::Unbroken);
        }
    }
    if is_part || matches!(name, "body" | "table") {
        declared.background = color("bgcolor").or(declared.background);
        if let Some(address) = attribute("background") {
            declared.layers = vec![css::LayerPaint::Picture(address.to_owned())];
        }
    }
    let size = |key: &str| attribute(key).and_then(attribute_dimension);
    let some = |size: Option<Dimension>| size.filter(|size| !size.is_zero());
    match name {
        "table" | "td" | "th" | "col" | "colgroup" | "hr" => declared.width = some(size("width")).or(declared.width),
        "img" | "image" | "video" | "input" => {
            (declared.width, declared.height) = (size("width"), size("height"));
            for (key, sides) in [("hspace", [1, 3]), ("vspace", [0, 2])] {
                let Some(room) = size(key) else { continue };
                sides.into_iter().for_each(|side| declared.margin[side] = Some(room));
            }
            if let Some(width) = some(size("border")) {
                declared.border = [side(width, Line::Solid, Ink::Text); 4];
            }
        }
        _ => {}
    }
    if name == "table" || is_part {
        declared.height = some(size("height")).or(declared.height);
        declared.vertical = attribute("valign").and_then(vertical).or(declared.vertical);
    }
    if let Some(direction) = attribute("dir").map(str::to_ascii_lowercase) {
        match direction.as_str() {
            "auto" => declared.direction = Some(tag.meta.direction.unwrap_or_default()),
            direction => declared.apply("direction", direction),
        }
    }
    align(name, tag, declared);
    match name {
        "body" => {
            declared.color = color("text");
            let sides = [("topmargin", 0), ("rightmargin", 1), ("bottommargin", 2), ("leftmargin", 3)];
            let pairs = [("marginheight", 0), ("marginwidth", 1), ("marginheight", 2), ("marginwidth", 3)];
            for (key, side) in pairs.into_iter().chain(sides) {
                declared.margin[side] = size(key).or(declared.margin[side]);
            }
        }
        "br" => {
            declared.clear = attribute("clear").and_then(|sides| {
                Some(match sides.to_ascii_lowercase().as_str() {
                    "all" | "both" => Clear::Both,
                    "left" => Clear::Left,
                    "right" => Clear::Right,
                    _ => return None,
                })
            });
        }
        "table" => table(tag, declared),
        "font" => {
            declared.color = color("color");
            declared.font_size = attribute("size").and_then(font_element_size);
            declared.family = attribute("face").and_then(FamilyValue::parse);
        }
        "ul" | "ol" | "li" => declared.marker = attribute("type").and_then(marker),
        "hr" => rule(tag, declared),
        _ => {}
    }
}

/// The `align` attribute: of a box's content, or of the box itself.
fn align(name: &str, tag: &Tag, declared: &mut Declared) {
    let Some(value) = tag.attribute("align").map(|value| value.trim().to_ascii_lowercase()) else { return };
    let auto = |sides: [usize; 2], declared: &mut Declared| {
        sides.into_iter().for_each(|side| declared.margin[side] = Some(Dimension::Auto));
    };
    match (name, value.as_str()) {
        ("table" | "img" | "image" | "video" | "input", "left") => declared.float = Some(Some(Float::Left)),
        ("table" | "img" | "image" | "video" | "input", "right") => declared.float = Some(Some(Float::Right)),
        ("table", "center" | "middle" | "abscenter") => auto([1, 3], declared),
        ("img" | "image" | "video" | "input", value) => {
            let at = match value {
                "middle" | "center" => VerticalAlign::Centered,
                "absmiddle" | "abscenter" => VerticalAlign::Middle,
                "top" => VerticalAlign::Top,
                "texttop" => VerticalAlign::TextTop,
                "absbottom" => VerticalAlign::Bottom,
                _ => VerticalAlign::Baseline,
            };
            declared.vertical = Some(VerticalValue::At(at));
        }
        ("hr", "left") => declared.margin[3] = Some(Dimension::ZERO),
        ("hr", "right") => declared.margin[1] = Some(Dimension::ZERO),
        ("table" | "hr" | "caption", _) => {}
        (name, value) => {
            let side = match value {
                "left" => Side::Left,
                "center" | "middle" => Side::Center,
                "right" => Side::Right,
                "justify" => Side::Both,
                _ => return,
            };
            let is_boxes = matches!(name, "p" | "div" | "center" | "td" | "th" | "tr" | "tbody" | "thead" | "tfoot");
            declared.align = Some(Alignment { side, boxes: is_boxes && side != Side::Both });
        }
    }
}

fn table_border(tag: &Tag) -> Option<Dimension> {
    let border = tag.attribute("border")?;
    // Said without a number, it is one pixel.
    Some(attribute_dimension(border).unwrap_or(Dimension::px(1.0)))
}

/// A table's own attributes, but for those that are its cells' ([`CellHints`]).
fn table(tag: &Tag, declared: &mut Declared) {
    if let Some(spacing) = tag.attribute("cellspacing").and_then(attribute_dimension) {
        declared.spacing = Some([spacing; 2]);
    }
    let ink = tag.attribute("bordercolor").and_then(css::legacy_color);
    if let Some(width) = table_border(tag).filter(|width| !width.is_zero()) {
        let line = if ink.is_some() { Line::Solid } else { Line::Outset };
        declared.border = [side(width, line, ink.map_or(Ink::Line, Ink::Color)); 4];
    }
    if tag.attribute("rules").is_some_and(|rules| !rules.eq_ignore_ascii_case("none")) {
        declared.collapse = Some(true);
    }
    let sides = match tag.attribute("frame").map(str::to_ascii_lowercase).as_deref() {
        Some("void") => [false; 4],
        Some("above") => [true, false, false, false],
        Some("below") => [false, false, true, false],
        Some("hsides") => [true, false, true, false],
        Some("vsides") => [false, true, false, true],
        Some("lhs") => [false, false, false, true],
        Some("rhs") => [false, true, false, false],
        Some("box" | "border") => [true; 4],
        _ => return,
    };
    for (border, drawn) in declared.border.iter_mut().zip(sides) {
        let width = border.width.unwrap_or(Dimension::px(1.0));
        *border =
            if drawn { side(width, Line::Solid, ink.map_or(Ink::Line, Ink::Color)) } else { BorderSide::default() };
    }
}

/// `<hr size="1" color="#ccc" noshade>`: a line with a colour, or no shade, is a bar.
fn rule(tag: &Tag, declared: &mut Declared) {
    let ink = tag.attribute("color").and_then(css::legacy_color).map(Ink::Color);
    let size = tag.attribute("size").and_then(attribute_dimension).and_then(|size| size.in_px(Scale::ROOT));
    if let Some(ink) = ink {
        declared.background = Some(ink);
        declared.border = [side(Dimension::px(1.0), Line::Solid, ink); 4];
    } else if tag.attribute("noshade").is_some() {
        let widths = [size.unwrap_or(2.0), 1.0, 0.0, 1.0];
        declared.border = widths.map(|width| side(Dimension::px(width), Line::Solid, Ink::Line));
        return;
    }
    // Its own frame lines are two of the pixels it is tall.
    match size {
        Some(size) if size <= 1.0 => declared.border[2].width = Some(Dimension::ZERO),
        Some(size) => declared.height = Some(Dimension::px(size - 2.0)),
        None => {}
    }
}

/// `<font size="3">`, `+1` or `-2`: one of a browser's seven sizes.
fn font_element_size(value: &str) -> Option<FontSize> {
    const SIZES: [f32; 7] = [10.0, 13.0, 16.0, 18.0, 24.0, 32.0, 48.0];
    let step: i32 = match value.as_bytes().first()? {
        b'+' => 3_i32.saturating_add(value[1..].trim().parse().ok()?),
        b'-' => 3_i32.saturating_sub(value[1..].trim().parse().ok()?),
        _ => value.parse().ok()?,
    };
    Some(FontSize::Reading(SIZES[(step.clamp(1, 7) - 1) as usize] / 16.0))
}

fn vertical(keyword: &str) -> Option<VerticalValue> {
    Some(VerticalValue::At(match keyword.to_ascii_lowercase().as_str() {
        "top" => VerticalAlign::Top,
        "middle" | "center" | "absmiddle" => VerticalAlign::Middle,
        "bottom" => VerticalAlign::Bottom,
        "baseline" => VerticalAlign::Baseline,
        _ => return None,
    }))
}

/// The marker a list's `type` attribute asks for: a letter's case counts.
fn marker(value: &str) -> Option<Marker> {
    Some(match value {
        "1" => Marker::Decimal,
        "a" => Marker::LowerLetter,
        "A" => Marker::UpperLetter,
        "i" => Marker::LowerRoman,
        "I" => Marker::UpperRoman,
        _ => match value.to_ascii_lowercase().as_str() {
            "disc" => Marker::Disc,
            "circle" => Marker::Circle,
            "square" => Marker::Square,
            "none" => Marker::Nothing,
            _ => return None,
        },
    })
}
