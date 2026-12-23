//! What is painted on an element's box: its fill, the pictures and blends of colour over it, and
//! the shadows it casts.

mod blends;

pub(crate) use blends::BlendValue;

use super::super::values::dimension;
use super::super::{Ink, function, split_outside, words};
use super::{Declared, Dimension};

/// The most pictures and blends painted on one box, and the most shadows.
const MOST: usize = 16;

/// One picture or blend painted behind an element, as declared.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LayerPaint {
    Nothing,
    /// A picture at this address, as written.
    Picture(String),
    Blend(BlendValue),
}

impl LayerPaint {
    fn parse(value: &str) -> Option<Self> {
        if value.eq_ignore_ascii_case("none") {
            return Some(Self::Nothing);
        }
        let (name, arguments) = function(value)?;
        match name.to_ascii_lowercase().as_str() {
            "url" | "src" => Some(Self::picture(arguments)),
            // The first picture of a set is its plainest: `url(a.png) 1x, url(b.png) 2x`.
            "image-set" | "-webkit-image-set" => {
                let first = words(split_outside(arguments, ',').next()?).first().copied()?;
                match function(first) {
                    Some((_, address)) => Some(Self::picture(address)),
                    None => Some(Self::picture(first)),
                }
            }
            name => BlendValue::parse(name, arguments).map(Self::Blend),
        }
    }

    fn picture(address: &str) -> Self {
        Self::Picture(address.trim().trim_matches(['"', '\'']).to_owned())
    }
}

/// How large a layer is painted, as declared (`background-size`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum LayerSizeValue {
    #[default]
    Own,
    Cover,
    Contain,
    /// So wide and so tall; `None` for a side that keeps the picture's shape.
    Set([Option<Dimension>; 2]),
}

impl LayerSizeValue {
    fn parse(value: &str) -> Option<Self> {
        let side = |word: &str| match dimension(word)? {
            Dimension::Auto => Some(None),
            size if size.is_length() && !size.is_negative() => Some(Some(size)),
            _ => None,
        };
        match words(value).as_slice() {
            ["cover"] => Some(Self::Cover),
            ["contain"] => Some(Self::Contain),
            ["auto"] | ["auto", "auto"] => Some(Self::Own),
            [across] => Some(Self::Set([side(across)?, None])),
            [across, down] => Some(Self::Set([side(across)?, side(down)?])),
            _ => None,
        }
    }
}

/// A shadow, as declared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShadowValue {
    /// Right, down, blur, spread.
    pub lengths: [Dimension; 4],
    /// The text's own colour where it says none.
    pub ink: Option<Ink>,
    pub inset: bool,
}

impl ShadowValue {
    fn parse(value: &str) -> Option<Self> {
        let mut shadow = Self { lengths: [Dimension::ZERO; 4], ink: None, inset: false };
        let mut said = 0;
        for word in words(value) {
            if word == "inset" && !shadow.inset {
                shadow.inset = true;
            } else if let Some(length) = dimension(word).filter(|length| length.is_length()) {
                *shadow.lengths.get_mut(said)? = length;
                said += 1;
            } else {
                let ink = Ink::parse(word)?;
                if shadow.ink.replace(ink).is_some() {
                    return None;
                }
            }
        }
        (said >= 2).then_some(shadow)
    }
}

impl Declared {
    /// Applies `property`, whose value is `value` as written and `keyword` in lowercase, where it
    /// says what is painted on the element: whether it does.
    pub(super) fn apply_background(&mut self, property: &str, value: &str, keyword: &str) -> bool {
        match property {
            "background-color" => self.background = Ink::parse(keyword).or(self.background),
            "background-image" => list(&mut self.layers, value, LayerPaint::parse),
            "background-size" => list(&mut self.layer_sizes, keyword, LayerSizeValue::parse),
            "background-position" => list(&mut self.layer_places, keyword, |place| position(&words(place))),
            "background-position-x" | "background-position-y" => {
                let axis = usize::from(property.ends_with('y'));
                let Some(at) = place_on(axis, &words(keyword)) else { return true };
                if self.layer_places.is_empty() {
                    self.layer_places.push([Dimension::ZERO; 2]);
                }
                self.layer_places.iter_mut().for_each(|place| place[axis] = at);
            }
            "background-repeat" => list(&mut self.layer_repeats, keyword, |value| repeats(&words(value))),
            "background-clip" => self.clips_to_text = keyword == "text",
            "background" => self.background_shorthand(value),
            "box-shadow" if keyword == "none" => self.shadows.clear(),
            "box-shadow" => list(&mut self.shadows, keyword, ShadowValue::parse),
            _ => return false,
        }
        true
    }

    /// `background: [image] [place [/ size]] [repeat] …, … [colour]`: what it leaves out starts
    /// over.
    fn background_shorthand(&mut self, value: &str) {
        let Some(layers) = split_outside(value, ',').map(LayerValue::parse).collect::<Option<Vec<_>>>() else {
            return;
        };
        self.clips_to_text = layers.iter().any(|layer| layer.on_text);
        self.background = Some(layers.last().and_then(|layer| layer.ink).unwrap_or(Ink::CLEAR));
        self.layer_sizes = layers.iter().take(MOST).map(|layer| layer.size).collect();
        self.layer_places = layers.iter().take(MOST).map(|layer| layer.place).collect();
        self.layer_repeats = layers.iter().take(MOST).map(|layer| layer.repeats).collect();
        self.layers = layers.into_iter().take(MOST).map(|layer| layer.paint).collect();
        if self.layers.iter().all(|paint| *paint == LayerPaint::Nothing) {
            self.layers.clear();
        }
    }
}

/// One layer of a `background` shorthand.
struct LayerValue {
    paint: LayerPaint,
    ink: Option<Ink>,
    size: LayerSizeValue,
    place: [Dimension; 2],
    repeats: [bool; 2],
    on_text: bool,
}

impl LayerValue {
    fn parse(value: &str) -> Option<Self> {
        let mut layer = Self {
            paint: LayerPaint::Nothing,
            ink: None,
            size: LayerSizeValue::Own,
            place: [Dimension::ZERO; 2],
            repeats: [true; 2],
            on_text: false,
        };
        let (mut places, mut sizes, mut repeated, mut sized) = (Vec::new(), Vec::new(), Vec::new(), false);
        for written in words(value) {
            if let Some(paint) = LayerPaint::parse(written) {
                layer.paint = paint;
                continue;
            }
            let lower = written.to_ascii_lowercase();
            // A slash stands before the size, with room round it or none: `center/cover`.
            for (index, word) in split_outside(&lower, '/').enumerate() {
                sized |= index > 0;
                match word {
                    "" => {}
                    "repeat" | "no-repeat" | "repeat-x" | "repeat-y" | "space" | "round" => {
                        repeated.push(word.to_owned());
                    }
                    "text" => layer.on_text = true,
                    "scroll" | "fixed" | "local" | "border-box" | "padding-box" | "content-box" => {}
                    _ if is_place(word) || matches!(word, "auto" | "cover" | "contain") => {
                        if sized { &mut sizes } else { &mut places }.push(word.to_owned());
                    }
                    _ => layer.ink = Some(Ink::parse(word)?),
                }
            }
        }
        let borrowed = |words: &[String]| words.iter().map(String::as_str).collect::<Vec<_>>().join(" ");
        if !places.is_empty() {
            layer.place = position(&words(&borrowed(&places)))?;
        }
        if !sizes.is_empty() {
            layer.size = LayerSizeValue::parse(&borrowed(&sizes))?;
        }
        if !repeated.is_empty() {
            layer.repeats = repeats(&words(&borrowed(&repeated)))?;
        }
        Some(layer)
    }
}

/// Sets `into` to what `read` reads of each item of the list `value`, where it reads all of them.
fn list<T>(into: &mut Vec<T>, value: &str, read: impl Fn(&str) -> Option<T>) {
    if let Some(read) = split_outside(value, ',').take(MOST).map(|item| read(item.trim())).collect::<Option<Vec<T>>>() {
        *into = read;
    }
}

fn repeats(words: &[&str]) -> Option<[bool; 2]> {
    let one = |word: &str| match word {
        "repeat" | "space" | "round" => Some(true),
        "no-repeat" => Some(false),
        _ => None,
    };
    match words {
        ["repeat-x"] => Some([true, false]),
        ["repeat-y"] => Some([false, true]),
        [both] => one(both).map(|both| [both; 2]),
        [across, down] => Some([one(across)?, one(down)?]),
        _ => None,
    }
}

fn is_place(word: &str) -> bool {
    matches!(word, "left" | "right" | "top" | "bottom" | "center")
        || dimension(word).is_some_and(|place| place.is_length())
}

/// Where a layer sits across and down its box: `center`, `right 10px top`, `50% 0`.
pub(super) fn position(words: &[&str]) -> Option<[Dimension; 2]> {
    let is_down = |word: &str| matches!(word, "top" | "bottom");
    let is_across = |word: &str| matches!(word, "left" | "right");
    match words {
        [one] if is_down(one) => Some([Dimension::percent(50.0), place_on(1, words)?]),
        [_] => Some([place_on(0, words)?, Dimension::percent(50.0)]),
        [first, second] if is_down(first) || is_across(second) => {
            Some([place_on(0, &[second])?, place_on(1, &[first])?])
        }
        [first, second] => Some([place_on(0, &[first])?, place_on(1, &[second])?]),
        [first, rest @ ..] => {
            // Each side with how far from it, which may be left out.
            let next = if rest.first().is_some_and(|word| dimension(word).is_some()) { 2 } else { 1 };
            let (one, other) = words.split_at(next);
            let (across, down) = if is_down(first) { (other, one) } else { (one, other) };
            Some([place_on(0, across)?, place_on(1, down)?])
        }
        [] => None,
    }
}

/// Where along `axis`, 0 for across and 1 for down, `words` place a layer.
fn place_on(axis: usize, words: &[&str]) -> Option<Dimension> {
    let (start, end) = if axis == 0 { ("left", "right") } else { ("top", "bottom") };
    let length = |word: &str| dimension(word).filter(|place| place.is_length());
    match *words {
        ["center"] => Some(Dimension::percent(50.0)),
        [word] if word == start => Some(Dimension::ZERO),
        [word] if word == end => Some(Dimension::percent(100.0)),
        [word] => length(word),
        [side, from] if side == start => length(from),
        [side, from] if side == end => length(from).map(Dimension::back_from_end),
        _ => None,
    }
}
