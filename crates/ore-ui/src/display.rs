//! The type that leads a page, set calm: every piece at the medium weight, never bold, so a page
//! says what it is about by size and place rather than by weight. One [`hero`] at most to a page,
//! a number worth the room; one [`title`] to a pane; [`heading`]s over what a page is made of; an
//! [`eyebrow`] over any of them, saying what kind of thing follows. The larger, the tighter set.
//!
//! Each grows with the size the person reads at, as the kit's styles do.

use rune::TextStyle;
use rune_kit::Kit;

/// The one weight leading type takes: a step over running text, and no more.
pub const MEDIUM: f32 = 500.0;

/// A style `size` points tall on a line of `line`, its letters `tracking` closer or further apart,
/// at the size `k` is read at.
fn style(k: &Kit, size: f32, line: f32, weight: f32, tracking: f32) -> TextStyle {
    TextStyle::new(k.text_size(size), weight).lh(k.text_size(line)).tracking(tracking)
}

/// The one number a page is about: how much mail waits.
pub fn hero(k: &Kit) -> TextStyle {
    style(k, 72.0, 72.0, MEDIUM, -2.0)
}

/// What a pane shows: the open mailbox's name, a conversation's subject.
pub fn title(k: &Kit) -> TextStyle {
    style(k, 16.0, 24.0, MEDIUM, -0.2)
}

/// What a part of a page holds.
pub fn heading(k: &Kit) -> TextStyle {
    style(k, 15.0, 22.0, MEDIUM, -0.1)
}

/// A figure beside others like it: a count on a tile.
pub fn figure(k: &Kit) -> TextStyle {
    style(k, 22.0, 28.0, MEDIUM, -0.4)
}

/// A few words over a title or a figure, in capitals the caller writes: what kind of thing it is.
pub fn eyebrow(k: &Kit) -> TextStyle {
    style(k, 11.0, 16.0, MEDIUM, 0.6)
}

#[cfg(test)]
mod tests;
