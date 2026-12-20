//! What an element's styles come to: the cascade of a browser's own defaults, the page's HTML
//! attributes that style (`bgcolor`, `align`, `<font color>`…), its style sheets and its `style`
//! attribute, and from that the look of its box and the style of its text.

use ore_core::document::{
    Alignment, Border, Case, Color, Cross, Length, LineHeight, Look, Margin, Px, Side, Sides, Space, Style, TextSize,
    Tracking,
};

use super::super::css::{self, CaseValue, Declared, Dimension, Display, FontSize, LetterValue, LineValue};
use super::super::tree::Tag;

/// The size, in pixels, of text a page leaves at the reader's own: what `em` lengths of boxes are
/// measured by when the text's size is the reader's.
pub(super) const READING_PX: f32 = 16.0;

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
const LISTS: &[&str] = &["dir", "menu", "ol", "ul"];

/// Elements a browser sets apart from what is around them by a margin above and below.
const SPACED: &[&str] = &[
    "blockquote",
    "dir",
    "dl",
    "figure",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "listing",
    "menu",
    "ol",
    "p",
    "pre",
    "ul",
];

/// What an element's styles come to, before its place in the document is known.
#[derive(Debug)]
pub(super) struct Styled {
    pub declared: Declared,
    pub display: Display,
    /// Where its HTML `align` attribute (or `<center>`) puts its content, narrower boxes included.
    pub legacy_align: Option<Side>,
}

/// The cascade for the element `tag`: a browser's defaults, the HTML attributes that style, then
/// the rules of the page's sheets it `matched` and its `style` attribute, important declarations
/// last, updating and resolving `variables` (`--*` and `var(…)`).
pub(super) fn styled(tag: &Tag, matched: &[&[css::Declaration]], variables: &mut css::Variables) -> Styled {
    let name = tag.name.as_ref();
    let mut declared = Declared::default();
    let mut legacy_align = None;
    defaults(name, &mut declared, &mut legacy_align);
    attributes(name, tag, &mut declared, &mut legacy_align);
    let inline: Vec<css::Declaration> =
        tag.attribute("style").map(|s| css::declarations(s).collect()).unwrap_or_default();
    variables.extend(matched, &inline);
    for important in [false, true] {
        matched.iter().for_each(|declarations| declared.apply_all_with(declarations, important, variables));
        declared.apply_all_with(&inline, important, variables);
    }
    let display = declared.display.unwrap_or_else(|| default_display(name));
    Styled { declared, display, legacy_align }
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
        "caption" => Display::TableCaption,
        "li" => Display::ListItem,
        name if BLOCKS.contains(&name) => Display::Block,
        _ => Display::Inline,
    }
}

/// A browser's own styles for `name` that the reader can't leave to the document's kinds.
fn defaults(name: &str, declared: &mut Declared, legacy_align: &mut Option<Side>) {
    match name {
        "table" => declared.border_box = Some(true),
        // A heading cell's content sits in its middle, boxes too, until the page aligns it.
        "th" => {
            declared.bold = Some(true);
            *legacy_align = Some(Side::Center);
        }
        // A heading is bold until the page sets its weight, as its words then say.
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => declared.bold = Some(true),
        "center" => *legacy_align = Some(Side::Center),
        "small" | "sub" | "sup" => declared.font_size = Some(FontSize::Times(5.0 / 6.0)),
        "big" => declared.font_size = Some(FontSize::Times(1.2)),
        _ => {}
    }
}

/// The HTML attributes that style an element, as a browser reads them under the page's own styles.
fn attributes(name: &str, tag: &Tag, declared: &mut Declared, legacy_align: &mut Option<Side>) {
    let attribute = |key: &str| tag.attribute(key);
    if let Some(color) = attribute("bgcolor").and_then(css::legacy_color) {
        declared.background = Some(color);
    }
    if matches!(name, "body" | "table" | "td" | "th")
        && let Some(address) = attribute("background").map(str::trim).filter(|a| !a.is_empty())
    {
        declared.backdrop = Some(address.to_owned());
    }
    if matches!(name, "table" | "td" | "th" | "col" | "colgroup" | "hr" | "div" | "pre") {
        declared.width = attribute("width").and_then(attribute_length).or(declared.width);
    }
    if matches!(name, "table" | "td" | "th" | "tr") {
        declared.height = attribute("height").and_then(attribute_length).or(declared.height);
    }
    if let Some(vertical) = attribute("valign").and_then(|v| vertical(&v.to_ascii_lowercase())) {
        declared.vertical = Some(vertical);
    }
    if let Some(side) = attribute("align").and_then(|a| side(&a.to_ascii_lowercase())) {
        match name {
            // A table set in the middle of what holds it, by its margins; one set to a side
            // floats there, drawn at that side.
            "table" => match side {
                Side::Center => {
                    declared.margin[1] = Some(Dimension::Auto);
                    declared.margin[3] = Some(Dimension::Auto);
                }
                Side::Right => {
                    declared.margin[3] = Some(Dimension::Auto);
                    declared.floated = true;
                }
                Side::Left => declared.floated = true,
            },
            // A picture set to a side floats there, the words beside it.
            "img" | "image" => declared.floated = side != Side::Center,
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "legend" => declared.align = Some(side),
            "div" | "td" | "th" | "tr" | "tbody" | "thead" | "tfoot" | "caption" | "center" => {
                *legacy_align = Some(side);
            }
            _ => {}
        }
    }
    if name == "body"
        && let Some(color) = attribute("text").and_then(css::legacy_color)
    {
        declared.color = Some(color);
    }
    if name == "font" {
        if let Some(color) = attribute("color").and_then(css::legacy_color) {
            declared.color = Some(color);
        }
        if let Some(size) = attribute("size").and_then(font_element_size) {
            declared.font_size = Some(size);
        }
        if let Some(face) = attribute("face") {
            declared.apply("font-family", face);
        }
    }
    if name == "table"
        && let Some(border) = attribute("border").and_then(css::length).filter(|width| *width > 0.0)
    {
        declared.border.fill(css::BorderSide {
            width: Some(Dimension::Px(border)),
            drawn: Some(true),
            color: Some(GRAY),
        });
    }
}

/// The grey a browser frames a table with `border` in.
pub(super) const GRAY: Color = Color::rgb(128, 128, 128);

/// A length an HTML attribute holds: pixels, or a percentage.
fn attribute_length(value: &str) -> Option<Dimension> {
    let value = value.trim();
    match value.strip_suffix('%') {
        Some(percent) => css::dimension(percent).and_then(|d| match d {
            Dimension::Px(n) => Some(Dimension::Percent(n)),
            _ => None,
        }),
        None => css::length(value).map(Dimension::Px),
    }
}

/// `<font size="3">`, `+1` or `-2`: one of a browser's seven sizes.
fn font_element_size(value: &str) -> Option<FontSize> {
    const SIZES: [f32; 7] = [10.0, 13.0, 16.0, 18.0, 24.0, 32.0, 48.0];
    let value = value.trim();
    let step: i32 = match value.as_bytes().first()? {
        b'+' => 3 + value[1..].trim().parse::<i32>().ok()?,
        b'-' => 3 - value[1..].trim().parse::<i32>().ok()?,
        _ => value.parse().ok()?,
    };
    Some(FontSize::Reading(SIZES[(step.clamp(1, 7) - 1) as usize] / READING_PX))
}

fn side(keyword: &str) -> Option<Side> {
    match keyword {
        "left" | "justify" => Some(Side::Left),
        "center" | "middle" => Some(Side::Center),
        "right" => Some(Side::Right),
        _ => None,
    }
}

fn vertical(keyword: &str) -> Option<ore_core::document::VerticalAlign> {
    use ore_core::document::VerticalAlign;
    match keyword {
        "top" => Some(VerticalAlign::Top),
        "middle" | "center" => Some(VerticalAlign::Middle),
        "bottom" => Some(VerticalAlign::Bottom),
        _ => None,
    }
}

/// The alignment inside an element: what its styles set, else what it was given by what holds it.
pub(super) fn alignment(styled: &Styled, inherited: Alignment) -> Alignment {
    match (styled.declared.align, styled.legacy_align) {
        (Some(side), _) => Alignment { side, boxes: false },
        (None, Some(side)) => Alignment { side, boxes: true },
        (None, None) => inherited,
    }
}

/// The style of the text inside element `name`: its parent's `inherited`, changed by what the
/// element is and what its styles declare.
pub(super) fn text_style(name: &str, display: Display, declared: &Declared, inherited: Style) -> Style {
    let mut style = inherited;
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
    style.code = declared.mono.unwrap_or(style.code);
    style.underline = declared.underline.unwrap_or(style.underline);
    style.strike = declared.strike.unwrap_or(style.strike);
    if declared.underline == Some(false) {
        style.unlined = true;
    } else if declared.underline == Some(true) {
        style.unlined = false;
    }
    style.color = declared.color.or(style.color);
    // A block's background is its box's fill; an inline element's marks its text.
    style.background = match display {
        Display::Inline => declared.background.filter(|c| !c.is_clear()).or(style.background),
        _ => None,
    };
    if let Some(size) = declared.font_size {
        let around = style.size.unwrap_or(TextSize::Relative(100));
        style.size = Some(match size {
            FontSize::Px(px) => TextSize::Px(Px::new(px)),
            FontSize::Times(factor) => around.times(factor),
            FontSize::Reading(share) => TextSize::relative(share),
        });
    }
    if let Some(line) = declared.line {
        style.line = match line {
            LineValue::Normal => None,
            LineValue::Times(factor) => Some(LineHeight::times(factor)),
            LineValue::Px(px) => Some(LineHeight::Px(Px::new(px))),
            LineValue::Em(em) => Some(match style.size {
                Some(TextSize::Px(px)) => LineHeight::Px(Px::new(px.get() * em)),
                _ => LineHeight::times(em),
            }),
        };
    }
    if let Some(case) = declared.case {
        style.case = match case {
            CaseValue::AsWritten => None,
            CaseValue::Upper => Some(Case::Upper),
            CaseValue::Lower => Some(Case::Lower),
        };
    }
    // Room in `em` is the element's own size's, which the text inside it keeps, as CSS computes
    // it to a length there.
    if let Some(letters) = declared.letters {
        style.tracking = match letters {
            LetterValue::Normal => None,
            LetterValue::Px(px) => Some(Tracking::px(px)),
            LetterValue::Em(em) => Some(match style.size {
                Some(TextSize::Px(px)) => Tracking::px(px.get() * em),
                _ => Tracking::em(em),
            }),
        }
        .filter(|tracking| !matches!(tracking, Tracking::Px(0) | Tracking::Em(0)));
    }
    style
}

/// How large the text of `style` is, in pixels, measured against [`READING_PX`].
pub(super) fn font_px(style: Style) -> f32 {
    style.size.map_or(READING_PX, |size| size.resolve(READING_PX))
}

/// The room above and below element `name`: its margins, or where it leaves them to the reader,
/// the room between paragraphs. A list `within_list` is not set apart, as a browser leaves a list
/// inside another without margins of its own.
pub(super) fn spaces(name: &str, declared: &Declared, font: f32, within_list: bool) -> (Space, Space) {
    let spaced = SPACED.contains(&name) && !(within_list && LISTS.contains(&name));
    let space = |margin: Option<Dimension>| match margin {
        Some(dimension) => Space::px(Px::new(dimension.px(font).unwrap_or(0.0))),
        None if spaced => Space::PARAGRAPH,
        None => Space::default(),
    };
    (space(declared.margin[0]), space(declared.margin[2]))
}

/// The look of an element's box: `declared`, its lengths measured against text `font` pixels
/// large, a frame line of no colour taking `text`'s.
pub(super) fn look(declared: &Declared, font: f32, text: Option<Color>) -> Look {
    let px = |dimension: Option<Dimension>| dimension.and_then(|d| d.px(font)).filter(|px| *px > 0.0);
    let margin = |dimension: Option<Dimension>| match dimension {
        Some(Dimension::Auto) => Margin::Auto,
        Some(dimension) => px(Some(dimension)).map_or(Margin::None, |px| Margin::Px(Px::new(px))),
        None => Margin::None,
    };
    let border = |side: css::BorderSide| match (side.drawn, px(side.width)) {
        (Some(true), Some(width)) => Border { width: Px::new(width), color: side.color.or(text) },
        _ => Border::default(),
    };
    let [top, right, bottom, left] = declared.padding.map(|side| Px::new(px(side).unwrap_or(0.0)));
    let [border_top, border_right, border_bottom, border_left] = declared.border.map(border);
    // A look's sizes are its whole box's. CSS measures the content alone unless the page says
    // otherwise, so the padding and frame lines go on top of what it declares.
    let (across, down) = match declared.border_box {
        Some(true) => (0.0, 0.0),
        _ => (
            left.get() + right.get() + border_left.width.get() + border_right.width.get(),
            top.get() + bottom.get() + border_top.width.get() + border_bottom.width.get(),
        ),
    };
    let length = |dimension: Option<Dimension>| match dimension? {
        Dimension::Percent(percent) => Some(Length::percent(percent)),
        Dimension::Auto => None,
        dimension => dimension.px(font).map(|px| Length::px(px.max(0.0) + across)),
    };
    Look {
        alignment: None,
        fill: declared.background.filter(|fill| !fill.is_clear()),
        backdrop: None,
        border: Sides { top: border_top, right: border_right, bottom: border_bottom, left: border_left },
        radius: declared.radius.map(|corner| match corner {
            Some(Dimension::Percent(percent)) => Length::percent(percent),
            corner => px(corner).map_or_else(Length::default, Length::px),
        }),
        padding: Sides { top, right, bottom, left },
        margin_left: margin(declared.margin[3]),
        margin_right: margin(declared.margin[1]),
        width: length(declared.width),
        min_width: px(declared.min_width).map(|width| Px::new(width + across)),
        max_width: length(declared.max_width).filter(|max| *max != Length::Percent(10_000)),
        height: [declared.height, declared.min_height]
            .into_iter()
            .filter_map(px)
            .reduce(f32::max)
            .map(|height| Px::new(height + down)),
        grow: declared.grow.map_or(0, |grow| (grow.clamp(0.0, 100.0) * 100.0).round() as u16),
        cross: declared.cross_self.or(match (auto(declared.margin[0]), auto(declared.margin[2])) {
            (true, true) => Some(Cross::Center),
            (true, false) => Some(Cross::End),
            (false, true) => Some(Cross::Start),
            (false, false) => None,
        }),
    }
}

/// Whether `look` draws nothing but a quote's line: a frame line down its left, set off from what
/// it holds by its left padding and from what is beside it by its left margin. It is the line
/// most mail programs draw beside the history a reply quotes (Gmail's `gmail_quote`), which Ore
/// draws its own way. A quote that designs more (a fill, another frame line, round corners, a
/// width) draws a box.
pub(super) fn only_quote_line(look: &Look) -> bool {
    let line = Look {
        alignment: look.alignment,
        border: Sides { left: look.border.left, ..Sides::default() },
        padding: Sides { left: look.padding.left, ..Sides::default() },
        margin_left: look.margin_left,
        ..Look::default()
    };
    *look == line && look.margin_left != Margin::Auto
}

/// Whether a margin is `auto`, which in a row of boxes takes up the room left over.
fn auto(margin: Option<Dimension>) -> bool {
    margin == Some(Dimension::Auto)
}

#[cfg(test)]
mod tests;
