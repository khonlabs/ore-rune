//! Who the unread mail is from: a strip of cards, one a person, each in their own colour with
//! their face ringed as their rows in the list are, what their newest message is about, and how
//! many of theirs wait where that is more than one. A press on one opens the newest of theirs.

use std::f32::consts::PI;

use ore_core::MessageId;
use ore_core::glance::{Glance, Writer};
use ore_ui::{Scheme, display, face, format, space, surface};
use rune::{El, col, el, row, text};

use crate::{OverviewHost, section};

/// How many people the strip shows before the rest are left to the list.
const MOST: usize = 12;
/// How wide and how tall one person's card is.
const WIDTH: f32 = 20.0 * space::GRID;
const HEIGHT: f32 = 23.0 * space::GRID;
/// How large the count on a card is.
const COUNT: f32 = 3.0 * space::GRID;
/// How much of a person's colour their card takes at its head, and at its foot.
const TINTED: [f32; 2] = [0.34, 0.06];

/// The newest unread message of each person the strip shows.
pub(crate) fn shown(glance: &Glance) -> impl Iterator<Item = MessageId> {
    glance.writers.iter().take(MOST).map(|writer| writer.newest)
}

/// The strip, none while no mail waits.
pub(crate) fn view<H: OverviewHost>(host: &H, glance: &Glance, scheme: &Scheme) -> Option<El> {
    if glance.writers.is_empty() {
        return None;
    }
    let people = glance.writers.iter().take(MOST).filter_map(|writer| person(host, writer, scheme));
    let strip = row().key("overview-people-strip").w_full().gap(space::SM + space::XS).scroll_x().children(people);
    Some(section(&scheme.kit, "overview-people", "Waiting on you", glance.writers.len(), strip))
}

/// One person's card: their face, ringed, and how many of theirs wait, over their name, what
/// their newest is about and when it came.
fn person<H: OverviewHost>(host: &H, writer: &Writer, scheme: &Scheme) -> Option<El> {
    let k = &scheme.kit;
    let c = &k.c;
    let message = host.store().message(writer.newest)?;
    let name = message.from.display_name();
    let id = writer.newest;
    let tint = scheme.tint_of(&message.from.email);
    let mut head = row().w_full().items_start().child(crate::face(host, message, face::LARGE, true, scheme));
    if writer.unread > 1 {
        let count = el()
            .h(COUNT)
            .min_w(COUNT)
            .px(space::SM)
            .radius(COUNT / 2.0)
            .fill(k.alpha(c.text_base, 0.14))
            .center()
            .child(text(writer.unread.to_string()).font(k.ty.small_medium).color(c.text_base));
        head = head.child(el().grow(1.0)).child(count);
    }
    let about = col()
        .w_full()
        .gap(space::XS / 2.0)
        .child(text(name.to_owned()).font(k.ty.ui_medium).color(c.text_base).truncate())
        .child(text(message.display_subject().to_owned()).font(k.ty.small).color(c.text_muted).wrap().max_lines(2))
        .child(
            text(format::short_date(message.received, format::now()).to_uppercase())
                .font(display::eyebrow(k))
                .color(c.text_faint)
                .mt(space::XS),
        );
    let [head_tint, foot_tint] = TINTED;
    let card = col()
        .key(format!("overview-person-{}", id.0))
        .size(WIDTH, HEIGHT)
        .padding(space::MD)
        .role("button")
        .label(match writer.unread {
            1 => format!("{name}, 1 unread message, {}", message.display_subject()),
            unread => format!("{name}, {unread} unread messages, newest {}", message.display_subject()),
        })
        .child(head)
        .child(el().grow(1.0))
        .child(about)
        .on_press(move |host: &mut H| host.open(id));
    // Their colour, strongest behind their face and all but gone at the foot, where the words are.
    let card = surface::card(k, card).radius(k.radius.lg).linear_gradient(
        PI,
        [(0.0, k.on(k.alpha(tint.from, head_tint), c.layer_01)), (1.0, k.on(k.alpha(tint.to, foot_tint), c.layer_01))],
    );
    Some(k.interactive(card))
}
