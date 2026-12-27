//! What an element's styles ask for that Ore's drawing leaves out and a browser shows ([`Undrawn`]):
//! what turns, cuts, casts or sets in columns what is in the element. It is noted, not read: a page with
//! any of it is one a web view shows better.
//!
//! What shows alike either way isn't noted: a value that asks for nothing (`none`, `rotate(0deg)`, which
//! pages write to have a browser draw apart), and Internet Explorer's own filters.

/// The effects an element's styles ask for that Ore doesn't draw, the last of a property winning.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Undrawn(u16);

/// One of them, by its bit.
#[derive(Clone, Copy)]
#[repr(u16)]
enum Effect {
    Transform = 1,
    Translate = 1 << 1,
    Rotate = 1 << 2,
    Scale = 1 << 3,
    WritingMode = 1 << 4,
    Columns = 1 << 5,
    TextShadow = 1 << 6,
    TextStroke = 1 << 7,
    Outline = 1 << 8,
    Filter = 1 << 9,
    Blend = 1 << 10,
    Clip = 1 << 11,
    Mask = 1 << 12,
    Shape = 1 << 13,
    BorderImage = 1 << 14,
    Fitted = 1 << 15,
}

/// The filters CSS has: what else a page writes is Internet Explorer's.
const FILTERS: &[&str] =
    &["blur", "brightness", "contrast", "drop-shadow", "grayscale", "hue-rotate", "invert", "saturate", "sepia"];

/// The kinds of line an outline is drawn with.
const LINES: &[&str] = &["solid", "dashed", "dotted", "double", "groove", "ridge", "inset", "outset", "auto"];

impl Undrawn {
    /// Takes in the declaration of `property`, its value `keyword`.
    pub fn note(&mut self, property: &str, keyword: &str) {
        let Some((effect, shows)) = asked(property, keyword) else { return };
        let bit = effect as u16;
        self.0 = if shows { self.0 | bit } else { self.0 & !bit };
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// The effect `property` asks for, and whether its value `keyword` shows any; `None` for a property Ore
/// draws, or no browser shows.
fn asked(property: &str, keyword: &str) -> Option<(Effect, bool)> {
    let is_some = !matches!(keyword, "none" | "normal" | "auto");
    let names =
        |words: &[&str]| keyword.split(|c: char| !(c.is_alphanumeric() || c == '-')).any(|w| words.contains(&w));
    Some(match property {
        "transform" => (Effect::Transform, transforms(keyword)),
        "translate" => (Effect::Translate, measures(keyword, 0.0)),
        "rotate" => (Effect::Rotate, measures(keyword, 0.0)),
        "scale" => (Effect::Scale, measures(keyword, 1.0)),
        "writing-mode" => (Effect::WritingMode, !matches!(keyword, "horizontal-tb" | "lr" | "lr-tb" | "rl" | "rl-tb")),
        "columns" | "column-count" | "column-width" => (Effect::Columns, measures(keyword, 1.0)),
        "text-shadow" => (Effect::TextShadow, is_some),
        "text-stroke" | "text-stroke-width" => (Effect::TextStroke, measures(keyword, 0.0)),
        "outline" | "outline-style" => (Effect::Outline, names(LINES)),
        "filter" | "backdrop-filter" => (Effect::Filter, names(FILTERS)),
        "mix-blend-mode" | "background-blend-mode" => (Effect::Blend, is_some),
        "clip-path" => (Effect::Clip, is_some),
        "mask" | "mask-image" => (Effect::Mask, is_some),
        "shape-outside" => (Effect::Shape, is_some),
        "border-image" | "border-image-source" => (Effect::BorderImage, is_some),
        "aspect-ratio" => (Effect::Fitted, is_some),
        _ => return None,
    })
}

/// Whether the functions of `keyword`, a `transform`, come to anything but where the element stands.
fn transforms(keyword: &str) -> bool {
    keyword.split(')').filter_map(|function| function.split_once('(')).any(|(name, by)| {
        let name = name.trim();
        name.starts_with("matrix") || measures(by, if name.starts_with("scale") { 1.0 } else { 0.0 })
    })
}

/// Whether a number in `keyword`, whatever its unit, is another than `still`.
fn measures(keyword: &str, still: f32) -> bool {
    let numbers = keyword.split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')' | '/'));
    numbers
        .filter_map(|word| {
            let end = word.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))).unwrap_or(word.len());
            super::super::number(&word[..end])
        })
        .any(|number| number != still)
}

#[cfg(test)]
mod tests;
