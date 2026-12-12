//! The people whose mail waits, as a strip of their faces: ringed, each over the name they go by,
//! the one with the newest unread message first. A press on one opens the newest of theirs.

use ore_core::MessageId;
use ore_core::glance::{Glance, Writer};
use ore_ui::{Scheme, display, face, space, widgets};
use rune::{El, col, row, text};

use crate::OverviewHost;

/// The most people the strip shows before it would need scrolling to count.
const MOST: usize = 8;
/// How wide each stands: a large face, and room for a name under it.
const WIDTH: f32 = 9.0 * space::GRID;

/// The newest unread message of each person the strip shows.
pub(crate) fn shown(glance: &Glance) -> impl Iterator<Item = MessageId> {
    glance.writers.iter().take(MOST).map(|writer| writer.newest)
}

/// The strip under what it shows, none while no mail waits.
pub(crate) fn view<H: OverviewHost>(host: &H, glance: &Glance, scheme: &Scheme) -> Option<El> {
    if glance.writers.is_empty() {
        return None;
    }
    let k = &scheme.kit;
    let says = text("WAITING ON YOU".to_owned()).font(display::eyebrow(k)).color(k.c.text_faint).role("heading");
    let people = glance.writers.iter().take(MOST).filter_map(|writer| person(host, writer, scheme));
    let strip = row().key("overview-people-strip").gap(space::XS).children(people);
    Some(col().key("overview-people").gap(space::SM).items_end().child(says).child(strip))
}

/// One person: their face, ringed, how many of theirs wait at its corner when more than one
/// does, and the first of their names under it.
fn person<H: OverviewHost>(host: &H, writer: &Writer, scheme: &Scheme) -> Option<El> {
    let k = &scheme.kit;
    let message = host.store().message(writer.newest)?;
    let name = message.from.display_name();
    let id = writer.newest;
    let face = crate::face(host, message, face::LARGE, true, scheme);
    let face = widgets::counted(k, scheme.signal, face, if writer.unread > 1 { writer.unread } else { 0 });
    let called = name.split_whitespace().next().unwrap_or(name).to_owned();
    let person = col()
        .key(format!("overview-person-{}", id.0))
        .w(WIDTH)
        .py(space::XS)
        .gap(space::SM)
        .items_center()
        .radius(k.radius.md)
        .continuous_corners()
        .role("button")
        .label(match writer.unread {
            1 => format!("{name}, 1 unread message, {}", message.display_subject()),
            unread => format!("{name}, {unread} unread messages, newest {}", message.display_subject()),
        })
        .child(face)
        .child(text(called).font(k.ty.small_medium).color(k.c.text_muted).truncate().max_w(WIDTH - space::SM))
        .on_press(move |host: &mut H| host.open(id));
    Some(k.interactive(person))
}
