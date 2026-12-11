//! The files that came lately, the first of each message's: what it is called, how large it is
//! and who sent it, before a tile in the colour of its kind, so files of one kind are known at a
//! glance.

use std::f32::consts::PI;

use ore_core::glance::Glance;
use ore_core::{Message, Platform, file_risk};
use ore_ui::{Scheme, format, icons, space};
use rune::{El, el, icon, text};

use crate::{OverviewHost, listing, section};

/// How many messages' files show before the rest are left to the list.
const MOST: usize = 4;
/// The longest extension a tile spells out: a longer one, or none, shows the glyph of a file.
const SPELLED: usize = 4;

/// The files, none while none came.
pub(crate) fn view<H: OverviewHost>(host: &H, glance: &Glance, scheme: &Scheme) -> Option<El> {
    let store = host.store();
    let carrying = glance.carrying.iter().filter_map(|&id| store.message(id));
    let entries: Vec<El> = carrying.filter_map(|message| entry::<H>(message, scheme)).take(MOST).collect();
    if entries.is_empty() {
        return None;
    }
    Some(section(
        &scheme.kit,
        "overview-recent-files",
        "Recent files",
        glance.with_files,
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
    let entry = listing::entry(scheme, tile(&name, scheme), &name, &detail, when)
        .key(format!("overview-file-{}", id.0))
        .role("button")
        .label(format!("{name}, from {sender}"))
        .on_press(move |host: &mut H| host.open(id));
    Some(entry)
}

/// The tile of a file called `name`: its extension spelled out on the colour that stands for it,
/// or the glyph of a file where it has none worth spelling.
fn tile(name: &str, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let tile =
        el().size(listing::LEADING, listing::LEADING).radius(k.radius.sm).continuous_corners().center().a11y_hidden();
    match file_risk::extension(name).filter(|extension| extension.chars().count() <= SPELLED) {
        Some(extension) => {
            let tint = scheme.tint_of(&extension);
            tile.linear_gradient(PI, [(0.0, tint.from), (1.0, tint.to)])
                .child(text(extension.to_uppercase()).font(k.ty.text_xsmall_medium).color(tint.ink))
        }
        None => tile.fill(k.c.layer_02).child(icon(&icons::FILE, space::MD + space::XS).color(k.c.icon_muted)),
    }
}
