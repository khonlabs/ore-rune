//! The scenes of the window's tabs, and of the panes side by side in one.

use ore_core::fixture;
use ore_feature_settings::{Choice, Spot};
use ore_feature_workspace::Shows;
use ore_ui::PaneStyle;
use rune::PointerPress;

use super::super::App;
use super::assistant::claude;
use super::{scene_open_first, scene_reading};

/// A new tab beside the one the person reads in.
pub(super) fn new_tab(s: &mut App) {
    scene_reading(s, fixture::WORK_INBOX);
    s.new_tab();
}

/// …the tabs' context menu open, over the strip.
pub(super) fn tabs_menu(s: &mut App) {
    new_tab(s);
    s.workspace.open_menu(PointerPress { x: 640.0, y: 26.0 });
}

/// Settings, opened from the tabs' menu at the switch that turns them off.
pub(super) fn settings_tabs(s: &mut App) {
    new_tab(s);
    s.settings.open_at(Spot::WindowTabs);
}

/// The window without tabs, the calendar beside the mail.
pub(super) fn without_tabs(s: &mut App) {
    new_tab(s);
    s.make_choice(Choice::WindowTabs(false));
    s.open_pane(Shows::Calendar);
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

/// The mail read with its panes joined: the sidebar, the top bar and the panes one surface, a line
/// where two meet.
pub(super) fn joined(s: &mut App) {
    s.make_choice(Choice::Panes(PaneStyle::Joined));
    scene_open_first(s);
}

/// …Settings open over them, the lines between the panes under it.
pub(super) fn settings_joined(s: &mut App) {
    joined(s);
    s.settings.open();
}

/// …everything at once, joined.
pub(super) fn side_by_side_joined(s: &mut App) {
    s.make_choice(Choice::Panes(PaneStyle::Joined));
    side_by_side(s);
}
