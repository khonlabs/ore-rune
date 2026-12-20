//! The room the window leaves the sidebar beside the panes of the tab that shows, each at its
//! least, and how the sidebar shows in it.
//!
//! Docked, the sidebar is as wide as the person left it, or as the room is where that is less. A
//! window with less room than the sidebar's least folds it away, as a Mac's do: then it shows over
//! the content, called up by the pointer at the window's edge or on its toggle, by a click on the
//! toggle, from the menu bar or with its keys, and goes when the pointer leaves it. How the person
//! left it docked stays as it was, for when the window is wide again and for the next launch.
//!
//! The mail is read while the assistant is asked about it, so the sidebar folds away before any
//! pane does, and sooner beside the assistant than without it: before the page narrows below what
//! reads well ([`PAGE_BESIDE`]). Panes without room even then wait in the top bar ([`Fit`]).
//!
//! Panes set apart keep the window's margin round them and a gap between every two; joined, they
//! reach the window's edges, a line between every two ([`PaneStyle`]).

use ore_feature_workspace::{Fit, Shows, Tab};
use ore_ui::PaneStyle;
use rune_kit::shell::PaneState;

use crate::App;

/// The width the page keeps beside the assistant before the sidebar docks too: what it reads well
/// in.
const PAGE_BESIDE: f32 = 480.0;

/// The width the panes of `tab`, meeting as `style` has them, keep before the sidebar docks beside
/// them: each its least, and the page what it reads well in beside the assistant.
fn kept(tab: &Tab, style: PaneStyle) -> f32 {
    let asked = tab.has_open(Shows::Page) && tab.has_open(Shows::Chat);
    Fit::wants(tab, style.gap()) + if asked { PAGE_BESIDE - Shows::Page.least() } else { 0.0 }
}

/// How the sidebar shows in a window of some width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Room {
    /// Docked beside the content, at most this many points wide.
    Docked(f32),
    /// Folded away, and over the content while called up.
    Over,
}

impl Room {
    /// The sidebar's in a window `width` points wide, for a sidebar `least` points wide at least,
    /// beside panes that keep `panes` points and meet as `style` has them.
    fn of(width: f32, least: f32, panes: f32, style: PaneStyle) -> Room {
        let room = width - panes - around(style, 1);
        if room >= least { Room::Docked(room) } else { Room::Over }
    }

    /// The sidebar's in the app's window, `width` points wide.
    pub(crate) fn in_window(s: &App, width: f32) -> Room {
        let style = s.choices.panes;
        Room::of(width, s.sidebar.min_width(), kept(s.workspace.tab(), style), style)
    }

    /// The sidebar's in the window as it was last laid out.
    fn now(s: &App) -> Room {
        Room::in_window(s, s.window_width)
    }
}

/// What the window keeps round panes meeting as `style` has them, of its width, on `sides` sides
/// of them: beside the docked sidebar, only past the last.
fn around(style: PaneStyle, sides: u8) -> f32 {
    style.margin() * f32::from(sides)
}

/// How much of a window `width` points wide the panes get, beside the sidebar where it is docked.
fn for_panes(s: &App, width: f32) -> f32 {
    let style = s.choices.panes;
    match Room::in_window(s, width) {
        Room::Docked(most) if s.sidebar.is_open() => width - docked(&s.sidebar, most).width() - around(style, 1),
        Room::Docked(_) | Room::Over => width - around(style, 2),
    }
}

/// Which panes of the tab that shows a window `width` points wide has room for side by side.
pub(crate) fn fit(s: &App, width: f32) -> Fit {
    Fit::of(s.workspace.tab(), for_panes(s, width), s.choices.panes.gap())
}

/// The docked sidebar as the window shows it: as wide as the person left it, or as `most`.
pub(crate) fn docked(sidebar: &PaneState, most: f32) -> PaneState {
    let mut shown = *sidebar;
    if shown.width() > most {
        shown.set_width(most);
    }
    shown
}

/// Whether the sidebar is docked and open beside the panes of a window `width` points wide.
pub(crate) fn is_beside(s: &App, width: f32) -> bool {
    matches!(Room::in_window(s, width), Room::Docked(_)) && s.sidebar.is_open()
}

/// The folded sidebar as the window shows it: floated ([`floated`]), and as wide as the docked one.
pub(crate) fn floating(s: &App) -> PaneState {
    let mut shown = floated(s.floating_sidebar);
    shown.set_width(s.sidebar.width());
    shown
}

/// `pane` over the content where it was opened: rune-kit's toggle docks the pane it opens, which in
/// a window without room for it would put the panes back under their least widths.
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
