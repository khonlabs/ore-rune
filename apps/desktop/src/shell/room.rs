//! The room the window leaves the sidebar beside the message list and the reader at their least
//! widths, and how the sidebar shows in it.
//!
//! Docked, the sidebar is as wide as the person left it, or as the room is where that is less. A
//! window with less room than the sidebar's least folds it away, as a Mac's do: then it shows over
//! the content, called up by the pointer at the window's edge or on its toggle, by a click on the
//! toggle, from the menu bar or with its keys, and goes when the pointer leaves it. How the person
//! left it docked stays as it was, for when the window is wide again and for the next launch.

use ore_ui::space;
use ore_ui::split::LINE;
use rune_kit::shell::PaneState;

use super::view::{LIST_MIN, READER_MIN};
use crate::App;

/// How the sidebar shows in a window of some width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Room {
    /// Docked beside the content, at most this many points wide.
    Docked(f32),
    /// Folded away, and over the content while called up.
    Over,
}

impl Room {
    /// The sidebar's in a window `width` points wide, for a sidebar `least` points wide at least.
    pub(crate) fn of(width: f32, least: f32) -> Room {
        // Beside it: the list, the line between it and the reader, the reader, and the frame's
        // inset on the window's far side.
        let room = width - LIST_MIN - LINE - READER_MIN - space::FRAME_INSET;
        if room >= least { Room::Docked(room) } else { Room::Over }
    }

    /// The sidebar's in the window as it was last laid out.
    fn now(s: &App) -> Room {
        Room::of(s.window_width, s.sidebar.min_width())
    }
}

/// The docked sidebar as the window shows it: as wide as the person left it, or as `most`.
pub(crate) fn docked(sidebar: &PaneState, most: f32) -> PaneState {
    let mut shown = *sidebar;
    if shown.width() > most {
        shown.set_width(most);
    }
    shown
}

/// The folded sidebar as the window shows it: floated ([`floated`]), and as wide as the docked one.
pub(crate) fn floating(s: &App) -> PaneState {
    let mut shown = floated(s.floating_sidebar);
    shown.set_width(s.sidebar.width());
    shown
}

/// `pane` over the content where it was opened: rune-kit's toggle docks the pane it opens, which in
/// a window without room for it would put the list and the reader back under their least widths.
fn floated(mut pane: PaneState) -> PaneState {
    if pane.is_open() {
        pane.set_open(false);
        pane.peek();
    }
    pane
}

/// Whether the sidebar shows, docked or over the content: the menu bar offers to hide it then.
pub(crate) fn shows(s: &App) -> bool {
    match Room::now(s) {
        Room::Docked(_) => s.sidebar.is_open(),
        Room::Over => s.floating_sidebar.is_peeking(),
    }
}

/// Hides the sidebar where it shows and shows it where it doesn't: docked, as the person leaves it,
/// or over the content.
pub(crate) fn toggle(s: &mut App) {
    match Room::now(s) {
        Room::Docked(_) => s.sidebar.toggle(),
        Room::Over if s.floating_sidebar.is_peeking() => s.floating_sidebar.end_peek(),
        Room::Over => s.floating_sidebar.peek(),
    }
}

/// Shows the sidebar, docked or over the content, for what its head holds.
pub(crate) fn show(s: &mut App) {
    match Room::now(s) {
        Room::Docked(_) => s.sidebar.set_open(true),
        Room::Over => s.floating_sidebar.peek(),
    }
}

/// Settles the folded sidebar between frames: one its toggle opened floats ([`floated`]), and once
/// the window has room to dock the sidebar, none is left showing for the next time it hasn't.
pub(crate) fn settle(s: &mut App) {
    s.floating_sidebar = match Room::now(s) {
        Room::Over => floated(s.floating_sidebar),
        Room::Docked(_) => {
            let mut pane = s.floating_sidebar;
            pane.set_open(false);
            pane.end_peek();
            pane
        }
    };
}

#[cfg(test)]
mod tests;
