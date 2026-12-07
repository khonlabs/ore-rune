//! What an element's `style` attribute says that changes how its text reads. Colours, fonts, sizes
//! and layout are the sender's design for their own page and stay out of the reader's; what is
//! kept is what carries meaning: text hidden from view (a newsletter's preview line, the desktop
//! or mobile copy of a block), emphasis, whitespace kept as written, and a picture's size.

/// The declarations of a `style` attribute this reader acts on. `None` where it says nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Declared {
    /// Not shown at all: `display: none`, `visibility: hidden`, `opacity: 0`, Outlook's
    /// `mso-hide: all`, or a height of zero with its overflow hidden.
    pub hidden: bool,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    /// Whitespace kept as written (`white-space: pre`, `pre-wrap`, `pre-line`, `break-spaces`).
    pub keeps_whitespace: Option<bool>,
    /// In CSS pixels, which are points.
    pub width: Option<f32>,
    pub height: Option<f32>,
    /// Both vertical margins set to zero: a paragraph that sits on the next line like a `div`.
    pub no_vertical_margin: bool,
}

impl Declared {
    pub fn read(style: &str) -> Self {
        let mut declared = Self::default();
        let (mut zero_height, mut overflow_hidden) = (false, false);
        let (mut margin_top, mut margin_bottom) = (None, None);
        for (property, value) in declarations(style) {
            match property.as_str() {
                "display" => declared.hidden |= value == "none",
                "visibility" => declared.hidden |= value == "hidden" || value == "collapse",
                "opacity" => declared.hidden |= number(&value) == Some(0.0),
                "mso-hide" => declared.hidden |= value == "all",
                "max-height" => zero_height |= length(&value) == Some(0.0),
                "height" => {
                    declared.height = length(&value);
                    zero_height |= declared.height == Some(0.0);
                }
                "overflow" | "overflow-y" => overflow_hidden |= value == "hidden" || value == "clip",
                "font-weight" => declared.bold = weight(&value),
                "font-style" => declared.italic = Some(value == "italic" || value.starts_with("oblique")),
                "text-decoration" | "text-decoration-line" => {
                    declared.underline = Some(value.contains("underline"));
                    declared.strike = Some(value.contains("line-through"));
                }
                "white-space" => {
                    declared.keeps_whitespace =
                        Some(matches!(value.as_str(), "pre" | "pre-wrap" | "pre-line" | "break-spaces"));
                }
                "width" => declared.width = length(&value),
                "margin" => {
                    let sides: Vec<Option<f32>> = value.split_whitespace().map(length).collect();
                    // One value sets all four sides; two or three set top (and bottom) first.
                    (margin_top, margin_bottom) = match sides.as_slice() {
                        [all] => (*all, *all),
                        [vertical, _] => (*vertical, *vertical),
                        [top, _, bottom] | [top, _, bottom, _] => (*top, *bottom),
                        _ => (margin_top, margin_bottom),
                    };
                }
                "margin-top" => margin_top = length(&value),
                "margin-bottom" => margin_bottom = length(&value),
                _ => {}
            }
        }
        declared.hidden |= zero_height && overflow_hidden;
        declared.no_vertical_margin = margin_top == Some(0.0) && margin_bottom == Some(0.0);
        declared
    }
}

/// `property: value` pairs, both trimmed and in lowercase, without `!important`. A value holding a
/// `;` (a `data:` URL) is cut there; what is cut off names no property read here.
fn declarations(style: &str) -> impl Iterator<Item = (String, String)> + '_ {
    style.split(';').filter_map(|declaration| {
        let (property, value) = declaration.split_once(':')?;
        let value = value.trim().to_ascii_lowercase();
        let value = value.strip_suffix("!important").map_or(value.as_str(), str::trim_end).to_owned();
        Some((property.trim().to_ascii_lowercase(), value))
    })
}

/// A plain number.
fn number(value: &str) -> Option<f32> {
    value.parse::<f32>().ok().filter(|n| n.is_finite())
}

/// A length in pixels or points (`12px`, `9pt`, or a bare number, which mail written for old
/// browsers relies on), as pixels; zero in any unit is zero. `None` for other units and for
/// percentages, which depend on a layout the reader doesn't have.
pub(crate) fn length(value: &str) -> Option<f32> {
    let value = value.trim();
    let (digits, scale) = match (value.strip_suffix("px"), value.strip_suffix("pt")) {
        (Some(pixels), _) => (pixels, 1.0),
        (_, Some(points)) => (points, 4.0 / 3.0),
        _ => (value, 1.0),
    };
    if let Some(n) = number(digits.trim_end()).filter(|n| *n >= 0.0) {
        return Some(n * scale);
    }
    let zero = value.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
    (number(zero) == Some(0.0)).then_some(0.0)
}

/// `font-weight` as bold or not.
fn weight(value: &str) -> Option<bool> {
    match value {
        "bold" | "bolder" => Some(true),
        "normal" | "lighter" => Some(false),
        _ => number(value).map(|n| n >= 600.0),
    }
}

#[cfg(test)]
mod tests;
