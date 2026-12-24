//! Sizes one after another, as a table's columns and rows are and a grid's, and where a box stands
//! in more room than it takes.

use std::ops::Range;

use ore_core::document::Cross;

/// Where each of `sizes` starts, the first at `from`, with `gap` between them.
pub(crate) fn starts(from: f32, sizes: &[f32], gap: f32) -> Vec<f32> {
    let mut next = from;
    sizes
        .iter()
        .map(|size| {
            let start = next;
            next += size + gap;
            start
        })
        .collect()
}

/// How far the `sizes` in `range` reach, with `gap` between them.
pub(crate) fn span(sizes: &[f32], range: Range<usize>, gap: f32) -> f32 {
    let count = range.len();
    sizes[range].iter().sum::<f32>() + gap * count.saturating_sub(1) as f32
}

/// How much of the room `left` over is before a box: what its margins there and past it take, those
/// that are `auto`, or else as `cross` has it stand.
pub(crate) fn before(left: f32, auto: [bool; 2], cross: Cross) -> f32 {
    match (auto, cross) {
        ([true, true], _) | ([false, false], Cross::Center) => left / 2.0,
        ([true, false], _) | ([false, false], Cross::End) => left,
        _ => 0.0,
    }
}
