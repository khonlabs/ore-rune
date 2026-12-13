//! The reader while several messages are chosen: them as a small stack of cards, the newest on
//! top, how many there are, and the commands run most on all of them at once. The toolbar
//! carries every command, Move to… among them.

use ore_core::Message;
use ore_ui::{Scheme, space, widgets};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{Button, ControlSize, Kit};

use crate::triage::{self, Command};
use crate::{ReaderHost, chosen};

/// How many cards the stack draws: more would only thicken its edge.
const DEPTH: usize = 3;

/// A card's width, and its height: the avatar and the padding around it.
const CARD_WIDTH: f32 = 35.0 * space::GRID;
const CARD_HEIGHT: f32 = widgets::AVATAR + 2.0 * space::SM;

pub(crate) fn view<H: ReaderHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let chosen = chosen(host);
    let rows = host.selection().len();
    let count = match (host.conversations(), rows) {
        (true, 1) => "1 conversation selected".to_owned(),
        (true, n) => format!("{n} conversations selected"),
        (false, 1) => "1 message selected".to_owned(),
        (false, n) => format!("{n} messages selected"),
    };
    col()
        .key("reader-several")
        .w_full()
        .h_full()
        .center()
        .gap(space::LG)
        .padding(space::XL)
        .child(stack(host, &chosen, scheme))
        .child(text(count).key("reader-several-count").font(k.ty.body_medium).color(k.c.text_base))
        .child(actions::<H>(host, &chosen, k))
}

/// The newest of `messages` as a card, up to two more beneath it, each a half step lower and a
/// step narrower, like paper in a pile. The count under it says how many there are, so assistive
/// technology passes over it.
fn stack<H: ReaderHost>(host: &H, messages: &[&Message], scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let Some(newest) = messages.first() else { return el() };
    let depth = messages.len().min(DEPTH);
    let mut stack =
        el().key("reader-several-stack").size(CARD_WIDTH, CARD_HEIGHT + (depth - 1) as f32 * space::SM).a11y_hidden();
    // The deepest first: each card covers the one drawn before it.
    for below in (1..depth).rev() {
        let inset = below as f32 * space::SM;
        stack = stack.child(paper(el(), k).h(CARD_HEIGHT).pin(Some(inset), Some(inset), Some(inset), None));
    }
    stack.child(paper(card(host, newest, scheme), k).pin(Some(0.0), Some(0.0), Some(0.0), None))
}

/// One sheet of the stack, holding `content`.
fn paper(content: El, k: &Kit) -> El {
    k.elevate(content.radius(k.radius.md).fill(k.c.layer_01).border(1.0, k.c.border_muted), &k.elevation.raised)
}

/// Who sent `message` and what about, beside their face.
fn card<H: ReaderHost>(host: &H, message: &Message, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let lines = col()
        .grow(1.0)
        .min_w(0.0)
        .child(text(message.from.display_name().to_owned()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
        .child(text(message.display_subject().to_owned()).font(k.ty.small).color(k.c.text_muted).truncate());
    row()
        .h(CARD_HEIGHT)
        .padding(space::SM)
        .gap(space::SM)
        .center_y()
        .child(crate::face(host, message, widgets::AVATAR, scheme).key("reader-several-face"))
        .child(lines)
}

/// The way in or back and the way to Trash or out for good, as the toolbar files these messages,
/// over how they are marked: two short rows, which fit the reader at its narrowest.
fn actions<H: ReaderHost>(host: &H, chosen: &[&Message], k: &Kit) -> El {
    let filing = triage::filing(triage::discarded(host.store(), chosen));
    let ends = filing.first().into_iter().chain(filing.last()).copied();
    let line = |buttons: &mut dyn Iterator<Item = triage::Filing>| {
        let mut line = row().gap(space::SM).center_y();
        for (key, glyph, label, command) in buttons {
            line = line.child(button::<H>(k, key, glyph, label, command));
        }
        line
    };
    col()
        .key("reader-several-actions")
        .gap(space::SM)
        .center()
        .child(line(&mut ends.into_iter()))
        .child(line(&mut triage::marking(chosen, &crate::marked_together(host, chosen)).into_iter()))
}

fn button<H: ReaderHost>(k: &Kit, key: &str, glyph: &'static rune::Icon, label: &str, command: Command) -> El {
    Button::new(label)
        .icon(glyph)
        .control_size(ControlSize::Small)
        .on_press(move |host: &mut H, tx: &mut Tx| {
            triage::run(host, command, tx);
        })
        .build(k)
        .key(format!("reader-several-{key}"))
}

#[cfg(test)]
mod tests;
