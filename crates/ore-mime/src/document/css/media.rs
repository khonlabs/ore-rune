//! Media queries (`@media screen and (max-width: 600px)`): in which windows the rules inside one
//! apply.
//!
//! A page is read on a screen, in a window's colour scheme and at its width ([`Window`]), by someone
//! with a mouse and a still, sharp display. A query is read once and asked for each window the page
//! is read for; what it asks that Ore doesn't know is neither true nor false ([`Condition`]), and a
//! query that comes to neither doesn't hold.

use std::rc::Rc;

use ore_core::document::{ColorScheme, Px, Window};

use super::conditions::{self, Condition, Piece, Truth};
use super::split_outside;
use super::values::{Dimension, Scale, WINDOW_HEIGHT, dimension, number};

/// The size `em` is in a query, whatever the page's own text: a browser's.
const EM: Scale = Scale { font: 16.0, window: 0.0 };

/// The longest query list read, in bytes, many times any page's: the widths it names are each asked
/// of every query in it.
const MAX_LENGTH: usize = 2048;

/// A media query list, and those of the `@media` rules it is inside: it holds where they all do.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Media {
    lists: Vec<Rc<[Condition<Feature>]>>,
}

/// What a query asks of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Feature {
    Scheme(ColorScheme),
    /// Its width is at least so wide.
    AtLeast(Px),
    /// It is narrower than that.
    Under(Px),
}

impl Media {
    /// Outside every `@media`: in any window.
    pub const ALL: Self = Self { lists: Vec::new() };

    /// The media query list `list`: an `@media` rule's prelude. An empty one narrows nothing.
    pub fn of(list: &str) -> Self {
        let list = list.to_ascii_lowercase();
        if list.trim().is_empty() {
            return Self::ALL;
        }
        if list.len() > MAX_LENGTH {
            return Self { lists: vec![Rc::from([Condition::Is(Truth::Unknown)])] };
        }
        Self { lists: vec![split_outside(&list, ',').map(query).collect()] }
    }

    /// An `@media` of `self` inside one of `outer`: where both hold.
    pub fn within(self, outer: &Self) -> Self {
        Self { lists: outer.lists.iter().cloned().chain(self.lists).collect() }
    }

    pub fn holds(&self, window: Window) -> bool {
        let holds = |feature: &Feature| match *feature {
            Feature::Scheme(scheme) => window.scheme == scheme,
            Feature::AtLeast(width) => window.width >= width,
            Feature::Under(width) => window.width < width,
        };
        self.lists.iter().all(|list| list.iter().any(|query| query.truth(&holds) == Truth::True))
    }

    /// Whether it holds in no window: the rules inside never apply.
    pub fn never(&self) -> bool {
        let widths = self.widths().into_iter().chain([Px::ZERO]);
        let mut windows =
            widths.flat_map(|width| [ColorScheme::Light, ColorScheme::Dark].map(|scheme| Window { scheme, width }));
        !windows.any(|window| self.holds(window))
    }

    /// The widths a window of `scheme` it holds in may have: from each up to the narrowest that is too
    /// wide, where any is.
    pub fn ranges(&self, scheme: ColorScheme) -> Vec<(Px, Option<Px>)> {
        let mut starts = self.widths();
        starts.push(Px::ZERO);
        starts.sort_unstable();
        starts.dedup();
        let mut ranges: Vec<(Px, Option<Px>)> = Vec::new();
        for (place, &from) in starts.iter().enumerate() {
            if !self.holds(Window { scheme, width: from }) {
                continue;
            }
            let to = starts.get(place + 1).copied();
            match ranges.last_mut() {
                Some(last) if last.1 == Some(from) => last.1 = to,
                _ => ranges.push((from, to)),
            }
        }
        ranges
    }

    /// The widths it tells windows apart at: the narrowest of each that is on the wide side.
    pub fn widths(&self) -> Vec<Px> {
        let mut widths = Vec::new();
        for query in self.lists.iter().flat_map(|list| list.iter()) {
            query.each_feature(&mut |feature| match feature {
                Feature::AtLeast(width) | Feature::Under(width) => widths.push(*width),
                Feature::Scheme(_) => {}
            });
        }
        widths
    }
}

/// One query: `[not | only] <medium> [and <condition>]`, or a condition alone.
fn query(text: &str) -> Condition<Feature> {
    let Some(pieces) = conditions::pieces(text) else { return Condition::Is(Truth::Unknown) };
    match pieces.as_slice() {
        [Piece::Word(modifier @ ("not" | "only")), Piece::Word(medium), rest @ ..] => {
            let query = Condition::All(vec![self::medium(medium), after_medium(rest)]);
            if *modifier == "not" { Condition::Not(Box::new(query)) } else { query }
        }
        [Piece::Word(medium), rest @ ..] if *medium != "not" => {
            Condition::All(vec![self::medium(medium), after_medium(rest)])
        }
        _ => conditions::condition(&pieces, true, &feature, 0),
    }
}

/// Whether the reader is the medium `name`: a screen, which `all` takes in too.
fn medium(name: &str) -> Condition<Feature> {
    Condition::Is(match name {
        "all" | "screen" => Truth::True,
        // Words that can't name one: the query is not one.
        "not" | "only" | "and" | "or" | "layer" => Truth::Unknown,
        _ => Truth::False,
    })
}

/// What follows the medium: nothing, or `and` and a condition without `or`.
fn after_medium(pieces: &[Piece]) -> Condition<Feature> {
    match pieces {
        [] => Condition::Is(Truth::True),
        [Piece::Word("and"), rest @ ..] => conditions::condition(rest, false, &feature, 0),
        _ => Condition::Is(Truth::Unknown),
    }
}

/// A media feature: `prefers-color-scheme: dark`, `max-width: 600px`, `400px <= width <= 700px`, or
/// a name alone, which holds where it is anything but none.
fn feature(text: &str) -> Condition<Feature> {
    if text.contains(['<', '>', '=']) {
        return range(text).unwrap_or(Condition::Is(Truth::Unknown));
    }
    let (name, value) = match text.split_once(':') {
        Some((name, value)) => (name.trim(), Some(value.trim())),
        None => (text.trim(), None),
    };
    let is = |truth: bool| Condition::Is(Truth::of(truth));
    let one_of = |held: &str, others: &[&str]| match value {
        None => is(held != "none"),
        Some(value) if value == held => is(true),
        Some(value) if others.contains(&value) => is(false),
        Some(_) => Condition::Is(Truth::Unknown),
    };
    match name {
        "prefers-color-scheme" => match value {
            None => is(true),
            Some("light") => Condition::Feature(Feature::Scheme(ColorScheme::Light)),
            Some("dark") => Condition::Feature(Feature::Scheme(ColorScheme::Dark)),
            Some(_) => Condition::Is(Truth::Unknown),
        },
        "width" | "device-width" => match value {
            None => is(true),
            Some(value) => width(value).map_or(Condition::Is(Truth::Unknown), exactly),
        },
        "min-width" | "min-device-width" => bound(value, at_least),
        "max-width" | "max-device-width" => bound(value, at_most),
        "min-height" | "min-device-height" => {
            bound(value, |least| Condition::Is(Truth::of(least.get() <= WINDOW_HEIGHT)))
        }
        "max-height" | "max-device-height" => {
            bound(value, |most| Condition::Is(Truth::of(most.get() >= WINDOW_HEIGHT)))
        }
        "orientation" => one_of("landscape", &["portrait"]),
        "hover" | "any-hover" => one_of("hover", &["none"]),
        "pointer" | "any-pointer" => one_of("fine", &["none", "coarse"]),
        "scripting" => one_of("none", &["enabled", "initial-only"]),
        "prefers-reduced-motion" | "prefers-contrast" | "prefers-reduced-transparency" => {
            // Said alone it asks whether the person prefers less of it.
            if value.is_none() { is(false) } else { one_of("no-preference", &["reduce", "more", "less", "custom"]) }
        }
        "forced-colors" | "inverted-colors" => one_of("none", &["active", "inverted"]),
        "display-mode" => one_of("browser", &["standalone", "fullscreen", "minimal-ui"]),
        "color" | "min-color" | "color-gamut" => is(true),
        "monochrome" | "grid" => is(value == Some("0")),
        "min-resolution" | "min-device-pixel-ratio" | "-webkit-min-device-pixel-ratio" => {
            sharpness(value, |n| n <= 2.0)
        }
        "max-resolution" | "max-device-pixel-ratio" | "-webkit-max-device-pixel-ratio" => {
            sharpness(value, |n| n >= 2.0)
        }
        _ => Condition::Is(Truth::Unknown),
    }
}

/// `value`, how many pixels of the display there are to one of the page's, tested by `holds`.
fn sharpness(value: Option<&str>, holds: fn(f32) -> bool) -> Condition<Feature> {
    let ratio = value.and_then(|value| {
        let units = [("dppx", 1.0), ("x", 1.0), ("dpi", 96.0), ("dpcm", 96.0 / 2.54)];
        let unit = units.iter().find_map(|(unit, one)| Some((value.strip_suffix(unit)?, *one)));
        let (written, one) = unit.unwrap_or((value, 1.0));
        Some(number(written)? / one)
    });
    Condition::Is(ratio.map_or(Truth::Unknown, |ratio| Truth::of(holds(ratio))))
}

/// `[length <] width < length` and its like.
fn range(text: &str) -> Option<Condition<Feature>> {
    let mut sides: Vec<&str> = Vec::new();
    let mut signs: Vec<&str> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['<', '>', '=']) {
        let after = &rest[at + 1..];
        let length = if after.starts_with('=') { 2 } else { 1 };
        sides.push(rest[..at].trim());
        signs.push(&rest[at..at + length]);
        rest = &rest[at + length..];
    }
    sides.push(rest.trim());
    let is_width = |side: &str| matches!(side, "width" | "device-width");
    let turned = |sign: &str| match sign {
        "<" => ">",
        "<=" => ">=",
        ">" => "<",
        ">=" => "<=",
        _ => "=",
    };
    match (sides.as_slice(), signs.as_slice()) {
        ([name, value], [sign]) if is_width(name) => compared(sign, width(value)?),
        ([value, name], [sign]) if is_width(name) => compared(turned(sign), width(value)?),
        ([least, name, most], [first, second]) if is_width(name) => {
            Some(Condition::All(vec![compared(turned(first), width(least)?)?, compared(second, width(most)?)?]))
        }
        _ => None,
    }
}

/// Whether the window's width is `sign` `width`.
fn compared(sign: &str, width: Px) -> Option<Condition<Feature>> {
    Some(match sign {
        "<" => Condition::Feature(Feature::Under(width)),
        "<=" => at_most(width),
        ">" => Condition::Not(Box::new(at_most(width))),
        ">=" => at_least(width),
        "=" => exactly(width),
        _ => return None,
    })
}

fn at_least(width: Px) -> Condition<Feature> {
    Condition::Feature(Feature::AtLeast(width))
}

fn at_most(width: Px) -> Condition<Feature> {
    Condition::Feature(Feature::Under(just_over(width)))
}

fn exactly(width: Px) -> Condition<Feature> {
    Condition::All(vec![at_least(width), at_most(width)])
}

/// How much wider the next width is: what a browser lays out by.
const STEP: f32 = 1.0 / 64.0;

/// The narrowest width wider than `width`.
fn just_over(width: Px) -> Px {
    Px::new(width.get() + STEP)
}

/// The widest width narrower than `width`.
pub(crate) fn just_under(width: Px) -> Px {
    Px::new(width.get() - STEP)
}

fn bound(value: Option<&str>, feature: fn(Px) -> Condition<Feature>) -> Condition<Feature> {
    value.and_then(width).map_or(Condition::Is(Truth::Unknown), feature)
}

/// A width a query names. One without its unit isn't one, unless it is zero.
fn width(value: &str) -> Option<Px> {
    dimension(value).filter(|value| *value != Dimension::Auto)?.in_px(EM).map(Px::new)
}

#[cfg(test)]
mod tests;
