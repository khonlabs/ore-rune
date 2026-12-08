//! CSS values as a page writes them: lengths in any absolute or relative unit, colours by any of
//! their names or notations, and the keywords the reader acts on.

use ore_core::document::Color;

/// A length as written, before what it is relative to is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Dimension {
    /// In CSS pixels.
    Px(f32),
    /// Times the element's font size (`em`, and `rem`, `ex` and `ch` by their usual shares of it).
    Em(f32),
    /// A share of what holds it, in percent.
    Percent(f32),
    Auto,
}

impl Dimension {
    /// In pixels, where text is `font` pixels large; `None` for a share of a layout not yet known
    /// and for `auto`.
    pub fn px(self, font: f32) -> Option<f32> {
        match self {
            Self::Px(px) => Some(px),
            Self::Em(em) => Some(em * font),
            Self::Percent(_) | Self::Auto => None,
        }
    }
}

/// A length: `12px`, `9pt`, `1.5em`, `50%`, `auto`, or a bare number, which mail written for old
/// browsers relies on, as pixels. `None` for what a mail reader can't place (`vw`, `calc()`).
pub(crate) fn dimension(value: &str) -> Option<Dimension> {
    let value = value.trim();
    if value.eq_ignore_ascii_case("auto") {
        return Some(Dimension::Auto);
    }
    let split = value.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(value.len());
    let (digits, unit) = value.split_at(split);
    let n = number(digits)?;
    let px = |scale: f32| Some(Dimension::Px(n * scale));
    match unit.to_ascii_lowercase().as_str() {
        "" | "px" => px(1.0),
        "pt" => px(4.0 / 3.0),
        "pc" => px(16.0),
        "in" => px(96.0),
        "cm" => px(96.0 / 2.54),
        "mm" => px(96.0 / 25.4),
        "q" => px(96.0 / 101.6),
        "em" | "rem" => Some(Dimension::Em(n)),
        "ex" | "ch" => Some(Dimension::Em(n / 2.0)),
        "%" => Some(Dimension::Percent(n)),
        _ if n == 0.0 => px(0.0),
        _ => None,
    }
}

/// A length in pixels or points (`12px`, `9pt`, a bare number), as pixels: what an HTML attribute
/// such as `width` or `cellpadding` holds.
pub(crate) fn length(value: &str) -> Option<f32> {
    match dimension(value)? {
        Dimension::Px(px) if px >= 0.0 => Some(px),
        _ => None,
    }
}

/// A plain number, finite.
pub(crate) fn number(value: &str) -> Option<f32> {
    value.trim().parse::<f32>().ok().filter(|n| n.is_finite())
}

/// A colour in any CSS notation: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`/`rgba()`,
/// `hsl()`/`hsla()`, a name, or `transparent`. `None` for `currentColor` and what isn't a colour.
pub(crate) fn color(value: &str) -> Option<Color> {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        return hex_color(hex);
    }
    let lower = value.to_ascii_lowercase();
    if let Some((function, arguments)) = lower.split_once('(') {
        let arguments = arguments.strip_suffix(')')?;
        return match function.trim() {
            "rgb" | "rgba" => rgb_function(arguments),
            "hsl" | "hsla" => hsl_function(arguments),
            _ => None,
        };
    }
    if lower == "transparent" {
        return Some(Color::rgba(0, 0, 0, 0));
    }
    named(&lower)
}

/// A colour in an HTML attribute (`bgcolor`, `color`): CSS's notations, or hex digits without
/// their `#`, as old mail writes them.
pub(crate) fn legacy_color(value: &str) -> Option<Color> {
    let value = value.trim();
    color(value).or_else(|| matches!(value.len(), 3 | 6).then(|| hex_color(value)).flatten())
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

/// The parts of a colour function, split on commas, spaces and the `/` before alpha.
fn parts(arguments: &str) -> Vec<&str> {
    arguments.split(|c: char| c == ',' || c == '/' || c.is_whitespace()).filter(|part| !part.is_empty()).collect()
}

/// A channel `0`–`255`, or a percentage of it.
fn channel(part: &str) -> Option<u8> {
    let value = match part.strip_suffix('%') {
        Some(percent) => number(percent)? * 2.55,
        None => number(part)?,
    };
    Some(value.round().clamp(0.0, 255.0) as u8)
}

/// Alpha `0`–`1`, or a percentage; opaque when not written.
fn alpha(part: Option<&&str>) -> Option<u8> {
    let Some(part) = part else { return Some(255) };
    let value = match part.strip_suffix('%') {
        Some(percent) => number(percent)? / 100.0,
        None => number(part)?,
    };
    Some((value.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn rgb_function(arguments: &str) -> Option<Color> {
    let parts = parts(arguments);
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    Some(Color::rgba(channel(parts[0])?, channel(parts[1])?, channel(parts[2])?, alpha(parts.get(3))?))
}

fn hsl_function(arguments: &str) -> Option<Color> {
    let parts = parts(arguments);
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    let hue = number(parts[0].trim_end_matches("deg"))?.rem_euclid(360.0) / 360.0;
    let share = |part: &str| number(part.trim_end_matches('%')).map(|n| (n / 100.0).clamp(0.0, 1.0));
    let (saturation, lightness) = (share(parts[1])?, share(parts[2])?);
    let q =
        if lightness < 0.5 { lightness * (1.0 + saturation) } else { lightness + saturation - lightness * saturation };
    let p = 2.0 * lightness - q;
    let tone = |t: f32| {
        let t = t.rem_euclid(1.0);
        let value = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (value * 255.0).round().clamp(0.0, 255.0) as u8
    };
    Some(Color::rgba(tone(hue + 1.0 / 3.0), tone(hue), tone(hue - 1.0 / 3.0), alpha(parts.get(3))?))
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
