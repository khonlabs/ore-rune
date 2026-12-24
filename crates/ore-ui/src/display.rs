//! The type that leads a pane, set calm: at the medium weight, never bold, so a pane says what it
//! shows by size and place rather than by weight. One [`title`] to a pane.
//!
//! It grows with the size the person reads at, as the kit's styles do.

use rune::TextStyle;
use rune_kit::Kit;

/// The weight leading type takes: a step over running text, and no more.
pub const MEDIUM: f32 = 500.0;

/// What a pane shows: a conversation's subject.
pub fn title(k: &Kit) -> TextStyle {
    TextStyle::new(k.text_size(16.0), MEDIUM).lh(k.text_size(24.0)).tracking(-0.2)
}

#[cfg(test)]
mod tests;
