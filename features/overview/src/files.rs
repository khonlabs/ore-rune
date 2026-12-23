//! The files that came lately, the first of each message's: what it is called, how large it is
//! and who sent it, before a tile in the colour of its kind, so files of one kind are known at a
//! glance.

use ore_core::glance::Glance;
use ore_core::{Message, Platform, file_risk};
use ore_ui::{Scheme, format, widgets};
use rune::{El, text};

use crate::{OverviewHost, listing, section};

/// How many messages' files show before the rest are left to the list.
const MOST: usize = 4;

/// The files, none while none came.
pub(crate) fn view<H: OverviewHost>(host: &H, glance: &Glance, scheme: &Scheme) -> Option<El> {
    let store = host.store();
    let carrying = glance.with_files.iter().filter_map(|&id| store.message(id));
    let entries: Vec<El> = carrying.filter_map(|message| entry::<H>(message, scheme)).take(MOST).collect();
    if entries.is_empty() {
        return None;
    }
    Some(section(
        &scheme.kit,
        "overview-recent-files",
        "Recent files",
        glance.with_files.len(),
        listing::card(scheme, entries),
    ))
}

/// The first file `message` came with. None when it lists none.
fn entry<H: OverviewHost>(message: &Message, scheme: &Scheme) -> Option<El> {
    let k = &scheme.kit;
    let id = message.id;
    let sender = message.from.display_name();
    let others = message.files().count().saturating_sub(1);
    let file = message.files().next()?;
    let name = file.file_name(Platform::current());
    let detail = match others {
        0 => format!("{} · {sender}", format::file_size(file.size)),
        others => format!("{} · +{others} more · {sender}", format::file_size(file.size)),
    };
    let when = text(format::short_date(message.received, format::now())).font(k.ty.small).color(k.c.text_faint);
    let tile = widgets::file_tile(scheme, file_risk::extension(&name).as_deref(), listing::LEADING);
    let entry = listing::entry(scheme, tile, &name, &detail, when)
        .key(format!("overview-file-{}", id.0))
        .role("button")
        .label(format!("{name}, from {sender}"))
        .on_press(move |host: &mut H| host.open(id));
    Some(entry)
}
