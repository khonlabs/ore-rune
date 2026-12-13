//! What an answer encloses, below the person's text and apart from it, as Gmail sets it
//! ([`ore_core::Enclosure`]): a forward's message under its forwarded block, shown in full; a
//! reply's quote behind three dots on a quiet pill (`<id>-quoted`), which show it and hide it
//! again, beside the button that takes it off the reply (`<id>-unquote`), as deleting it in Gmail
//! does. Shown, it is keyed `<id>-enclosed`. It reads here as its text; the message goes with
//! its HTML and its pictures as they were written.

use ore_core::{Enclosed, Enclosure};
use ore_ui::{Scheme, space, widgets};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::ComposerHost;
use crate::dock::ComposerId;
use crate::writing::Writing;

/// What composer `id`'s draft encloses, under its text; nothing while it encloses nothing.
pub(crate) fn view<H: ComposerHost>(id: ComposerId, writing: &Writing, scheme: &Scheme) -> Option<El> {
    let enclosure = writing.draft.enclosure.as_ref()?;
    let k = &scheme.kit;
    let part = col().w_full().gap(space::SM).px(space::MD).pb(space::MD);
    if enclosure.kind == Enclosed::Forward {
        return Some(part.child(enclosed(id, enclosure, k)));
    }
    let shown = writing.shows_enclosure;
    let pill = widgets::ellipsis_toggle(k, id.key("quoted"), "Quoted Text", shown, move |host: &mut H| {
        if let Some(writing) = host.dock_mut().writing_mut(id) {
            writing.shows_enclosure = !writing.shows_enclosure;
        }
    });
    let unquote = Button::new("Remove Quoted Text")
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Mini)
        .on_press(move |host: &mut H, tx: &mut Tx| {
            if let Some(writing) = host.dock_mut().writing_mut(id) {
                writing.unenclose(tx.clock());
            }
        })
        .build(k)
        .key(id.key("unquote"));
    let part = part.child(row().gap(space::XS).center_y().child(pill).child(unquote));
    Some(if shown { part.child(enclosed(id, enclosure, k)) } else { part })
}

/// `enclosure` as it reads: what introduces it, then what it says, a reply's beside a quote's line.
fn enclosed(id: ComposerId, enclosure: &Enclosure, k: &Kit) -> El {
    let words = |said: &str| widgets::selectable(k, text(said.to_owned()).font(k.ty.body).color(k.c.text_muted).wrap());
    let shown = col().key(id.key("enclosed")).w_full().gap(space::SM).child(words(&enclosure.head));
    let said = enclosure.said.trim_end();
    if said.is_empty() {
        return shown;
    }
    match enclosure.kind {
        Enclosed::Forward => shown.child(words(said)),
        Enclosed::Quote => {
            let line = el().w(2.0).h_full().fill(k.c.border_muted);
            shown.child(row().w_full().gap(space::SM).child(line).child(words(said).grow(1.0).min_w(0.0)))
        }
    }
}
