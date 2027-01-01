//! One message's page in a web view, as a state machine: made safe on a worker for the look it is read
//! in, given to a web view once one is free, laid out there, then shown once drawn as tall as that. Ore
//! draws the page until then, so it is never seen blank, cut off or half there, and again for good once no
//! web view can show it.
//!
//! [`step`] takes what happened and gives back what the caller does about it ([`Effect`]); the
//! caller gives the page to a web view itself, from [`State::page_to_open`], and says when it has.

use ore_core::document::{Href, ImageSource};
use ore_webview::{KeyPress, Look, Page, PageEvent, PageId};

/// The tallest page shown in a web view, in points: Windows has no window taller on its densest
/// displays. Ore draws a taller one itself.
const TALLEST: f32 = 16_000.0;

/// The page `page` open in a web view `V`, its until let go of, with the pictures it names.
#[derive(Debug)]
pub(crate) struct Opened<V> {
    pub view: V,
    pub page: PageId,
    pub sources: Vec<ImageSource>,
    /// How many points each of its CSS pixels is drawn: as large as the person reads.
    pub scale: f32,
}

#[derive(Debug)]
pub(crate) enum State<V> {
    /// Being made safe on a worker, to be read in this look.
    Preparing { look: Look },
    /// Made safe, waiting for a web view that shows no other.
    Ready { look: Look, page: Page, sources: Vec<ImageSource> },
    /// Opened, loading: Ore still draws the page.
    Loading { look: Look, opened: Opened<V> },
    /// Laid out, `height` CSS pixels tall, and being drawn in its view made as tall, behind Ore's drawing.
    Settling { look: Look, opened: Opened<V>, height: f32 },
    /// Drawn, `height` CSS pixels tall: shown.
    Shown { look: Look, opened: Opened<V>, height: f32 },
    /// No web view shows it: Ore draws it.
    Unavailable,
}

/// What happened to a page.
pub(crate) enum Event<V> {
    /// The reader shows it in this look.
    Wanted(Look),
    /// A worker made it safe for `look`, naming `sources`.
    Prepared { look: Look, page: Page, sources: Vec<ImageSource> },
    /// It was given to `view`, to be drawn at `scale`.
    Opened { view: V, scale: f32 },
    /// The page open said so.
    Said(PageEvent),
    /// The person reads at this scale now.
    Scaled(f32),
    /// Its pictures on the web load now, as they didn't before, or no longer do.
    WebTurned,
    /// It couldn't be made safe, or its web view failed at what it was asked, or ended.
    Failed,
}

/// What the caller does about a step.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Effect {
    /// Make the page safe on a worker, for this look.
    Prepare(Look),
    /// Draw the open page's CSS pixels so many points each.
    Scale(f32),
    /// Leave the wheel over the page to the window, or, where false, give it to the page, which
    /// scrolls across.
    PassWheel(bool),
    /// The reader shows the page otherwise now.
    Redraw,
    /// The person did this over the page.
    Do(Act),
}

/// What the person did over a page that is Ore's to answer. Lengths are in points.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Act {
    /// Followed a link in it.
    Follow(Href),
    /// Asked for a menu at `x`, `y` from its top left, over `picture` if on one.
    Menu { x: f32, y: f32, picture: Option<ImageSource> },
    /// Turned the wheel, `by` so much down it, in whole notches or gliding.
    Wheel { by: f32, notched: bool },
    /// Pressed a key that means nothing to the page.
    Press(KeyPress),
    /// Clicked in it, and it has no more use for the keyboard.
    Release,
}

/// What the reader shows of a page in a state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Shows {
    /// Ore's drawing of it.
    Drawing,
    /// Ore's drawing, with its web view behind that in the window, where alone it is laid out and drawn:
    /// `height` points tall, once it says how tall it is.
    Loading { height: Option<f32> },
    /// The page, `height` points tall.
    Page { height: f32 },
}

impl<V> State<V> {
    /// A page the reader shows in `look`: made safe first.
    pub fn new(look: Look) -> (Self, Vec<Effect>) {
        (Self::Preparing { look }, vec![Effect::Prepare(look)])
    }

    /// The page to give to a web view, once one is free.
    pub fn page_to_open(&self) -> Option<&Page> {
        match self {
            Self::Ready { page, .. } => Some(page),
            _ => None,
        }
    }

    /// Whether it is in a web view, or to be in one.
    pub fn needs_view(&self) -> bool {
        !matches!(self, Self::Unavailable)
    }

    /// The page open, and what it names.
    pub fn opened(&self) -> Option<&Opened<V>> {
        match self {
            Self::Loading { opened, .. } | Self::Settling { opened, .. } | Self::Shown { opened, .. } => Some(opened),
            _ => None,
        }
    }

    /// What the reader shows of it.
    pub fn shows(&self) -> Shows {
        match self {
            Self::Preparing { .. } | Self::Ready { .. } | Self::Unavailable => Shows::Drawing,
            Self::Loading { .. } => Shows::Loading { height: None },
            Self::Settling { opened, height, .. } => Shows::Loading { height: Some(height * opened.scale) },
            Self::Shown { opened, height, .. } => Shows::Page { height: height * opened.scale },
        }
    }

    /// The look it is read in, while it is.
    fn look(&self) -> Option<Look> {
        match self {
            Self::Preparing { look }
            | Self::Ready { look, .. }
            | Self::Loading { look, .. }
            | Self::Settling { look, .. }
            | Self::Shown { look, .. } => Some(*look),
            Self::Unavailable => None,
        }
    }
}

/// Moves `state` on by `event`: what the caller does about it, [`Effect::Redraw`] last where the reader
/// shows the page otherwise since.
pub(crate) fn step<V>(state: &mut State<V>, event: Event<V>) -> Vec<Effect> {
    let before = state.shows();
    let mut effects = match event {
        Event::Wanted(look) if state.look().is_some_and(|was| was != look) => made_again(state, look),
        Event::Wanted(_) => Vec::new(),
        Event::Prepared { look, page, sources } => {
            // Not one made for a look it was read in before.
            if matches!(state, State::Preparing { look: wanted } if *wanted == look) {
                *state = State::Ready { look, page, sources };
            }
            Vec::new()
        }
        Event::Opened { view, scale } => opened(state, view, scale),
        Event::Said(event) => said(state, event),
        Event::Scaled(scale) => scaled(state, scale),
        // One not open yet asks for what loads as it opens.
        Event::WebTurned => match state.look().filter(|_| state.opened().is_some()) {
            Some(look) => made_again(state, look),
            None => Vec::new(),
        },
        Event::Failed => {
            *state = State::Unavailable;
            Vec::new()
        }
    };
    if state.shows() != before {
        effects.push(Effect::Redraw);
    }
    effects
}

/// The page is made again, for `look`, and let go of where it was open.
fn made_again<V>(state: &mut State<V>, look: Look) -> Vec<Effect> {
    *state = State::Preparing { look };
    vec![Effect::Prepare(look)]
}

/// The page ready to open was given to `view`.
fn opened<V>(state: &mut State<V>, view: V, scale: f32) -> Vec<Effect> {
    match std::mem::replace(state, State::Unavailable) {
        State::Ready { look, page, sources } => {
            *state = State::Loading { look, opened: Opened { view, page: page.id(), sources, scale } };
            vec![Effect::Scale(scale)]
        }
        other => {
            *state = other;
            Vec::new()
        }
    }
}

/// The page open said `event`.
fn said<V>(state: &mut State<V>, event: PageEvent) -> Vec<Effect> {
    let Some(opened) = state.opened() else { return Vec::new() };
    let scale = opened.scale;
    let act = match event {
        PageEvent::Laid { height, spills } => return laid(state, height, spills),
        PageEvent::Drawn => return drawn(state),
        PageEvent::Link(href) => Act::Follow(href),
        PageEvent::Menu { x, y, picture } => {
            let picture = picture.and_then(|id| opened.sources.get(id.index())).cloned();
            Act::Menu { x: x * scale, y: y * scale, picture }
        }
        PageEvent::Wheel { by, notched } => Act::Wheel { by: by * scale, notched },
        PageEvent::Key(press) => Act::Press(press),
        PageEvent::Released => Act::Release,
    };
    vec![Effect::Do(act)]
}

/// The page open was laid out `height` tall, wider than its view where it `spills`: its view is made as
/// tall, unless that is taller than one can be.
fn laid<V>(state: &mut State<V>, height: f32, spills: bool) -> Vec<Effect> {
    *state = match std::mem::replace(state, State::Unavailable) {
        State::Loading { look, opened } | State::Settling { look, opened, .. } => {
            State::Settling { look, opened, height }
        }
        State::Shown { look, opened, .. } => State::Shown { look, opened, height },
        other => other,
    };
    match state.opened() {
        Some(opened) if height * opened.scale <= TALLEST => vec![Effect::PassWheel(!spills)],
        Some(_) => {
            *state = State::Unavailable;
            Vec::new()
        }
        None => Vec::new(),
    }
}

/// The page open is drawn as it was laid out: it shows.
fn drawn<V>(state: &mut State<V>) -> Vec<Effect> {
    *state = match std::mem::replace(state, State::Unavailable) {
        State::Settling { look, opened, height } => State::Shown { look, opened, height },
        other => other,
    };
    Vec::new()
}

/// The person reads at `scale` now: the page open is drawn at it, and says how tall that makes it.
fn scaled<V>(state: &mut State<V>, scale: f32) -> Vec<Effect> {
    let (State::Loading { opened, .. } | State::Settling { opened, .. } | State::Shown { opened, .. }) = state else {
        return Vec::new();
    };
    if opened.scale == scale {
        return Vec::new();
    }
    opened.scale = scale;
    vec![Effect::Scale(scale)]
}

#[cfg(test)]
mod tests;
