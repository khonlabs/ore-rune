//! One message's page in a web view, as a state machine: made safe on a worker for the look it is read
//! in, opened once its host is in the window, shown once laid out. Ore draws the page until then, and
//! again for good once no web view can show it.
//!
//! [`step`] takes what happened and gives back what the caller does about it ([`Effect`]); the
//! caller opens the page itself, from [`State::page_to_open`], and says when it has.

use ore_core::document::{Href, ImageSource};
use ore_webview::{KeyPress, Look, Page, PageEvent};

/// The tallest page shown in a web view, in points: Windows has no window taller on its densest
/// displays. Ore draws a taller one itself.
const TALLEST: f32 = 16_000.0;

/// A page opened in a web view `V`, the `number`th opened, with the pictures it names.
#[derive(Debug)]
pub(crate) struct Opened<V> {
    pub view: V,
    pub number: u64,
    pub sources: Vec<ImageSource>,
    /// How many points each of its CSS pixels is drawn: as large as the person reads.
    pub scale: f32,
}

#[derive(Debug)]
pub(crate) enum State<V> {
    /// Being made safe on a worker, to be read in this look.
    Preparing { look: Look },
    /// Made safe, waiting for its host to be in the window, where the reader places it.
    Ready { look: Look, page: Page, sources: Vec<ImageSource> },
    /// Opened, loading: Ore still draws the page.
    Loading { look: Look, opened: Opened<V> },
    /// Laid out, `height` CSS pixels tall: shown.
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
    /// It opened in a web view as the `number`th, to be drawn at `scale`.
    Opened { number: u64, view: V, scale: f32 },
    /// The `number`th web view said so.
    Said { number: u64, event: PageEvent },
    /// The person reads at this scale now.
    Scaled(f32),
    /// Its pictures on the web load now, as they didn't before.
    WebLoads,
    /// It couldn't be made safe, or its web view failed at what it was asked.
    Failed,
}

/// What the caller does about a step.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Effect {
    /// Make the page safe on a worker, for this look.
    Prepare(Look),
    /// Draw the open page's CSS pixels so many points each.
    Scale(f32),
    /// Load the open page again.
    Reload,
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
    /// Ore's drawing, and its host, which has to be in the window for it to load.
    Loading,
    /// The page, `height` points tall.
    Page { height: f32 },
}

impl<V> State<V> {
    /// A page the reader shows in `look`: made safe first.
    pub fn new(look: Look) -> (Self, Vec<Effect>) {
        (Self::Preparing { look }, vec![Effect::Prepare(look)])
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
            Self::Shown { opened, height, .. } => Shows::Page { height: height * opened.scale },
        }
    }

    /// The look it is read in, while it is.
    fn look(&self) -> Option<Look> {
        match self {
            Self::Preparing { look }
            | Self::Ready { look, .. }
            | Self::Loading { look, .. }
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
        Event::Wanted(look) if state.look().is_some_and(|was| was != look) => {
            *state = State::Preparing { look };
            vec![Effect::Prepare(look)]
        }
        Event::Wanted(_) => Vec::new(),
        Event::Prepared { look, page, sources } => {
            // Not one made for a look it was read in before.
            if matches!(state, State::Preparing { look: wanted } if *wanted == look) {
                *state = State::Ready { look, page, sources };
            }
            Vec::new()
        }
        Event::Opened { number, view, scale } => opened(state, number, view, scale),
        Event::Said { number, event } => said(state, number, event),
        Event::Scaled(scale) => scaled(state, scale),
        Event::WebLoads => state.opened().map(|_| Effect::Reload).into_iter().collect(),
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

/// The page ready to open opened as the `number`th, in `view`.
fn opened<V>(state: &mut State<V>, number: u64, view: V, scale: f32) -> Vec<Effect> {
    match std::mem::replace(state, State::Unavailable) {
        State::Ready { look, sources, .. } => {
            *state = State::Loading { look, opened: Opened { view, number, sources, scale } };
            vec![Effect::Scale(scale)]
        }
        other => {
            *state = other;
            Vec::new()
        }
    }
}

/// The `number`th web view said `event`: what the page open says, and nothing of one let go.
fn said<V>(state: &mut State<V>, number: u64, event: PageEvent) -> Vec<Effect> {
    let Some(opened) = state.opened().filter(|opened| opened.number == number) else { return Vec::new() };
    let scale = opened.scale;
    let act = match event {
        PageEvent::Laid { height, spills } => return laid(state, height, spills),
        PageEvent::Gone => {
            *state = State::Unavailable;
            return Vec::new();
        }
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

/// The page open was laid out `height` tall, wider than its view where it `spills`: shown so, unless it
/// is taller than a web view can be.
fn laid<V>(state: &mut State<V>, height: f32, spills: bool) -> Vec<Effect> {
    match std::mem::replace(state, State::Unavailable) {
        State::Loading { look, opened } | State::Shown { look, opened, .. } if height * opened.scale <= TALLEST => {
            *state = State::Shown { look, opened, height };
            vec![Effect::PassWheel(!spills)]
        }
        _ => Vec::new(),
    }
}

/// The person reads at `scale` now: the page open is drawn at it, and says how tall that makes it.
fn scaled<V>(state: &mut State<V>, scale: f32) -> Vec<Effect> {
    let (State::Loading { opened, .. } | State::Shown { opened, .. }) = state else { return Vec::new() };
    if opened.scale == scale {
        return Vec::new();
    }
    opened.scale = scale;
    vec![Effect::Scale(scale)]
}

#[cfg(test)]
mod tests;
