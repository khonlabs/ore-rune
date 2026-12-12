//! A list on a card of its own: a few entries alike, each a line of two with something before it
//! and something after, a hairline between one and the next. What the person kept and the files
//! that came lately both read this way.

use ore_ui::{Scheme, space, surface};
use rune::{El, col, el, row, text};

/// How large what stands before an entry's lines is.
pub(crate) const LEADING: f32 = 5.0 * space::GRID;
/// How tall an entry is.
const ENTRY: f32 = 8.0 * space::GRID;

/// One entry: `leading`, then `title` over `detail`, then `trailing`.
pub(crate) fn entry(scheme: &Scheme, leading: El, title: &str, detail: &str, trailing: El) -> El {
    let k = &scheme.kit;
    let lines = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::XS / 2.0)
        .child(text(title.to_owned()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
        .child(text(detail.to_owned()).font(k.ty.small).color(k.c.text_muted).truncate());
    row()
        .w_full()
        .h(ENTRY)
        .px(space::MD)
        .gap(space::SM + space::XS)
        .center_y()
        .child(el().size(LEADING, LEADING).center().child(leading))
        .child(lines)
        .child(trailing)
}

/// `entries` on one card, a hairline between each and the next, starting where their lines do.
pub(crate) fn card(scheme: &Scheme, entries: Vec<El>) -> El {
    let k = &scheme.kit;
    let inset = space::MD + LEADING + space::SM + space::XS;
    let mut list = col().w_full();
    for (at, entry) in entries.into_iter().enumerate() {
        if at > 0 {
            list = list.child(el().h(1.0).ml(inset).mr(space::MD).fill(surface::hairline(k)).a11y_hidden());
        }
        list = list.child(k.interactive(entry));
    }
    surface::card(k, list).radius(k.radius.lg).clip_rounded(k.radius.lg)
}
