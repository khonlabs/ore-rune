//! One message's page as its sender laid it out, as a state machine: made safe on a worker for
//! how it is read, opened in a web view once its host is in the window, shown once laid out. The
//! reader draws the page until then, and again for good once no web view can show it.
//!
//! [`step`] takes what happened and gives back what the caller does about it ([`Effect`]); the
//! caller opens the page itself, from [`State::page_to_open`], and says how that went.

use ore_core::document::{ColorScheme, Href, ImageSource};
use ore_webview::{Error, Look, Page, PageEvent, zoom};

/// How a page is read: how Ore shows what it leaves to it, and whether its pictures on the web
/// load. Read otherwise, it is made again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reading {
    pub look: Look,
    pub remote: bool,
}

/// Where the reader placed a page, and how large the person reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Room {
    /// Its left, top, width and height in the window, in points.
    pub frame: [f32; 4],
    /// The person's text scale: 1 at its actual size.
    pub scale: f32,
}

impl Room {
    /// The zoom a page `needed_width` across is shown at here, that width `0` before it is
    /// measured.
    fn zoom(self, needed_width: f32) -> f32 {
        zoom(self.frame[2], needed_width, self.scale)
    }
}

/// How large a page measured, in CSS pixels at a zoom of one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Size {
    pub needed_width: f32,
    pub height: f32,
}

/// A page opened in a web view `V`, the `number`th opened, with the pictures it names.
#[derive(Debug)]
pub(crate) struct Opened<V> {
    pub view: V,
    pub number: u64,
    pub sources: Vec<ImageSource>,
    /// The zoom it is laid out at.
    pub zoom: f32,
}

#[derive(Debug)]
pub(crate) enum State<V> {
    /// Being made safe on a worker, to be read so.
    Preparing { reading: Reading },
    /// Made safe, waiting for its host to be in the window, where the reader places it.
    Ready { reading: Reading, page: Page, sources: Vec<ImageSource> },
    /// Opened, loading: the reader still draws the page.
    Loading { reading: Reading, opened: Opened<V> },
    /// Laid out, `size` large: shown.
    Shown { reading: Reading, opened: Opened<V>, size: Size },
    /// No web view shows it: the reader draws it.
    Unavailable,
}

/// What happened to a page.
pub(crate) enum Event<V> {
    /// The reader shows it, read so.
    Wanted(Reading),
    /// A worker made it safe for `reading`, naming `sources`.
    Prepared { reading: Reading, page: Page, sources: Vec<ImageSource> },
    /// It opened in a web view as the `number`th, or couldn't.
    Opened { number: u64, view: Result<V, Error> },
    /// The `number`th web view said so.
    Said { number: u64, event: PageEvent },
    /// The reader placed it elsewhere, or the person reads at another scale.
    Moved,
    /// No worker could make it safe.
    Unprepared,
}

/// What the caller does about a step.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Effect {
    /// Make the page safe on a worker, for `0`.
    Prepare(Reading),
    /// Lay the open page out at this zoom.
    Zoom(f32),
    /// The reader shows the page otherwise now.
    Redraw,
    /// The page couldn't open: tell the person why.
    Failed(Error),
    /// The person followed a link in it, read in a window of the `window` colour scheme.
    Follow { href: Href, window: ColorScheme },
    /// The person asked for a menu at this point of the window, over `picture` if on one.
    Menu { x: f32, y: f32, picture: Option<ImageSource> },
}

/// What the reader shows of a page in a state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Shows {
    /// Its drawing.
    Drawing,
    /// Its drawing, over its host, which it places.
    Loading,
    /// The page, `height` points tall.
    Page { height: f32 },
}

impl<V> State<V> {
    /// A page the reader shows read so: made safe first.
    pub fn new(reading: Reading) -> (Self, Vec<Effect>) {
        (Self::Preparing { reading }, vec![Effect::Prepare(reading)])
    }

    /// The page to open, once its host is in the window.
    pub fn page_to_open(&self) -> Option<&Page> {
        match self {
            Self::Ready { page, .. } => Some(page),
            _ => None,
        }
    }

    /// The page open, and what it names.
    pub fn opened(&self) -> Option<&Opened<V>> {
        match self {
            Self::Loading { opened, .. } | Self::Shown { opened, .. } => Some(opened),
            _ => None,
        }
    }

    /// What the reader shows of it.
    pub fn shows(&self) -> Shows {
        match self {
            Self::Preparing { .. } | Self::Unavailable => Shows::Drawing,
            Self::Ready { .. } | Self::Loading { .. } => Shows::Loading,
            Self::Shown { opened, size, .. } => Shows::Page { height: size.height * opened.zoom },
        }
    }

    /// How it is read, while it is.
    pub fn reading(&self) -> Option<Reading> {
        match self {
            Self::Preparing { reading }
            | Self::Ready { reading, .. }
            | Self::Loading { reading, .. }
            | Self::Shown { reading, .. } => Some(*reading),
            Self::Unavailable => None,
        }
    }
}

/// Moves `state` on by `event`, the page placed in `room`: what the caller does about it.
pub(crate) fn step<V>(state: &mut State<V>, room: Room, event: Event<V>) -> Vec<Effect> {
    match event {
        Event::Wanted(reading) => wanted(state, reading),
        Event::Prepared { reading, page, sources } => {
            if !matches!(state, State::Preparing { reading: wanted } if *wanted == reading) {
                return Vec::new();
            }
            *state = State::Ready { reading, page, sources };
            vec![Effect::Redraw]
        }
        Event::Opened { number, view } => opened(state, room, number, view),
        Event::Said { number, event } => said(state, room, number, event),
        Event::Moved => moved(state, room),
        Event::Unprepared => {
            let shown = state.shows() != Shows::Drawing;
            *state = State::Unavailable;
            if shown { vec![Effect::Redraw] } else { Vec::new() }
        }
    }
}

/// The reader shows the page read as `reading`: made again when it was read otherwise.
fn wanted<V>(state: &mut State<V>, reading: Reading) -> Vec<Effect> {
    let Some(was) = state.reading() else { return Vec::new() };
    if was == reading {
        return Vec::new();
    }
    let shown = state.shows() != Shows::Drawing;
    *state = State::Preparing { reading };
    let mut effects = vec![Effect::Prepare(reading)];
    if shown {
        effects.push(Effect::Redraw);
    }
    effects
}

/// The page ready to open opened as the `number`th, `view`, or couldn't.
fn opened<V>(state: &mut State<V>, room: Room, number: u64, view: Result<V, Error>) -> Vec<Effect> {
    let State::Ready { reading, .. } = state else { return Vec::new() };
    let reading = *reading;
    let State::Ready { sources, .. } = std::mem::replace(state, State::Unavailable) else { return Vec::new() };
    match view {
        Ok(view) => {
            let zoom = room.zoom(0.0);
            *state = State::Loading { reading, opened: Opened { view, number, sources, zoom } };
            vec![Effect::Zoom(zoom)]
        }
        Err(why) => vec![Effect::Failed(why), Effect::Redraw],
    }
}

/// The `number`th web view said `event`: what the page open says, and nothing of one let go.
fn said<V>(state: &mut State<V>, room: Room, number: u64, event: PageEvent) -> Vec<Effect> {
    let (Some(opened), Some(reading)) = (state.opened().filter(|opened| opened.number == number), state.reading())
    else {
        return Vec::new();
    };
    match event {
        PageEvent::Measured { needed_width, height } => measured(state, room, Size { needed_width, height }),
        // Read in the scheme the window reads its document in, which reads its links alike.
        PageEvent::Link(href) => vec![Effect::Follow { href, window: reading.look.scheme }],
        PageEvent::Menu { x, y, picture, .. } => {
            let [left, top, ..] = room.frame;
            let picture = picture.and_then(|id| opened.sources.get(id.index())).cloned();
            vec![Effect::Menu { x: left + x * opened.zoom, y: top + y * opened.zoom, picture }]
        }
        PageEvent::Gone => {
            *state = State::Unavailable;
            vec![Effect::Redraw]
        }
    }
}

/// The page open measured `size`: shown, at the zoom that fits it.
fn measured<V>(state: &mut State<V>, room: Room, size: Size) -> Vec<Effect> {
    let before = state.shows();
    let (reading, opened) = match std::mem::replace(state, State::Unavailable) {
        State::Loading { reading, opened } | State::Shown { reading, opened, .. } => (reading, opened),
        other => {
            *state = other;
            return Vec::new();
        }
    };
    let zoom = room.zoom(size.needed_width);
    let mut effects = Vec::new();
    if zoom != opened.zoom {
        effects.push(Effect::Zoom(zoom));
    }
    *state = State::Shown { reading, opened: Opened { zoom, ..opened }, size };
    if state.shows() != before {
        effects.push(Effect::Redraw);
    }
    effects
}

/// The page was placed in another `room`: laid out at the zoom that fits it there.
fn moved<V>(state: &mut State<V>, room: Room) -> Vec<Effect> {
    let before = state.shows();
    let (opened, needed_width) = match state {
        State::Loading { opened, .. } => (opened, 0.0),
        State::Shown { opened, size, .. } => (opened, size.needed_width),
        _ => return Vec::new(),
    };
    let zoom = room.zoom(needed_width);
    if zoom == opened.zoom {
        return Vec::new();
    }
    opened.zoom = zoom;
    let mut effects = vec![Effect::Zoom(zoom)];
    if state.shows() != before {
        effects.push(Effect::Redraw);
    }
    effects
}

#[cfg(test)]
mod tests;
