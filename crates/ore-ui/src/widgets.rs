//! Small pieces every feature draws the same way.

use rune::{Color, El, col, el, text};
use rune_kit::Kit;

use crate::space;

/// What an empty pane says: a title and one line on why it is empty or what to do next.
pub fn empty_state(k: &Kit, title: &str, detail: &str) -> El {
    col()
        .w_full()
        .h_full()
        .center()
        .gap(space::XS)
        .padding(space::LG)
        .child(text(title.to_owned()).font(k.ty.body_medium).color(k.c.text_base))
        .child(text(detail.to_owned()).font(k.ty.small).color(k.c.text_muted).wrap())
}

/// The unread marker beside a row: a dot in the signal colour.
pub fn unread_dot(signal: Color) -> El {
    el().size(space::SM, space::SM).radius(space::XS).fill(signal)
}

/// A dot's room when the row is read, so every row's text starts at the same edge.
pub fn dot_space() -> El {
    el().size(space::SM, space::SM)
}
