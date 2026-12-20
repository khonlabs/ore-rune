//! The scenes of the message list as the person chose to see it.

use ore_core::density::Density;
use ore_feature_settings::Choice;

use super::super::App;
use super::scene_open_first;

/// The list compact, a line to a message: more of it at a glance, none open.
pub(super) fn compact(s: &mut App) {
    s.make_choice(Choice::ListDensity(Density::Compact));
}

/// …beside the first message open.
pub(super) fn compact_reading(s: &mut App) {
    compact(s);
    scene_open_first(s);
}
