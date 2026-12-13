//! What an answer encloses, below the person's text and apart from it, as Gmail sets it
//! ([`ore_core::Enclosure`]): a forward's message under its forwarded block, shown in full; a
//! reply's quote behind three dots on a quiet pill (`<id>-quoted`), which show it and hide it
//! again, beside the button that takes it off the reply (`<id>-unquote`), as deleting it in Gmail
//! does. Shown, it is keyed `<id>-enclosed`.
//!
//! A message written in HTML shows as it was written, drawn as the reader draws a body
//! ([`ore_page`]) once the host has read it ([`ComposerHost::enclosed_page`]): its page keyed
//! `<id>-enclosed-body`, each picture `<id>-enclosed-picture-<n>`. Its links read as their words
//! here, the composer being for writing. Until the page is read only what introduces it shows,
//! so the message doesn't show as text and then change; one with no HTML shows as its text.

use ore_core::document::SourceId;
use ore_core::{Document, Enclosed, Enclosure};
use ore_page::{Picture, Source};
use ore_ui::prose::TextScale;
use ore_ui::{Scheme, space, widgets};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::ComposerHost;
use crate::dock::ComposerId;
use crate::writing::Writing;

/// What composer `id`'s draft encloses, under its text; nothing while it encloses nothing.
pub(crate) fn view<H: ComposerHost>(host: &H, id: ComposerId, writing: &Writing, scheme: &Scheme) -> Option<El> {
    let enclosure = writing.draft.enclosure.as_ref()?;
    let k = &scheme.kit;
    let part = col().w_full().gap(space::SM).px(space::MD).pb(space::MD);
    if enclosure.kind == Enclosed::Forward {
        return Some(part.child(enclosed(host, id, enclosure, scheme)));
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
    Some(if shown { part.child(enclosed(host, id, enclosure, scheme)) } else { part })
}

/// `enclosure` as it reads: what introduces it, then what it says, a reply's beside a quote's line.
fn enclosed<H: ComposerHost>(host: &H, id: ComposerId, enclosure: &Enclosure, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let shown = col().key(id.key("enclosed")).w_full().gap(space::SM).child(words(&enclosure.head, k));
    let said = match (&enclosure.html, host.enclosed_page(id)) {
        (Some(_), Some(page)) => page_of(host, id, page, scheme),
        (Some(_), None) => return shown,
        (None, _) => match enclosure.said.trim_end() {
            "" => return shown,
            said => words(said, k),
        },
    };
    match enclosure.kind {
        Enclosed::Forward => shown.child(said),
        Enclosed::Quote => {
            let line = el().w(2.0).h_full().fill(k.c.border_muted);
            shown.child(row().w_full().gap(space::SM).child(line).child(said.grow(1.0).min_w(0.0)))
        }
    }
}

/// Text that introduces or stands for the message enclosed, muted under the person's own.
fn words(said: &str, k: &Kit) -> El {
    widgets::selectable(k, text(said.to_owned()).font(k.ty.body).color(k.c.text_muted).wrap())
}

/// `document`, the page composer `id` encloses, as the reader draws a body, whole.
fn page_of<H: ComposerHost>(host: &H, id: ComposerId, document: &Document, scheme: &Scheme) -> El {
    let shown = ore_page::shown(document, &scheme.kit);
    ore_page::view_blocks(host, Page(id), shown, &shown.blocks, scheme, TextScale::ACTUAL)
}

/// The page a composer encloses.
#[derive(Clone, Copy, Debug)]
struct Page(ComposerId);

impl<H: ComposerHost> Source<H> for Page {
    fn key(self, part: &str) -> String {
        self.0.key(&format!("enclosed-{part}"))
    }

    fn picture(self, host: &H, source: SourceId) -> Picture<'_> {
        host.enclosed_picture(self.0, source)
    }

    /// The host fetches those it will and says the rest are unavailable.
    fn loads_remote_images(self, _host: &H) -> bool {
        true
    }
}
