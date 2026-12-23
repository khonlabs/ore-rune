//! Lengths as a page writes them, in any unit and in CSS's sums (`calc()`, `min()`, `max()`,
//! `clamp()`), before what they are relative to is known.
//!
//! Reading one is linear in its length: brackets nest at most [`MAX_DEPTH`] deep.

use ore_core::document::Length;

use super::{function, split_outside};

/// The deepest a sum's brackets nest; a deeper one is no length.
const MAX_DEPTH: usize = 16;

/// How wide a box is taken to be where a length bounds a share of it, and the share has to be known
/// to bound it (`padding: min(5%, 24px)`): as wide as mail is designed.
const NOMINAL: f32 = 600.0;

/// How tall the window is taken to be (`vh`): the page scrolls in it, so mail can't fill it.
pub(super) const WINDOW_HEIGHT: f32 = 800.0;

/// The size of a page's root text, which `rem` measures: a browser's own.
const ROOT: f32 = 16.0;

/// What relative lengths are measured by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Scale {
    /// The size of the element's text, in pixels.
    pub font: f32,
    /// How wide the window is, in pixels.
    pub window: f32,
}

impl Scale {
    /// By the root text of a page as wide as mail is designed: for lengths few pages write any
    /// other way than in pixels and shares, which come out alike by any scale.
    pub const ROOT: Self = Self { font: ROOT, window: NOMINAL };
}

/// So many pixels and shares of what each is relative to, together.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Sum {
    px: f32,
    /// Times the element's font size.
    em: f32,
    /// Of what holds it.
    percent: f32,
    /// In hundredths of the window's width.
    view: f32,
}

impl Sum {
    fn times(self, factor: f32) -> Self {
        Self { px: self.px * factor, em: self.em * factor, percent: self.percent * factor, view: self.view * factor }
    }

    fn plus(self, other: Self) -> Self {
        Self {
            px: self.px + other.px,
            em: self.em + other.em,
            percent: self.percent + other.percent,
            view: self.view + other.view,
        }
    }

    fn length(self, by: Scale) -> Length {
        Length::sum(self.percent, self.px + self.em * by.font + self.view * by.window / 100.0)
    }
}

/// A length as written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Dimension {
    Auto,
    /// `fit-content`, `min-content` and `max-content`.
    Fit,
    Least,
    Most,
    /// A sum, and the bounds it is kept between (`clamp()`).
    Of {
        sum: Sum,
        least: Option<Sum>,
        most: Option<Sum>,
    },
}

impl Dimension {
    pub const ZERO: Self = Self::px(0.0);

    const fn of(sum: Sum) -> Self {
        Self::Of { sum, least: None, most: None }
    }

    /// In CSS pixels.
    pub const fn px(px: f32) -> Self {
        Self::of(Sum { px, em: 0.0, percent: 0.0, view: 0.0 })
    }

    /// Times the element's font size.
    pub const fn em(em: f32) -> Self {
        Self::of(Sum { px: 0.0, em, percent: 0.0, view: 0.0 })
    }

    /// A share of what holds it, in percent.
    pub const fn percent(percent: f32) -> Self {
        Self::of(Sum { px: 0.0, em: 0.0, percent, view: 0.0 })
    }

    /// How long it is, `None` for one that isn't a length, and the bounds it is kept between that
    /// only what holds it can settle.
    pub fn bounded(self, by: Scale) -> Option<(Length, Option<Length>, Option<Length>)> {
        let Self::Of { sum, least, most } = self else { return None };
        let [sum, least, most] = [Some(sum), least, most].map(|sum| sum.map(|sum| sum.length(by)));
        let sum = sum?;
        let known = |length: Option<Length>| length.is_none_or(|length| length.fixed().is_some());
        if !(known(Some(sum)) && known(least) && known(most)) {
            return Some((sum, least, most));
        }
        let mut px = sum.of(0.0);
        px = most.map_or(px, |most| px.min(most.of(0.0)));
        px = least.map_or(px, |least| px.max(least.of(0.0)));
        Some((Length::px(px), None, None))
    }

    /// How long it is: `None` for one that isn't a length.
    pub fn length(self, by: Scale) -> Option<Length> {
        let (length, least, most) = self.bounded(by)?;
        if least.is_none() && most.is_none() {
            return Some(length);
        }
        let mut px = length.of(NOMINAL);
        px = most.map_or(px, |most| px.min(most.of(NOMINAL)));
        Some(Length::px(least.map_or(px, |least| px.max(least.of(NOMINAL)))))
    }

    /// In pixels: `None` for a share of a box not yet laid out, and for one that isn't a length.
    pub fn in_px(self, by: Scale) -> Option<f32> {
        self.length(by)?.fixed()
    }

    /// Its length with every share of the window's width a share of what holds it: what the page
    /// fills with a box as wide as the window (`width: 100vw`).
    pub fn across(self) -> Self {
        let across = |sum: Sum| Sum { percent: sum.percent + sum.view, view: 0.0, ..sum };
        match self {
            Self::Of { sum, least, most } => {
                Self::Of { sum: across(sum), least: least.map(across), most: most.map(across) }
            }
            other => other,
        }
    }

    /// Its length in pixels and shares of what holds it alone, as an element inside takes it when
    /// it inherits it.
    pub fn settled(self, by: Scale) -> Self {
        let settled = |sum: Sum| Sum {
            px: sum.px + sum.em * by.font + sum.view * by.window / 100.0,
            percent: sum.percent,
            ..Sum::default()
        };
        match self {
            Self::Of { sum, least, most } => {
                Self::Of { sum: settled(sum), least: least.map(settled), most: most.map(settled) }
            }
            other => other,
        }
    }

    pub fn is_zero(self) -> bool {
        self == Self::ZERO
    }

    /// Whether it is less than nothing however it is measured, which most properties take for no
    /// value at all.
    pub fn is_negative(self) -> bool {
        let Self::Of { sum: Sum { px, em, percent, view }, least: None, most: None } = self else { return false };
        let parts = [px, em, percent, view];
        parts.iter().all(|part| *part <= 0.0) && parts.iter().any(|part| *part < 0.0)
    }

    /// Whether it is of what is around it alone: `em` and shares, with no pixels of its own.
    pub fn is_relative(self) -> bool {
        matches!(self, Self::Of { sum: Sum { px: 0.0, view: 0.0, .. }, .. })
    }

    /// So far back from the end of what holds it.
    pub fn back_from_end(self) -> Self {
        added(Self::percent(100.0), scaled_length(self, -1.0)).unwrap_or(Self::percent(100.0))
    }

    /// Whether it is a length rather than a keyword.
    pub fn is_length(self) -> bool {
        matches!(self, Self::Of { .. })
    }
}

/// A length: `12px`, `9pt`, `1.5em`, `50%`, `calc(100% - 20px)`, `min(100%, 600px)`, `auto` and the
/// like. A bare number is one only when it is zero.
pub(crate) fn dimension(value: &str) -> Option<Dimension> {
    let value = value.trim();
    match value.to_ascii_lowercase().as_str() {
        "auto" => return Some(Dimension::Auto),
        "fit-content" | "-webkit-fit-content" | "-moz-fit-content" => return Some(Dimension::Fit),
        "min-content" | "-webkit-min-content" => return Some(Dimension::Least),
        "max-content" | "-webkit-max-content" => return Some(Dimension::Most),
        "stretch" | "-webkit-fill-available" | "-moz-available" => return Some(Dimension::percent(100.0)),
        lower if lower.starts_with("fit-content(") => return Some(Dimension::Fit),
        _ => {}
    }
    match term(value, 0)? {
        Term::Length(length) => Some(length),
        Term::Number(0.0) => Some(Dimension::ZERO),
        Term::Number(_) => None,
    }
}

/// What a part of a sum is.
#[derive(Clone, Copy, Debug)]
enum Term {
    Number(f32),
    Length(Dimension),
}

/// One number, length or function of them, inside `depth` brackets.
fn term(value: &str, depth: usize) -> Option<Term> {
    let value = value.trim();
    if depth > MAX_DEPTH {
        return None;
    }
    if let Some((name, arguments)) = function(value) {
        let each = || split_outside(arguments, ',').map(|argument| sum(argument, depth + 1));
        return match name.to_ascii_lowercase().as_str() {
            "" | "calc" | "-webkit-calc" | "-moz-calc" => sum(arguments, depth + 1),
            "min" => bounded(each().collect::<Option<Vec<_>>>()?, f32::min, false),
            "max" => bounded(each().collect::<Option<Vec<_>>>()?, f32::max, true),
            "clamp" => match *each().collect::<Option<Vec<_>>>()? {
                [Term::Number(least), Term::Number(value), Term::Number(most)] => {
                    Some(Term::Number(value.min(most).max(least)))
                }
                [least, value, most] => {
                    let (Dimension::Of { sum, .. }, least, most) = (as_length(value)?, plain(least)?, plain(most)?)
                    else {
                        return None;
                    };
                    Some(Term::Length(Dimension::Of { sum, least: Some(least), most: Some(most) }))
                }
                _ => None,
            },
            // Room a device keeps for itself: none, in a window.
            "env" | "constant" => Some(Term::Length(Dimension::ZERO)),
            _ => None,
        };
    }
    let split = value.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(value.len());
    // `1e3px` is a thousand pixels, and `1em` one em.
    let exponent = value[split..].strip_prefix(['e', 'E']).and_then(|rest| {
        let digits = rest.strip_prefix(['+', '-']).unwrap_or(rest);
        let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
        (end > 0).then(|| split + 1 + (rest.len() - digits.len()) + end)
    });
    let (digits, unit) = value.split_at(exponent.unwrap_or(split));
    if digits.ends_with(char::is_whitespace) {
        return None;
    }
    let n = number(digits)?;
    let px = |scale: f32| Dimension::px(n * scale);
    let length = match unit.to_ascii_lowercase().as_str() {
        "" => return Some(Term::Number(n)),
        "px" => px(1.0),
        "pt" => px(4.0 / 3.0),
        "pc" => px(16.0),
        "in" => px(96.0),
        "cm" => px(96.0 / 2.54),
        "mm" => px(96.0 / 25.4),
        "q" => px(96.0 / 101.6),
        "em" => Dimension::em(n),
        "rem" => px(ROOT),
        "ex" | "ch" => Dimension::em(n / 2.0),
        "%" => Dimension::percent(n),
        "vw" | "dvw" | "svw" | "lvw" | "vi" | "cqw" => Dimension::of(Sum { view: n, ..Sum::default() }),
        "vh" | "dvh" | "svh" | "lvh" | "vb" => px(WINDOW_HEIGHT / 100.0),
        _ => return None,
    };
    Some(Term::Length(length))
}

/// A sum of products: `100% - 2 * 20px`.
fn sum(text: &str, depth: usize) -> Option<Term> {
    let mut total: Option<Term> = None;
    for (sign, product) in split_operators(text, true) {
        let next = self::product(product, depth)?;
        total = Some(match (total, next) {
            (None, next) => scaled(next, sign),
            (Some(Term::Number(a)), Term::Number(b)) => Term::Number(a + b * sign),
            (Some(Term::Length(a)), Term::Length(b)) => Term::Length(added(a, scaled_length(b, sign))?),
            _ => return None,
        });
    }
    total
}

/// `2 * 20px / 3`.
fn product(text: &str, depth: usize) -> Option<Term> {
    let mut total: Option<Term> = None;
    for (power, factor) in split_operators(text, false) {
        let next = term(factor, depth)?;
        total = Some(match (total, next) {
            (None, next) => next,
            (Some(all), Term::Number(n)) if power > 0.0 => scaled(all, n),
            (Some(all), Term::Number(n)) if n != 0.0 => scaled(all, 1.0 / n),
            (Some(Term::Number(n)), Term::Length(length)) if power > 0.0 => Term::Length(scaled_length(length, n)),
            _ => return None,
        });
    }
    total
}

/// `text` split at each `+` and `-` with room on either side, as a sum writes them, or at each `*`
/// and `/`, outside brackets: each piece with whether it is added or multiplied (1), or taken away
/// or divided by (-1).
fn split_operators(text: &str, sums: bool) -> Vec<(f32, &str)> {
    let bytes = text.as_bytes();
    let (mut pieces, mut depth, mut start, mut sign) = (Vec::new(), 0usize, 0, 1.0);
    for (index, &byte) in bytes.iter().enumerate() {
        match byte {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b'+' | b'-' if sums && depth == 0 => {
                let spaced = |at: Option<usize>| at.and_then(|at| bytes.get(at)).is_some_and(u8::is_ascii_whitespace);
                if spaced(index.checked_sub(1)) && spaced(Some(index + 1)) {
                    pieces.push((sign, &text[start..index]));
                    sign = if byte == b'-' { -1.0 } else { 1.0 };
                    start = index + 1;
                }
            }
            b'*' | b'/' if !sums && depth == 0 => {
                pieces.push((sign, &text[start..index]));
                sign = if byte == b'/' { -1.0 } else { 1.0 };
                start = index + 1;
            }
            _ => {}
        }
    }
    pieces.push((sign, &text[start..]));
    pieces
}

fn scaled(term: Term, factor: f32) -> Term {
    match term {
        Term::Number(n) => Term::Number(n * factor),
        Term::Length(length) => Term::Length(scaled_length(length, factor)),
    }
}

fn scaled_length(length: Dimension, factor: f32) -> Dimension {
    let Dimension::Of { sum, least, most } = length else { return length };
    let times = |bound: Option<Sum>| bound.map(|bound| bound.times(factor));
    // Turned round, the least becomes the most.
    let (least, most) = if factor < 0.0 { (most, least) } else { (least, most) };
    Dimension::Of { sum: sum.times(factor), least: times(least), most: times(most) }
}

/// Two lengths together: `None` when both are bounded, which no one length can say.
fn added(a: Dimension, b: Dimension) -> Option<Dimension> {
    let (Dimension::Of { sum: x, least, most }, Dimension::Of { sum: y, least: other_least, most: other_most }) =
        (a, b)
    else {
        return None;
    };
    if least.or(most).is_some() && other_least.or(other_most).is_some() {
        return None;
    }
    let by = if least.or(most).is_some() { y } else { x };
    let moved = |bound: Option<Sum>| bound.map(|bound| bound.plus(by));
    Some(Dimension::Of { sum: x.plus(y), least: moved(least.or(other_least)), most: moved(most.or(other_most)) })
}

fn as_length(term: Term) -> Option<Dimension> {
    match term {
        Term::Length(length) => Some(length),
        Term::Number(0.0) => Some(Dimension::ZERO),
        Term::Number(_) => None,
    }
}

/// A length that isn't bounded itself.
fn plain(term: Term) -> Option<Sum> {
    match as_length(term)? {
        Dimension::Of { sum, least: None, most: None } => Some(sum),
        _ => None,
    }
}

/// The least or the most (`is_least`: the value is at least each) of `terms`: those measured alike
/// folded by `pick` into one, and one of another measure bounding it.
fn bounded(terms: Vec<Term>, pick: fn(f32, f32) -> f32, is_least: bool) -> Option<Term> {
    if let Some(numbers) =
        terms.iter().map(|term| if let Term::Number(n) = term { Some(*n) } else { None }).collect::<Option<Vec<f32>>>()
    {
        return numbers.into_iter().reduce(pick).map(Term::Number);
    }
    // A share first, so the pixels bound it: `width: min(600px, 100%)` fills its room up to 600.
    let (mut shares, mut lengths) = (Vec::new(), Vec::new());
    for term in terms {
        let sum = plain(term)?;
        if sum.percent != 0.0 || sum.view != 0.0 { shares.push(sum) } else { lengths.push(sum) }
    }
    let fold = |sums: Vec<Sum>| {
        sums.into_iter().reduce(|a, b| {
            // Measured alike, one of them is the more; else the first is near enough.
            let (x, y) = (a.length(Scale::ROOT).of(NOMINAL), b.length(Scale::ROOT).of(NOMINAL));
            if pick(x, y) == x { a } else { b }
        })
    };
    let (sum, bound) = match (fold(shares), fold(lengths)) {
        (Some(share), length) => (share, length),
        (None, Some(length)) => (length, None),
        (None, None) => return None,
    };
    let (least, most) = if is_least { (bound, None) } else { (None, bound) };
    Some(Term::Length(Dimension::Of { sum, least, most }))
}

/// An HTML attribute's `width` or `height`: pixels, or a percentage, whatever is written after
/// them.
pub(crate) fn attribute_dimension(value: &str) -> Option<Dimension> {
    let value = value.trim();
    let end = value.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(value.len());
    let n = number(&value[..end])?;
    Some(if value[end..].starts_with('%') { Dimension::percent(n) } else { Dimension::px(n) })
}

/// A plain number, finite.
pub(crate) fn number(value: &str) -> Option<f32> {
    value.trim().parse::<f32>().ok().filter(|n| n.is_finite())
}

#[cfg(test)]
mod tests;
