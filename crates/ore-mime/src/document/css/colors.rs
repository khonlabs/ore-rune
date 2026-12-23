//! Colours as a page writes them: by name, and in every notation CSS has.

mod spaces;

use ore_core::document::{Color, ColorScheme};

use super::values::number;
use super::{function, split_outside, words};

/// A colour as declared, before the element's own and the window are known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ink {
    Color(Color),
    /// The colour of the element's text (`currentcolor`).
    Text,
    /// The window's own ink, as text no page colours has.
    Reader,
    /// The window's own for links.
    Link,
    /// The window's own for frame lines that say no colour, as old attributes ask for them.
    Line,
    /// One in a light window and one in a dark one (`light-dark()`).
    Schemes([Color; 2]),
}

impl Ink {
    pub const CLEAR: Self = Self::Color(Color::CLEAR);

    /// `value` in any CSS notation: `None` for what isn't a colour.
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        // A window's own, by the names a browser and Outlook have for them.
        match value.to_ascii_lowercase().as_str() {
            "currentcolor" => return Some(Self::Text),
            "canvastext" | "windowtext" => return Some(Self::Reader),
            "linktext" => return Some(Self::Link),
            _ => {}
        }
        if let Some((name, arguments)) = function(value)
            && name.eq_ignore_ascii_case("light-dark")
        {
            let mut each = split_outside(arguments, ',').map(color);
            return match (each.next(), each.next(), each.next()) {
                (Some(Some(light)), Some(Some(dark)), None) => Some(Self::Schemes([light, dark])),
                _ => None,
            };
        }
        color(value).map(Self::Color)
    }

    /// The colour it comes to in `scheme` on an element whose text is `text`: `None` for the
    /// reader's own.
    pub fn used(self, scheme: ColorScheme, text: Option<Color>) -> Option<Color> {
        match self {
            Self::Color(color) => Some(color),
            Self::Text => text,
            Self::Reader | Self::Link | Self::Line => None,
            Self::Schemes([light, dark]) => Some(if scheme == ColorScheme::Dark { dark } else { light }),
        }
    }
}

/// The most characters of an attribute's colour a browser reads.
const MAX_LEGACY: usize = 128;

/// A colour in any CSS notation: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `hsl()`,
/// `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`, `color()`, a name, or `transparent`. `None` for
/// what isn't a colour, and for one relative to another (`currentcolor`).
pub(crate) fn color(value: &str) -> Option<Color> {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        return hex_color(hex);
    }
    let lower = value.to_ascii_lowercase();
    if let Some((name, arguments)) = function(&lower) {
        if name == "color" {
            let (space, channels) = arguments.trim().split_once(char::is_whitespace)?;
            return spaces::in_space(space, &Parts::of(channels)?);
        }
        let parts = Parts::of(arguments)?;
        return match name {
            "rgb" | "rgba" => Some(Color::rgba(
                channel(parts.channels[0])?,
                channel(parts.channels[1])?,
                channel(parts.channels[2])?,
                parts.alpha,
            )),
            "hsl" | "hsla" => spaces::hsl(&parts),
            "hwb" => spaces::hwb(&parts),
            "lab" => spaces::lab(&parts),
            "lch" => spaces::lch(&parts),
            "oklab" => spaces::oklab(&parts),
            "oklch" => spaces::oklch(&parts),
            _ => None,
        };
    }
    match lower.as_str() {
        "transparent" => Some(Color::CLEAR),
        // A browser's own, in the light window a page is written for.
        "canvas" | "window" | "field" | "buttonhighlight" => Some(Color::WHITE),
        "fieldtext" | "buttontext" => Some(Color::BLACK),
        "buttonface" => Some(Color::rgb(0xef, 0xef, 0xef)),
        "graytext" => Some(Color::rgb(0x80, 0x80, 0x80)),
        name => named(name),
    }
}

/// A colour in an HTML attribute (`bgcolor`, `color`), as browsers have read them since before
/// CSS: a name or `#rgb`, else as many hex digits as are there, whatever is none of them a zero, in
/// three equal parts (HTML's "rules for parsing a legacy colour value").
pub(crate) fn legacy_color(value: &str) -> Option<Color> {
    let value = value.trim();
    if value.is_empty() || value.eq_ignore_ascii_case("transparent") {
        return None;
    }
    if let Some(color) = named(&value.to_ascii_lowercase()) {
        return Some(color);
    }
    if let Some(short) = value.strip_prefix('#').filter(|digits| digits.len() == 3).and_then(hex_color) {
        return Some(short);
    }
    let digits = value.strip_prefix('#').unwrap_or(value).chars().take(MAX_LEGACY);
    let mut digits: Vec<u8> = digits.map(|c| c.to_digit(16).map_or(0, |digit| digit as u8)).collect();
    digits.resize(digits.len().max(1).next_multiple_of(3), 0);
    let mut parts: Vec<&[u8]> = digits.chunks(digits.len() / 3).collect();
    // The last eight of each, from where the first of them starts to be more than zero.
    let longest = parts[0].len().min(8);
    parts.iter_mut().for_each(|part| *part = &part[part.len() - longest..]);
    let zeros = |part: &&[u8]| part.iter().take_while(|digit| **digit == 0).count();
    let leading = parts.iter().map(zeros).min().unwrap_or(0).min(longest.saturating_sub(2));
    let channel = |part: &[u8]| part[leading..].iter().take(2).fold(0, |channel, digit| channel * 16 + digit);
    Some(Color::rgb(channel(parts[0]), channel(parts[1]), channel(parts[2])))
}

fn hex_color(hex: &str) -> Option<Color> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let digit = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok();
    let pair = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let short = |i: usize| digit(i).map(|d| d * 17);
    match hex.len() {
        3 => Some(Color::rgb(short(0)?, short(1)?, short(2)?)),
        4 => Some(Color::rgba(short(0)?, short(1)?, short(2)?, short(3)?)),
        6 => Some(Color::rgb(pair(0)?, pair(2)?, pair(4)?)),
        8 => Some(Color::rgba(pair(0)?, pair(2)?, pair(4)?, pair(6)?)),
        _ => None,
    }
}

/// What a colour function is given: its three channels, as written, and how opaque it is.
struct Parts<'a> {
    channels: [&'a str; 3],
    alpha: u8,
}

impl<'a> Parts<'a> {
    /// Of `r, g, b, a` as CSS first wrote them, and `r g b / a` as it does now.
    fn of(arguments: &'a str) -> Option<Self> {
        let (channels, after) = match arguments.split_once('/') {
            Some((channels, alpha)) => (channels, Some(alpha.trim())),
            None => (arguments, None),
        };
        let mut parts: Vec<&str> =
            if channels.contains(',') { channels.split(',').map(str::trim).collect() } else { words(channels) };
        let written = if parts.len() == 4 && after.is_none() { parts.pop() } else { after };
        let channels = parts.try_into().ok()?;
        Some(Self { channels, alpha: written.map_or(Some(255), alpha)? })
    }
}

/// A channel `0`–`255`, or a percentage of it.
fn channel(part: &str) -> Option<u8> {
    let value = match part.strip_suffix('%') {
        Some(percent) => number(percent)? * 2.55,
        None => number_or_none(part)?,
    };
    Some(value.round().clamp(0.0, 255.0) as u8)
}

/// A number, or `none`, which counts as zero.
fn number_or_none(part: &str) -> Option<f32> {
    if part == "none" { Some(0.0) } else { number(part) }
}

/// Alpha `0`–`1`, or a percentage.
fn alpha(part: &str) -> Option<u8> {
    let value = match part.strip_suffix('%') {
        Some(percent) => number(percent)? / 100.0,
        None => number_or_none(part)?,
    };
    Some((value.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// A colour by its CSS name, in lowercase.
fn named(name: &str) -> Option<Color> {
    let index = NAMED.binary_search_by(|(known, _)| known.cmp(&name)).ok()?;
    let rgb = NAMED[index].1;
    Some(Color::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
}

/// Every CSS colour name, sorted, with its colour as `0xRRGGBB`.
const NAMED: &[(&str, u32)] = &[
    ("aliceblue", 0xF0F8FF),
    ("antiquewhite", 0xFAEBD7),
    ("aqua", 0x00FFFF),
    ("aquamarine", 0x7FFFD4),
    ("azure", 0xF0FFFF),
    ("beige", 0xF5F5DC),
    ("bisque", 0xFFE4C4),
    ("black", 0x000000),
    ("blanchedalmond", 0xFFEBCD),
    ("blue", 0x0000FF),
    ("blueviolet", 0x8A2BE2),
    ("brown", 0xA52A2A),
    ("burlywood", 0xDEB887),
    ("cadetblue", 0x5F9EA0),
    ("chartreuse", 0x7FFF00),
    ("chocolate", 0xD2691E),
    ("coral", 0xFF7F50),
    ("cornflowerblue", 0x6495ED),
    ("cornsilk", 0xFFF8DC),
    ("crimson", 0xDC143C),
    ("cyan", 0x00FFFF),
    ("darkblue", 0x00008B),
    ("darkcyan", 0x008B8B),
    ("darkgoldenrod", 0xB8860B),
    ("darkgray", 0xA9A9A9),
    ("darkgreen", 0x006400),
    ("darkgrey", 0xA9A9A9),
    ("darkkhaki", 0xBDB76B),
    ("darkmagenta", 0x8B008B),
    ("darkolivegreen", 0x556B2F),
    ("darkorange", 0xFF8C00),
    ("darkorchid", 0x9932CC),
    ("darkred", 0x8B0000),
    ("darksalmon", 0xE9967A),
    ("darkseagreen", 0x8FBC8F),
    ("darkslateblue", 0x483D8B),
    ("darkslategray", 0x2F4F4F),
    ("darkslategrey", 0x2F4F4F),
    ("darkturquoise", 0x00CED1),
    ("darkviolet", 0x9400D3),
    ("deeppink", 0xFF1493),
    ("deepskyblue", 0x00BFFF),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("dodgerblue", 0x1E90FF),
    ("firebrick", 0xB22222),
    ("floralwhite", 0xFFFAF0),
    ("forestgreen", 0x228B22),
    ("fuchsia", 0xFF00FF),
    ("gainsboro", 0xDCDCDC),
    ("ghostwhite", 0xF8F8FF),
    ("gold", 0xFFD700),
    ("goldenrod", 0xDAA520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xADFF2F),
    ("grey", 0x808080),
    ("honeydew", 0xF0FFF0),
    ("hotpink", 0xFF69B4),
    ("indianred", 0xCD5C5C),
    ("indigo", 0x4B0082),
    ("ivory", 0xFFFFF0),
    ("khaki", 0xF0E68C),
    ("lavender", 0xE6E6FA),
    ("lavenderblush", 0xFFF0F5),
    ("lawngreen", 0x7CFC00),
    ("lemonchiffon", 0xFFFACD),
    ("lightblue", 0xADD8E6),
    ("lightcoral", 0xF08080),
    ("lightcyan", 0xE0FFFF),
    ("lightgoldenrodyellow", 0xFAFAD2),
    ("lightgray", 0xD3D3D3),
    ("lightgreen", 0x90EE90),
    ("lightgrey", 0xD3D3D3),
    ("lightpink", 0xFFB6C1),
    ("lightsalmon", 0xFFA07A),
    ("lightseagreen", 0x20B2AA),
    ("lightskyblue", 0x87CEFA),
    ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xB0C4DE),
    ("lightyellow", 0xFFFFE0),
    ("lime", 0x00FF00),
    ("limegreen", 0x32CD32),
    ("linen", 0xFAF0E6),
    ("magenta", 0xFF00FF),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66CDAA),
    ("mediumblue", 0x0000CD),
    ("mediumorchid", 0xBA55D3),
    ("mediumpurple", 0x9370DB),
    ("mediumseagreen", 0x3CB371),
    ("mediumslateblue", 0x7B68EE),
    ("mediumspringgreen", 0x00FA9A),
    ("mediumturquoise", 0x48D1CC),
    ("mediumvioletred", 0xC71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xF5FFFA),
    ("mistyrose", 0xFFE4E1),
    ("moccasin", 0xFFE4B5),
    ("navajowhite", 0xFFDEAD),
    ("navy", 0x000080),
    ("oldlace", 0xFDF5E6),
    ("olive", 0x808000),
    ("olivedrab", 0x6B8E23),
    ("orange", 0xFFA500),
    ("orangered", 0xFF4500),
    ("orchid", 0xDA70D6),
    ("palegoldenrod", 0xEEE8AA),
    ("palegreen", 0x98FB98),
    ("paleturquoise", 0xAFEEEE),
    ("palevioletred", 0xDB7093),
    ("papayawhip", 0xFFEFD5),
    ("peachpuff", 0xFFDAB9),
    ("peru", 0xCD853F),
    ("pink", 0xFFC0CB),
    ("plum", 0xDDA0DD),
    ("powderblue", 0xB0E0E6),
    ("purple", 0x800080),
    ("rebeccapurple", 0x663399),
    ("red", 0xFF0000),
    ("rosybrown", 0xBC8F8F),
    ("royalblue", 0x4169E1),
    ("saddlebrown", 0x8B4513),
    ("salmon", 0xFA8072),
    ("sandybrown", 0xF4A460),
    ("seagreen", 0x2E8B57),
    ("seashell", 0xFFF5EE),
    ("sienna", 0xA0522D),
    ("silver", 0xC0C0C0),
    ("skyblue", 0x87CEEB),
    ("slateblue", 0x6A5ACD),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("snow", 0xFFFAFA),
    ("springgreen", 0x00FF7F),
    ("steelblue", 0x4682B4),
    ("tan", 0xD2B48C),
    ("teal", 0x008080),
    ("thistle", 0xD8BFD8),
    ("tomato", 0xFF6347),
    ("turquoise", 0x40E0D0),
    ("violet", 0xEE82EE),
    ("wheat", 0xF5DEB3),
    ("white", 0xFFFFFF),
    ("whitesmoke", 0xF5F5F5),
    ("yellow", 0xFFFF00),
    ("yellowgreen", 0x9ACD32),
];

#[cfg(test)]
mod tests;
