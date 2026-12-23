//! Colours given by hue, or in a space made for the eye, as the sRGB Ore draws in: a colour past
//! what sRGB shows comes to the nearest it does, channel by channel.

use ore_core::document::Color;

use super::{Parts, number, number_or_none};

pub(super) fn hsl(parts: &Parts) -> Option<Color> {
    let [hue, saturation, lightness] = parts.channels;
    let (hue, saturation, lightness) = (hue_of(hue)?, share(saturation, 100.0)?, share(lightness, 100.0)?);
    Some(rgb(hsl_channels(hue, saturation, lightness), parts.alpha))
}

pub(super) fn hwb(parts: &Parts) -> Option<Color> {
    let [hue, white, black] = parts.channels;
    let (hue, white, black) = (hue_of(hue)?, share(white, 100.0)?, share(black, 100.0)?);
    if white + black >= 1.0 {
        return Some(rgb([white / (white + black); 3], parts.alpha));
    }
    Some(rgb(hsl_channels(hue, 1.0, 0.5).map(|tone| tone * (1.0 - white - black) + white), parts.alpha))
}

pub(super) fn lab(parts: &Parts) -> Option<Color> {
    let [lightness, a, b] = parts.channels;
    Some(from_lab(scaled(lightness, 100.0)?, scaled(a, 125.0)?, scaled(b, 125.0)?, parts.alpha))
}

pub(super) fn lch(parts: &Parts) -> Option<Color> {
    let [lightness, chroma, hue] = parts.channels;
    let (chroma, hue) = (scaled(chroma, 150.0)?, (hue_of(hue)? * 360.0).to_radians());
    Some(from_lab(scaled(lightness, 100.0)?, chroma * hue.cos(), chroma * hue.sin(), parts.alpha))
}

pub(super) fn oklab(parts: &Parts) -> Option<Color> {
    let [lightness, a, b] = parts.channels;
    Some(from_oklab(scaled(lightness, 1.0)?, scaled(a, 0.4)?, scaled(b, 0.4)?, parts.alpha))
}

pub(super) fn oklch(parts: &Parts) -> Option<Color> {
    let [lightness, chroma, hue] = parts.channels;
    let (chroma, hue) = (scaled(chroma, 0.4)?, (hue_of(hue)? * 360.0).to_radians());
    Some(from_oklab(scaled(lightness, 1.0)?, chroma * hue.cos(), chroma * hue.sin(), parts.alpha))
}

/// Channels `0`–`1` of the RGB space `space` names, one screens show.
pub(super) fn in_space(space: &str, parts: &Parts) -> Option<Color> {
    let [r, g, b] = parts.channels.map(|channel| scaled(channel, 1.0));
    let channels = [r?, g?, b?];
    match space {
        "srgb" => Some(rgb(channels, parts.alpha)),
        "srgb-linear" => Some(encoded(channels, parts.alpha)),
        "display-p3" => {
            let light = |tone: f32| {
                if tone <= 0.040_45 { tone / 12.92 } else { ((tone + 0.055) / 1.055).powf(2.4) }
            };
            let [r, g, b] = channels.map(light);
            Some(encoded(
                [
                    1.224_940_2 * r - 0.224_940_2 * g,
                    -0.042_056_96 * r + 1.042_057 * g,
                    -0.019_637_55 * r - 0.078_636_05 * g + 1.098_273_6 * b,
                ],
                parts.alpha,
            ))
        }
        _ => None,
    }
}

/// A hue as a share of the whole turn.
fn hue_of(part: &str) -> Option<f32> {
    let turns = [("deg", 360.0), ("grad", 400.0), ("rad", std::f32::consts::TAU), ("turn", 1.0)];
    let (written, turn) =
        turns.iter().find_map(|(unit, turn)| Some((part.strip_suffix(unit)?, *turn))).unwrap_or((part, 360.0));
    Some((number_or_none(written)? / turn).rem_euclid(1.0))
}

/// A percentage, or a number out of `whole`, as a share of it from 0 to 1.
fn share(part: &str, whole: f32) -> Option<f32> {
    Some((scaled(part, whole)? / whole).clamp(0.0, 1.0))
}

/// A number, or a percentage of `whole`.
fn scaled(part: &str, whole: f32) -> Option<f32> {
    match part.strip_suffix('%') {
        Some(percent) => Some(number(percent)? / 100.0 * whole),
        None => number_or_none(part),
    }
}

/// `channels`, each from 0 to 1, as a colour.
fn rgb(channels: [f32; 3], alpha: u8) -> Color {
    let [r, g, b] = channels.map(|channel| (channel * 255.0).round().clamp(0.0, 255.0) as u8);
    Color::rgba(r, g, b, alpha)
}

fn hsl_channels(hue: f32, saturation: f32, lightness: f32) -> [f32; 3] {
    let q =
        if lightness < 0.5 { lightness * (1.0 + saturation) } else { lightness + saturation - lightness * saturation };
    let p = 2.0 * lightness - q;
    [hue + 1.0 / 3.0, hue, hue - 1.0 / 3.0].map(|t| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    })
}

/// Light, as sRGB encodes it.
fn encoded(light: [f32; 3], alpha: u8) -> Color {
    let encode = |light: f32| if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 };
    rgb(light.map(encode), alpha)
}

/// From CIE Lab, of a D50 white, by CSS Color 4's conversions.
fn from_lab(lightness: f32, a: f32, b: f32, alpha: u8) -> Color {
    const EPSILON: f32 = 216.0 / 24389.0;
    const KAPPA: f32 = 24389.0 / 27.0;
    let y = (lightness + 16.0) / 116.0;
    let (x, z) = (y + a / 500.0, y - b / 200.0);
    let cubed = |f: f32| if f.powi(3) > EPSILON { f.powi(3) } else { (116.0 * f - 16.0) / KAPPA };
    let y = if lightness > KAPPA * EPSILON { y.powi(3) } else { lightness / KAPPA };
    let (x, z) = (cubed(x) * 0.964_295_7, cubed(z) * 0.825_104_6);
    // From XYZ of a D50 white straight to linear sRGB, whose white is D65.
    encoded(
        [
            3.134_136 * x - 1.617_386 * y - 0.490_662 * z,
            -0.978_795_5 * x + 1.916_254_5 * y + 0.033_442_9 * z,
            0.071_955_4 * x - 0.228_976_8 * y + 1.405_386 * z,
        ],
        alpha,
    )
}

/// From Oklab, by CSS Color 4's conversions.
fn from_oklab(lightness: f32, a: f32, b: f32, alpha: u8) -> Color {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    encoded(
        [
            4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_93 * s,
            -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s,
            -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        ],
        alpha,
    )
}
