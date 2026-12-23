//! How two lists of what a page shows differ.

use crate::shown::{Kind, Shown, Thing};

/// What stands elsewhere in `got` than in `expected` by more than `tolerance`, is missing from it or
/// is there besides, down the page, each said in a line.
pub fn differences(expected: &Shown, got: &Shown, tolerance: f32) -> Vec<String> {
    let mut said = Vec::new();
    if furthest(&expected.size, &got.size) > tolerance {
        let ([width, height], [got_width, got_height]) = (expected.size, got.size);
        said.push(format!("page {width} by {height}, got {got_width} by {got_height}"));
    }

    // Each thing is paired with the nearest of its kind left: first those in their places, so one
    // out of its own never takes another's.
    let mut left: Vec<&Thing> = got.things.iter().collect();
    let mut out: Vec<&Thing> = Vec::new();
    for thing in &expected.things {
        match nearest(thing, &left).filter(|&(_, distance)| distance <= tolerance) {
            Some((at, _)) => drop(left.remove(at)),
            None => out.push(thing),
        }
    }
    let mut lines: Vec<(f32, String)> = Vec::new();
    for thing in out {
        let line = match nearest(thing, &left) {
            Some((at, _)) => {
                let moved = left.remove(at);
                let [left, top, width, last] = moved.place.map(|length| (length * 100.0).round() / 100.0);
                format!("{thing}, got {left} {top} {width} {last}")
            }
            None => format!("{thing}, missing"),
        };
        lines.push((thing.place[1], line));
    }
    lines.extend(left.into_iter().map(|thing| (thing.place[1], format!("{thing}, not in a browser"))));
    lines.sort_by(|(a, _), (b, _)| a.total_cmp(b));
    said.extend(lines.into_iter().map(|(_, line)| line));
    said
}

/// Which of `things` is of `thing`'s kind, with its words, and nearest it, and how far off it is.
fn nearest(thing: &Thing, things: &[&Thing]) -> Option<(usize, f32)> {
    things
        .iter()
        .enumerate()
        .filter(|(_, other)| is_alike(&thing.kind, &other.kind))
        .map(|(at, other)| (at, furthest(&thing.place, &other.place)))
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
}

/// Whether two are the same thing: words are, however the spaces between them are kept.
fn is_alike(a: &Kind, b: &Kind) -> bool {
    let letters = |words: &str| words.chars().filter(|letter| !letter.is_whitespace()).collect::<String>();
    match (a, b) {
        (Kind::Text(a), Kind::Text(b)) => letters(a) == letters(b),
        _ => a == b,
    }
}

/// The most any of `a` and the one of `b` in its place are apart.
fn furthest(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}
