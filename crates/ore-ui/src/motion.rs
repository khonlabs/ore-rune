//! How content moves as it changes, on top of Rune's own motion. What the person does hundreds of
//! times a day stays still: a list's selection, its scrolling, typing. The one exception is content
//! stepping to a neighbour, such as the reader moving on to the next message in the list: it comes
//! in a step from the side the neighbour lies on ([`step_in`]), within a frame that holds it
//! ([`stepping`]), so stepping through reads as scrolling one long page. Under Reduce Motion Rune
//! plays only a transition's fade: what steps in fades in where it rests.

use rune::{Edge, El, Transition};

use crate::space;

/// How far content stepping in travels: a step, not the frame's size, so that it reads as the page
/// moving on rather than another page sliding over it.
pub const STEP: f32 = space::XL;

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
