//! A message as a card on the board: its sender's face and name over when it came, then what it
//! is about and how it starts, and at its foot what it came with and how long its conversation
//! is. An unread one stands in its sender's own colour.

use std::f32::consts::PI;

use ore_core::{Message, Platform, Timestamp};
use ore_ui::{Scheme, display, format, icons, space, surface, widgets};
use rune::{El, col, icon, row, text};

use crate::row::Found;

/// A card's height: a face, two lines of subject, two of the message and a line of chips, with
/// their padding, on the 8 pt grid. Every card is as tall, so the board reads in rows.
pub(crate) const HEIGHT: f32 = 25.0 * space::GRID;
/// The narrowest a card gets: where its lines still read.
const LEAST: f32 = 34.0 * space::GRID;
/// Points between cards, across and down.
pub(crate) const GAP: f32 = space::MD;
/// The most cards side by side: more, and the eye loses its row.
const MOST: usize = 4;
/// How many cards stand side by side before the board was ever laid out.
const FIRST: usize = 3;
/// How strong an unread card's tint is at its head, and at its foot.
const TINTED: [f32; 2] = [0.30, 0.05];

/// How many cards stand side by side on a board `width` points wide, as it was last laid out,
/// and how wide each is: as many as fit at their narrowest, up to [`MOST`], sharing the width.
pub(crate) fn columns(width: Option<f32>) -> (usize, f32) {
    let Some(width) = width.filter(|width| width.is_finite() && *width > 0.0) else { return (FIRST, LEAST) };
    let fit = ((width + GAP) / (LEAST + GAP)).floor();
    // A count of columns: small, whole and positive.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a few columns")]
    let columns = (fit as usize).clamp(1, MOST);
    #[expect(clippy::cast_precision_loss, reason = "a few columns")]
    let each = (width - GAP * (columns - 1) as f32) / columns as f32;
    (columns, each.floor().max(1.0))
}

/// Card `m` as it looks, led by its sender's `face`: `thread` messages long as a conversation.
pub(crate) fn content(
    m: &Message,
    found: Option<&Found>,
    face: El,
    thread: usize,
    scheme: &Scheme,
    now: Timestamp,
) -> El {
    let k = &scheme.kit;
    let c = &k.c;
    let marked = |words, line: &str| crate::row::marked(found, words, line);
    let unread = !m.is_read();

    let who = col()
        .grow(1.0)
        .min_w(0.0)
        .child(marked(|marks| &marks.sender, m.from.display_name()).font(k.ty.ui_medium).color(c.text_base).truncate())
        .child(text(format::short_date(m.received, now)).font(k.ty.small).color(c.text_muted));
    let mut head = row().w_full().gap(space::SM + space::XS).center_y().child(face).child(who);
    if m.is_flagged() {
        head = head.child(icon(&icons::FLAG_FILLED, space::MD - space::XS / 2.0).color(scheme.signal).label("Flagged"));
    }

    let body = found.and_then(|found| found.excerpt).unwrap_or(&m.preview);
    let (weight, ink) = if unread { (display::heading(k), c.text_base) } else { (k.ty.ui, c.text_muted) };
    let says = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(space::XS)
        .child(marked(|marks| &marks.subject, m.display_subject()).font(weight).color(ink).wrap().max_lines(2))
        .child(marked(|marks| &marks.body, body).font(k.ty.text_xsmall).color(c.text_faint).wrap().max_lines(2));

    let mut foot = row().w_full().h(widgets::CHIP).gap(space::XS).center_y();
    if let Some(file) = m.files().next() {
        let others = m.files().count() - 1;
        let name = file.file_name(Platform::current());
        let says = if others == 0 { name } else { format!("{name} +{others}") };
        foot = foot.child(widgets::chip(k, Some(&icons::PAPERCLIP), says).shrink().min_w(0.0).label("Has attachments"));
    }
    if thread > 1 {
        foot = foot.child(widgets::chip(k, Some(&icons::MAIL), thread.to_string()).label(format!("{thread} messages")));
    }

    let card =
        col().w_full().h(HEIGHT).padding(space::MD).gap(space::SM + space::XS).child(head).child(says).child(foot);
    let card = surface::card(k, card).radius(k.radius.lg);
    if !unread {
        return card;
    }
    // Their colour, strongest behind their face and all but gone at the foot, where the words are.
    let tint = scheme.tint_of(&m.from.email);
    let [head_tint, foot_tint] = TINTED;
    card.linear_gradient(
        PI,
        [(0.0, k.on(k.alpha(tint.from, head_tint), c.layer_01)), (1.0, k.on(k.alpha(tint.to, foot_tint), c.layer_01))],
    )
}

#[cfg(test)]
mod tests;
