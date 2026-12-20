//! How far a page is zoomed in its pane: at the person's text scale, shrunk to fit a pane
//! narrower than the page, as far as it can still be read.

/// The least a page is shrunk to fit a narrow pane, as a share of the person's text scale:
/// smaller, its words would be too small to read, so it scrolls across instead.
pub const LEAST_FIT: f32 = 0.75;

/// The zoom to show a page at, in a pane `pane_width` points wide, at the person's `text_scale`,
/// when as narrow as it can be the page is `needed_width` CSS pixels across
/// ([`PageEvent::Measured`](crate::PageEvent::Measured)): the scale, shrunk as far as the page
/// needs to fit and no further than [`LEAST_FIT`] of it. A page not yet measured is at the scale.
pub fn zoom(pane_width: f32, needed_width: f32, text_scale: f32) -> f32 {
    let scale = if text_scale.is_finite() && text_scale > 0.0 { text_scale } else { 1.0 };
    if !(needed_width.is_finite() && needed_width > 0.0 && pane_width.is_finite()) {
        return scale;
    }
    scale * (pane_width.max(0.0) / (needed_width * scale)).clamp(LEAST_FIT, 1.0)
}

#[cfg(test)]
mod tests;
