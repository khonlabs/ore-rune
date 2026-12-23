//! Blends of colour as a page writes them: `linear-gradient()`, `radial-gradient()`,
//! `conic-gradient()`, and those that repeat.

use ore_core::document::{Blend, BlendShape, Color, ColorScheme, Length, Stop};

use super::super::super::values::{dimension, number};
use super::super::super::{Ink, Scale, split_outside, words};
use super::super::Dimension;
use super::position;

/// The most colours of one blend kept.
const MOST_STOPS: usize = 64;

/// A blend as declared: its colours wait for the element's own and the window's.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BlendValue {
    shape: BlendShape,
    stops: Vec<StopValue>,
    repeats: bool,
}

/// One colour of a blend, or, with no colour, where those beside it meet halfway.
#[derive(Clone, Copy, Debug, PartialEq)]
struct StopValue {
    ink: Option<Ink>,
    at: Option<Length>,
}

impl BlendValue {
    /// The blend the function `name` makes of `arguments`.
    pub fn parse(name: &str, arguments: &str) -> Option<Self> {
        let (name, legacy) = match name.strip_prefix("-webkit-") {
            Some(name) => (name, true),
            None => (name, false),
        };
        let (name, repeats) = match name.strip_prefix("repeating-") {
            Some(name) => (name, true),
            None => (name, false),
        };
        let lower = arguments.to_ascii_lowercase();
        let mut parts: Vec<&str> = split_outside(&lower, ',').map(str::trim).collect();
        // The colours it blends in: every reader blends as it can.
        let first = parts.first().copied().unwrap_or_default();
        let first = first.split_once("in ").filter(|(_, space)| space.starts_with(char::is_alphabetic));
        let first = first.map_or(parts.first().copied().unwrap_or_default(), |(before, _)| before.trim());
        let around = name == "conic-gradient";
        let shape = match name {
            "linear-gradient" => along(first, legacy),
            "radial-gradient" => out(first),
            "conic-gradient" => self::around(first),
            _ => return None,
        };
        let shape = match shape {
            Some(shape) => {
                parts.remove(0);
                shape
            }
            None => match name {
                "linear-gradient" => BlendShape::Along(1800),
                "radial-gradient" => BlendShape::Out { from: [Length::percent(50.0); 2], circle: false },
                _ => BlendShape::Around { from: [Length::percent(50.0); 2], angle: 0 },
            },
        };
        let mut stops = Vec::new();
        for part in parts.into_iter().take(MOST_STOPS) {
            stop(part, around, &mut stops)?;
        }
        let colours = stops.iter().filter(|stop| stop.ink.is_some()).count();
        (colours >= 2).then_some(Self { shape, stops, repeats })
    }

    /// The colour it starts in, which stands for all of it where only one can be drawn.
    pub fn first(&self) -> Option<Ink> {
        self.stops.first()?.ink
    }

    /// The blend it comes to in `scheme`, on an element whose text is `text`.
    pub fn blend(&self, scheme: ColorScheme, text: Option<Color>) -> Blend {
        let colour = |ink: Ink| ink.used(scheme, text).unwrap_or(Color::BLACK);
        let mut stops: Vec<Stop> = Vec::with_capacity(self.stops.len());
        for (place, stop) in self.stops.iter().enumerate() {
            let color = stop.ink.map(colour).or_else(|| {
                let before = stops.last()?.color;
                let after = self.stops.get(place + 1)?.ink.map(colour)?;
                Some(halfway(before, after))
            });
            stops.extend(color.map(|color| Stop { color, at: stop.at }));
        }
        Blend { shape: self.shape, stops, repeats: self.repeats }
    }
}

fn halfway(a: Color, b: Color) -> Color {
    let mid = |a: u8, b: u8| a.midpoint(b);
    Color::rgba(mid(a.r, b.r), mid(a.g, b.g), mid(a.b, b.b), mid(a.a, b.a))
}

/// Adds the colour `part` writes, with the place or two it stands at, or a bare place between two
/// colours.
fn stop(part: &str, around: bool, stops: &mut Vec<StopValue>) -> Option<()> {
    let place = |word: &str| {
        if around && let Some(tenths) = angle(word) {
            return Some(Length::percent(tenths / 36.0));
        }
        dimension(word).filter(|at| at.is_length())?.length(Scale::ROOT)
    };
    let (mut ink, mut places) = (None, Vec::new());
    for word in words(part) {
        match Ink::parse(word) {
            Some(colour) if ink.is_none() => ink = Some(colour),
            _ => places.push(place(word)?),
        }
    }
    match (ink, places.as_slice()) {
        (Some(_), []) => stops.push(StopValue { ink, at: None }),
        (Some(_), places @ ([_] | [_, _])) => stops.extend(places.iter().map(|at| StopValue { ink, at: Some(*at) })),
        (None, &[at]) if !stops.is_empty() => stops.push(StopValue { ink, at: Some(at) }),
        _ => return None,
    }
    Some(())
}

/// The way a linear blend runs: `45deg`, `to right`, `to bottom left`. WebKit's first form names
/// the side it runs from, and turns its angles the other way from the right.
fn along(value: &str, legacy: bool) -> Option<BlendShape> {
    if let Some(tenths) = angle(value) {
        let tenths = if legacy { 900.0 - tenths } else { tenths };
        return Some(BlendShape::Along(tenths.rem_euclid(3600.0).round() as i16));
    }
    let sides = words(if legacy { value } else { value.strip_prefix("to ")? });
    if sides.is_empty() || !sides.iter().all(|side| matches!(*side, "top" | "right" | "bottom" | "left")) {
        return None;
    }
    let to = |side: &str| sides.contains(&if legacy { opposite(side) } else { side });
    let (across, down) = (to("right") || to("left"), to("top") || to("bottom"));
    Some(match (across, down) {
        (true, true) => BlendShape::Corner { right: to("right"), below: to("bottom") },
        (true, false) => BlendShape::Along(if to("right") { 900 } else { 2700 }),
        _ => BlendShape::Along(if to("top") { 0 } else { 1800 }),
    })
}

fn opposite(side: &str) -> &str {
    match side {
        "top" => "bottom",
        "bottom" => "top",
        "left" => "right",
        "right" => "left",
        other => other,
    }
}

/// Where a radial blend runs out from, and whether in a circle: `circle at 30% top`.
fn out(value: &str) -> Option<BlendShape> {
    let (shape, at) = place(value);
    let words = words(shape);
    let size = |word: &&str| {
        matches!(*word, "circle" | "ellipse" | "closest-side" | "closest-corner" | "farthest-side" | "farthest-corner")
            || dimension(word).is_some_and(|size| size.is_length())
    };
    if !words.iter().all(size) || (words.is_empty() && at.is_none()) {
        return None;
    }
    let lengths = words.iter().filter(|word| dimension(word).is_some()).count();
    let circle = words.contains(&"circle") || lengths == 1;
    Some(BlendShape::Out { from: at.unwrap_or([Length::percent(50.0); 2]), circle })
}

/// Where a conic blend turns around, and from which angle: `from 90deg at 50% 50%`.
fn around(value: &str) -> Option<BlendShape> {
    let (from, at) = place(value);
    let angle = match from.strip_prefix("from ") {
        Some(from) => angle(from.trim())?,
        None if from.is_empty() && at.is_some() => 0.0,
        None => return None,
    };
    let angle = angle.rem_euclid(3600.0).round() as i16;
    Some(BlendShape::Around { from: at.unwrap_or([Length::percent(50.0); 2]), angle })
}

/// What comes before `at`, and the place after it.
fn place(value: &str) -> (&str, Option<[Length; 2]>) {
    let (before, at) = match value.split_once("at ") {
        Some((before, at)) if before.is_empty() || before.ends_with(' ') => (before.trim(), at),
        _ => return (value.trim(), None),
    };
    let at = position(&words(at));
    (before, at.map(|at| at.map(|at: Dimension| at.length(Scale::ROOT).unwrap_or_default())))
}

/// An angle, in tenths of a degree.
fn angle(value: &str) -> Option<f32> {
    let units = [("deg", 10.0), ("grad", 9.0), ("rad", 1800.0 / std::f32::consts::PI), ("turn", 3600.0)];
    units.iter().find_map(|(unit, tenths)| Some(number(value.strip_suffix(unit)?)? * tenths))
}
