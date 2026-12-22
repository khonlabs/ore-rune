//! Rows carried out of the list by the pointer. A press on a row that travels lifts it, and every
//! chosen row with it when it is one of them ([`Selection::carried`]), as a [`Carried`] for
//! whatever in the window takes mail let go on it: the list knows only that its rows are carried.
//! A card under the pointer says what is carried, and the rows keep their places, faint until
//! they are let go or put back.
//!
//! [`Selection::carried`]: ore_core::Selection::carried

use std::rc::Rc;

use ore_core::{Carried, MailStore, MessageId};
use ore_ui::{Scheme, icons, space};
use rune::{DragPayload, El, PayloadDragOutcome, Tx, icon, row, text};

use crate::{MessageListHost, as_chosen, stood_for};

/// How faint a carried row stays in its place.
pub(crate) const HELD: f32 = 0.4;

/// How far the card lies from where the pointer holds it, clear of the pointer's tip.
const OFFSET: f32 = space::SM;

/// The widest the card grows: a longer subject is cut short.
const WIDEST: f32 = 30.0 * space::GRID;

/// `row`, of message `id`, as the pointer carries it out of the list.
pub(crate) fn source<H: MessageListHost>(row: El, id: MessageId, scheme: &Rc<Scheme>) -> El {
    let scheme = Rc::clone(scheme);
    row.on_drag_payload(move |host: &H| Some(DragPayload::new(carried(host, id))))
        .drag_preview(move |host: &H| card(&carried(host, id), host.store(), &scheme))
        .drag_ghost_offset(OFFSET, OFFSET)
        .on_payload_drag_start(|host: &mut H, payload: &DragPayload, _: &mut Tx| {
            let carried = payload.downcast_ref::<Carried>().map(|carried| carried.0.clone());
            host.message_list_mut().carried = carried.unwrap_or_default();
        })
        .on_payload_drag_end(|host: &mut H, _: PayloadDragOutcome, _: &mut Tx| {
            let list = host.message_list_mut();
            list.carried.clear();
            list.held_over = None;
        })
}

/// What a press on `row` that travels carries: the messages the rows it lifts stand for
/// ([`stood_for`]).
pub(crate) fn carried<H: MessageListHost>(host: &H, row: MessageId) -> Carried {
    Carried(stood_for(host, host.selection().carried(as_chosen(host, row)).0))
}

/// What is carried, as the card under the pointer says it: one message by its subject, several
/// by how many they are.
fn card(carried: &Carried, store: &MailStore, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let says = match carried.0.as_slice() {
        [one] => store.message(*one).map(|message| message.display_subject().to_owned()).unwrap_or_default(),
        several => format!("{} messages", several.len()),
    };
    let card = row()
        .max_w(WIDEST)
        .gap(space::SM)
        .center_y()
        .px(space::SM)
        .py(space::XS)
        .radius(k.radius.md)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_base)
        .child(icon(&icons::MAIL, 14.0).color(k.c.icon_muted))
        .child(text(says).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink().min_w(0.0));
    k.elevate(card, &k.elevation.floating)
}

#[cfg(test)]
pub(crate) mod tests;
