//! The 8 pt grid. Every spacing, padding and layout size in Ore is one of these (or a multiple of
//! [`GRID`]); 4 pt is the half step, only for tight spots such as an icon beside its label or
//! two stacked lines of text.

pub const GRID: f32 = 8.0;

/// Half step: icon to label, stacked text lines.
pub const XS: f32 = 4.0;
pub const SM: f32 = 8.0;
pub const MD: f32 = 16.0;
pub const LG: f32 = 24.0;
pub const XL: f32 = 32.0;

/// The inset between a framed pane and the window edge.
pub const FRAME_INSET: f32 = SM;

#[cfg(test)]
mod tests;
