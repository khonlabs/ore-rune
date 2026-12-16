//! How content moves as it changes, on top of Rune's own motion. What the person does hundreds of
//! times a day stays still: a list's selection, its scrolling, typing. The one exception is content
//! stepping to a neighbour, such as the reader moving on to the next message in the list: it comes
//! in a step from the side the neighbour lies on ([`step_in`]), within a frame that holds it
//! ([`stepping`]), so stepping through reads as scrolling one long page. What lies under the pointer
//! lights softly and lets go more slowly ([`hovering`]), quick enough never to lag behind it. Under Reduce Motion Rune
//! plays only a transition's fade: what steps in fades in where it rests.

use rune::{Curve, Easing, Edge, El, Transition};

use crate::space;

/// How far content stepping in travels: a step, not the frame's size, so that it reads as the page
/// moving on rather than another page sliding over it.
pub const STEP: f32 = space::XL;

/// How long what the pointer comes to takes to light, and what it leaves to go out, in seconds.
const LIGHTS: f32 = 0.09;
const GOES_OUT: f32 = 0.16;

/// `view`, where everything the pointer comes to lights alike: its controls, what they reveal, and
/// the menus and dialogs laid over it.
pub fn hovering(view: El) -> El {
    view.hover_motion_within(Curve::tween(LIGHTS, Easing::EASE_OUT), Curve::tween(GOES_OUT, Easing::EASE_OUT))
}

/// Comes in a step from `from`, fading up: content stepping to its neighbour on that side, such as
/// the reader moving to a message further down the list, which comes up from the bottom. `None`
/// shows it in place, whole at once.
pub fn step_in(from: Option<Edge>) -> Transition {
    let Some(edge) = from else { return Transition::none() };
    let toward = edge.direction();
    Transition::offset(toward.x * STEP, toward.y * STEP).combined(Transition::opacity())
}

/// `frame`, made one content steps through ([`step_in`]): what it showed goes at once, never fading
/// over what comes in, and what comes in moves within it, never over what sits beside it.
pub fn stepping(frame: El) -> El {
    frame.clip_soft(0.0).child_exit(Transition::none())
}

#[cfg(test)]
mod tests;
