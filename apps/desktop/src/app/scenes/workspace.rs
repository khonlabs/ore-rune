//! The scenes of the window's tabs, and of the panes side by side in one.

use ore_core::fixture;
use ore_feature_workspace::Shows;

use super::super::App;
use super::assistant::claude;
use super::scene_reading;

/// A new tab beside the one the person reads in.
pub(super) fn new_tab(s: &mut App) {
    scene_reading(s, fixture::WORK_INBOX);
    s.new_tab();
}

/// Everything at once: the list, the conversation, the assistant and the calendar, on a wide screen.
pub(super) fn side_by_side(s: &mut App) {
    claude(s);
    scene_reading(s, fixture::WORK_INBOX);
    s.open_pane(Shows::Chat);
    s.open_pane(Shows::Calendar);
}

/// …the list and the calendar put away, a pill each in the top bar.
pub(super) fn minimized(s: &mut App) {
    side_by_side(s);
    for shows in [Shows::List, Shows::Calendar] {
        if let Some(pane) = s.workspace.tab().pane_showing(shows) {
            s.workspace.minimize(pane);
        }
    }
}
