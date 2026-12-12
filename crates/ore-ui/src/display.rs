//! The type that leads a page: larger and heavier than the kit's own, and set tighter the larger
//! it is, so a page says what it is about before any of it is read. One [`hero`] at most to a
//! page, a number worth the room; a [`banner`] where a page greets the person; one [`title`] to a
//! pane; [`heading`]s over what a page is made
//! of; an [`eyebrow`] over any of them, saying what kind of thing follows.
//!
//! Each grows with the size the person reads at, as the kit's styles do.

use rune::TextStyle;
use rune_kit::Kit;

const BOLD: f32 = 700.0;
const SEMIBOLD: f32 = 600.0;

/// A style `size` points tall on a line of `line`, its letters `tracking` closer or further apart,
/// at the size `k` is read at.
fn style(k: &Kit, size: f32, line: f32, weight: f32, tracking: f32) -> TextStyle {
    TextStyle::new(k.text_size(size), weight).lh(k.text_size(line)).tracking(tracking)
}

/// The one number a page is about: how much mail waits.
pub fn hero(k: &Kit) -> TextStyle {
    style(k, 72.0, 72.0, BOLD, -2.0)
}

/// What a page opens with, said to the person: a greeting.
pub fn banner(k: &Kit) -> TextStyle {
    style(k, 40.0, 44.0, BOLD, -1.0)
}

/// What a pane shows: the open mailbox's name, a conversation's subject.
pub fn title(k: &Kit) -> TextStyle {
    style(k, 26.0, 32.0, BOLD, -0.5)
}

/// What a part of a page holds.
pub fn heading(k: &Kit) -> TextStyle {
    style(k, 15.0, 20.0, SEMIBOLD, -0.1)
}

/// A figure beside others like it: a count on a tile.
pub fn figure(k: &Kit) -> TextStyle {
    style(k, 22.0, 24.0, SEMIBOLD, -0.4)
}

/// A few words over a title or a figure, in capitals the caller writes: what kind of thing it is.
pub fn eyebrow(k: &Kit) -> TextStyle {
    style(k, 11.0, 16.0, SEMIBOLD, 0.6)
}

#[cfg(test)]
mod tests;
