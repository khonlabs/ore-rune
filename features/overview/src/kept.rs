//! What the person flagged to come back to, newest first: who sent each and what it is about.

use ore_core::glance::Glance;
use ore_core::{Message, MessageId};
use ore_ui::{Scheme, format, icons, space};
use rune::{El, icon, row, text};

use crate::{OverviewHost, listing, section};

/// How many flagged messages show before the rest are left to the list.
const MOST: usize = 4;

/// The messages whose entries show.
pub(crate) fn shown(glance: &Glance) -> impl Iterator<Item = MessageId> {
    glance.flagged.iter().take(MOST).copied()
}

/// What the person flagged, none while nothing is.
pub(crate) fn view<H: OverviewHost>(host: &H, glance: &Glance, scheme: &Scheme) -> Option<El> {
    let store = host.store();
    let entries: Vec<El> = shown(glance).filter_map(|id| store.message(id)).map(|m| entry(host, m, scheme)).collect();
    if entries.is_empty() {
        return None;
    }
    Some(section(&scheme.kit, "overview-kept", "Flagged", glance.flagged.len(), listing::card(scheme, entries)))
}

/// A flagged message: its sender's face, who they are over its subject, then when it came and
/// the flag.
fn entry<H: OverviewHost>(host: &H, message: &Message, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let id = message.id;
    let sender = message.from.display_name();
    let subject = message.display_subject();
    let when = row()
        .gap(space::SM)
        .center_y()
        .child(text(format::short_date(message.received, format::now())).font(k.ty.small).color(k.c.text_faint))
        .child(icon(&icons::FLAG_FILLED, 12.0).color(scheme.signal).a11y_hidden());
    let face = crate::face(host, message, listing::LEADING, !message.is_read(), scheme);
    listing::entry(scheme, face, sender, subject, when)
        .key(format!("overview-kept-{}", id.0))
        .role("button")
        .label(format!("{sender}, {subject}, flagged"))
        .on_press(move |host: &mut H| host.open(id))
}
