//! The room the window leaves the sidebar beside the message list and the stage at their least
//! widths, and how the sidebar shows in it.
//!
//! Docked, the sidebar is as wide as the person left it, or as the room is where that is less. A
//! window with less room than the sidebar's least folds it away, as a Mac's do: then it shows over
//! the content, called up by the pointer at the window's edge or on its toggle, by a click on the
//! toggle, from the menu bar or with its keys, and goes when the pointer leaves it. How the person
//! left it docked stays as it was, for when the window is wide again and for the next launch.
//!
//! The assistant's panel, while open, docks on the far side of the stage and takes its width
//! from that room first. The mail is read while it is asked about, so the sidebar folds away
//! sooner beside the panel than without it: before the stage narrows below what reads well
//! ([`STAGE_BESIDE`]). A window without room for the panel beside the list and the stage at
//! their least shows it over the stage instead ([`Beside`]).

use ore_feature_assistant as assistant;
use ore_ui::space;
use ore_ui::surface::{self, LINE};
use rune_kit::shell::PaneState;

use super::view::{LIST_MIN, STAGE_MIN};
use crate::App;
use crate::app::{Half, Mail};

/// What the assistant's panel takes of the window's width, docked: itself, and the line between
/// it and the reader.
const PANEL: f32 = assistant::WIDTH + LINE;

/// The width the stage keeps beside the docked panel before the sidebar docks too: what the
/// reader reads well in, and what the well it lies in keeps of the page.
const STAGE_BESIDE: f32 = 480.0 + surface::WELL_INSET;

/// How the assistant's panel shows in a window of some width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Beside {
    /// Not at all: closed, or the window shows no mail to ask about.
    Hidden,
    /// Docked on the far side of the reader.
    Docked,
    /// Over the reader: the window has no room for it beside the list and the reader.
    Over,
}

impl Beside {
    /// The panel's in a window `width` points wide.
    pub(crate) fn of(s: &App, width: f32) -> Beside {
        if s.half != Half::Mail || s.mail != Mail::Open || !s.assistant_panel.is_open() {
            return Beside::Hidden;
        }
        // So narrow a window has folded the sidebar away, and the frame's inset is on its near
        // side too.
        if content_room(width) - space::FRAME_INSET >= PANEL { Beside::Docked } else { Beside::Over }
    }

    /// How much of the window's width it takes from the sidebar's room: docked, its own and what
    /// the reader keeps over its least beside it.
    fn takes(self) -> f32 {
        match self {
            Beside::Docked => PANEL + (STAGE_BESIDE - STAGE_MIN),
            Beside::Hidden | Beside::Over => 0.0,
        }
    }
}

/// What a window `width` points wide has left once the list, the stage beside it and the frame's
/// inset on the window's far side have their least.
fn content_room(width: f32) -> f32 {
    width - LIST_MIN - STAGE_MIN - space::FRAME_INSET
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
    /// the assistant's panel showing as `beside` says.
    pub(crate) fn of(width: f32, least: f32, beside: Beside) -> Room {
        let room = content_room(width) - beside.takes();
        if room >= least { Room::Docked(room) } else { Room::Over }
    }

    /// The sidebar's in the window as it was last laid out.
    fn now(s: &App) -> Room {
        Room::of(s.window_width, s.sidebar.min_width(), Beside::of(s, s.window_width))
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
