//! Ore's design system, the bottom UI layer every feature builds on. It knows nothing about
//! mail: features turn domain values into the plain strings and flags these widgets take.

#![forbid(unsafe_code)]

pub mod display;
pub mod face;
pub mod format;
pub mod icons;
pub mod keys;
pub mod motion;
pub mod panes;
pub mod prose;
pub mod settings;
pub mod space;
pub mod suggestions;
pub mod surface;
mod theme;
pub mod widgets;

pub use surface::PaneStyle;
pub use theme::{Accent, Contrast, Pages, Scheme, Theme, Tint, rgba, srgb};
