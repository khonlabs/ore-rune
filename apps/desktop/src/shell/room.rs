//! How the window's room is shared out past the rail: whether the queue stands beside the stage
//! and the profile over the queue, how the sidebar shows, and the room left for the assistant's
//! panel.
//!
//! A message is read on the stage with who it is with and the list, as a queue, beside it. A
//! window without room for both at their least keeps the stage and folds the queue away
//! ([`has_aside`]): the way back to the board stays in the toolbar. One too short for who the
//! message is with over the queue keeps the queue ([`has_profile`]).
//!
//! The mail's sidebar is never docked. The dock on the rail goes about the mail, and the sidebar,
//! where every account's own mailboxes are, lies over the page while it is called up: from the
//! dock's Mailboxes place, by the pointer at the page's edge, from the menu bar or with its keys.
//! It goes when the pointer leaves it.
//!
//! The calendar's sidebar docks beside its page, as wide as the person left it, or as the room is
//! where that is less. A window with less room than the sidebar's least folds it away, as a Mac's
//! do: then it too shows over the page while called up. How the person left it docked stays as it
//! was, for when the window is wide again and for the next launch.
//!
//! The assistant's panel, while open, docks on the far side of the mail. A window without room
//! for it beside the stage and the queue at their least shows it over them instead ([`Beside`]).

use ore_feature_assistant as assistant;
use ore_ui::space;
use ore_ui::surface::LINE;
use rune_kit::shell::PaneState;

use super::rail;
use super::view::{LIST_MIN, STAGE_MIN};
use crate::App;
use crate::app::{Half, Mail};

/// What the assistant's panel takes of the window's width, docked: itself, and the line between
/// it and the mail.
const PANEL: f32 = assistant::WIDTH + LINE;

/// The least the mail's page keeps of the window's width beside the assistant's docked panel:
/// the stage and the queue beside it at theirs.
const PAGE_MIN: f32 = STAGE_MIN + LIST_MIN;

/// The least the calendar's page keeps beside its docked sidebar: a week's seven days, the hours
/// beside them.
const CALENDAR_MIN: f32 = 81.0 * space::GRID;

/// The narrowest window with the queue beside the stage: the rail, the page holding both at
/// their least, and the frame's inset on either side of it. A message is read at its narrowest
/// here; a narrower window gives the stage the whole page.
pub(crate) const ASIDE_FROM: f32 = rail::WIDTH + PAGE_MIN + 2.0 * space::FRAME_INSET;

/// Whether a window `width` points wide has room for the queue beside the stage.
pub(crate) fn has_aside(width: f32) -> bool {
    width >= ASIDE_FROM
}

/// The window is too short below this, in points, for who the message is with over the queue:
/// the queue keeps the room.
const PROFILE_FROM: f32 = 80.0 * space::GRID;

/// Whether a window `height` points tall has room for the profile over the queue.
pub(crate) fn has_profile(height: f32) -> bool {
    height >= PROFILE_FROM
}

/// How the assistant's panel shows in a window of some width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Beside {
    /// Not at all: closed, or the window shows no mail to ask about.
    Hidden,
    /// Docked on the far side of the mail.
    Docked,
    /// Over the mail: the window has no room for it beside the stage and the list.
    Over,
}

impl Beside {
    /// The panel's in a window `width` points wide.
    pub(crate) fn of(s: &App, width: f32) -> Beside {
        if s.half != Half::Mail || s.mail != Mail::Open || !s.assistant_panel.is_open() {
            return Beside::Hidden;
        }
        // What the window has past the narrowest the stage and the queue stand side by side in.
        if width - ASIDE_FROM >= PANEL { Beside::Docked } else { Beside::Over }
    }
}

/// How the sidebar shows in a window of some width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Room {
    /// Docked beside the page, at most this many points wide.
    Docked(f32),
    /// Folded away, and over the page while called up.
    Over,
}

impl Room {
    /// The sidebar's while the window shows `half`, `width` points wide, for a sidebar `least`
    /// points wide at least: the calendar's docks where the page keeps its least beside it, the
    /// mail's never does.
    pub(crate) fn of(half: Half, width: f32, least: f32) -> Room {
        // What the window has left once the rail, the calendar's page at its least and the
        // frame's inset on the window's far side have theirs.
        let room = width - rail::WIDTH - CALENDAR_MIN - space::FRAME_INSET;
        match half {
            Half::Calendar if room >= least => Room::Docked(room),
            Half::Calendar | Half::Mail => Room::Over,
        }
    }

    /// The sidebar's in the window as it was last laid out.
    fn now(s: &App) -> Room {
        Room::of(s.half, s.window_width, s.sidebar.min_width())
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

/// `pane` over the page where it was opened: rune-kit's toggle docks the pane it opens, which
/// would take from the page the room the sidebar is folded away to leave it.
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
