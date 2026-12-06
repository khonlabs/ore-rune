//! How a page lays out its settings: titled groups, each a card of rows, a row saying what the
//! setting is and does beside the control that changes it.

use ore_ui::space;
use rune::{El, col, row, text};
use rune_kit::{Divider, Kit};

/// A titled group of settings: the rows in one card, a hairline between each.
pub(crate) fn section(k: &Kit, title: &str, rows: Vec<El>) -> El {
    let mut card = col().w_full().radius(k.radius.lg).border(1.0, k.c.border_muted);
    for (at, setting) in rows.into_iter().enumerate() {
        if at > 0 {
            card = card.child(hairline(k));
        }
        card = card.child(setting);
    }
    col()
        .w_full()
        .gap(space::SM)
        .child(text(title).font(k.ty.small_medium).color(k.c.text_muted).px(space::MD))
        .child(card)
}

/// A setting: its name, and what it does, beside the control that changes it.
pub(crate) fn setting(k: &Kit, name: &str, detail: &str, control: El) -> El {
    row()
        .w_full()
        .gap(space::MD)
        .px(space::MD)
        .py(space::SM)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(name).font(k.ty.ui).color(k.c.text_base))
                .child(text(detail).font(k.ty.caption()).color(k.c.text_muted).wrap()),
        )
        .child(control)
}

/// The hairline between two rows of a card, inset as the rows are.
fn hairline(k: &Kit) -> El {
    row().w_full().px(space::MD).child(Divider::horizontal().build(k))
}
