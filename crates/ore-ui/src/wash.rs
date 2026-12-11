//! The wash along the top of a stage: a soft band of colour, warm at the left and cool at the
//! right, that fades out downward, as light falling onto the stage from above. It warms what
//! heads the stage and leaves what lies below on the plain dark.
//!
//! Under Reduce Transparency and Increase Contrast the stage stays plain: there, a glow behind
//! words only costs legibility.

use std::f32::consts::FRAC_PI_2;

use rune::{Cx, El, el};

use crate::{Contrast, Scheme, space};

/// How far down the wash reaches before it has faded out.
pub const DEPTH: f32 = 30.0 * space::GRID;

/// The wash for `scheme`'s stage, [`DEPTH`] tall and as wide as where it is placed, or none where
/// the system asks for a plain one. It takes no input, so whatever it lies under still
/// takes presses through it.
pub fn view<S>(scheme: &Scheme, cx: &Cx<S>) -> Option<El> {
    if scheme.contrast == Contrast::Increased || cx.system_reduced_transparency() {
        return None;
    }
    let [left, right] = scheme.wash;
    let band = el().key("wash-band").w_full().h_full().linear_gradient(FRAC_PI_2, [(0.0, left), (1.0, right)]);
    Some(el().key("wash").w_full().h(DEPTH).clip_fade_linear(0.0, 0.0, 0.0, DEPTH).a11y_hidden().child(band))
}

#[cfg(test)]
mod tests;
