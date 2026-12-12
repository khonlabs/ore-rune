//! Who the open message is from, beside it: their face, their name and address, since when they
//! write, and what the person keeps of their mail, counted ([`Correspondence`]). A press on the
//! button under them lists all of it ([`ReaderHost::show_mail_from`]).
//!
//! A message the person wrote themself shows whoever it went to first: the other end of it.

use std::f32::consts::PI;

use ore_core::glance::Correspondence;
use ore_core::{Address, MailStore, Message, Selection};
use ore_ui::face::{self, Face};
use ore_ui::{Scheme, display, format, icons, space, surface, widgets};
use rune::{El, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::ReaderHost;

/// How strong their own colour is behind their face, at the card's head, and at its foot.
const TINTED: [f32; 2] = [0.34, 0.04];

/// Who the open message is with, on a card of their own: none while no one message is open.
pub fn profile<H: ReaderHost>(host: &H, scheme: &Scheme) -> Option<El> {
    let Selection::One(open) = host.selection() else { return None };
    let store = host.store();
    let who = correspondent(store, store.message(*open)?);
    let held = correspondence(host, &who.email);
    let k = &scheme.kit;
    let c = &k.c;

    let face = Face::new(&who.initials())
        .tint(scheme.tint_of(&who.email))
        .logo(host.logo(&who.email))
        .size(face::LARGE)
        .ringed(held.unread > 0)
        .build(scheme)
        .key("reader-profile-face");
    let name = text(who.display_name().to_owned())
        .key("reader-profile-name")
        .font(display::figure(k))
        .color(c.text_base)
        .truncate();
    let address = widgets::selectable(k, text(who.email.clone()).font(k.ty.small).color(c.text_muted).truncate())
        .key("reader-profile-address");
    let mut named = col().grow(1.0).min_w(0.0).gap(space::XS / 2.0).child(name).child(address);
    if let Some(since) = held.since {
        let since = format!("Writing since {}", format::month(since));
        named = named.child(text(since).key("reader-profile-since").font(k.ty.small).color(c.text_faint).truncate());
    }
    let head = row().w_full().gap(space::MD).center_y().child(face).child(named);

    let counts = row()
        .key("reader-profile-counts")
        .w_full()
        .gap(space::SM)
        .child(count(k, "reader-profile-messages", held.messages, plural(held.messages, "Message", "Messages")))
        .child(count(k, "reader-profile-unread", held.unread, "Unread"))
        .child(count(k, "reader-profile-files", held.with_files, "With files"));

    let card = col()
        .key("reader-profile")
        .w_full()
        .padding(space::MD)
        .gap(space::MD)
        .role("group")
        .label(format!("From {}", who.display_name()))
        .child(head)
        .child(counts)
        .child(all_mail::<H>(who, k));
    // Their colour, strongest behind their face and all but gone where the figures are.
    let tint = scheme.tint_of(&who.email);
    let [head_tint, foot_tint] = TINTED;
    let lit =
        [(0.0, k.on(k.alpha(tint.from, head_tint), c.layer_01)), (1.0, k.on(k.alpha(tint.to, foot_tint), c.layer_01))];
    Some(surface::card(k, card).radius(k.radius.lg).linear_gradient(PI, lit))
}

/// The other end of `message`: whoever wrote it, or, where the person did, whoever it went to
/// first. A note to themself is from themself.
fn correspondent<'a>(store: &MailStore, message: &'a Message) -> &'a Address {
    let own = |address: &Address| store.accounts().iter().any(|account| account.owns(&address.email));
    if !own(&message.from) {
        return &message.from;
    }
    message.to.iter().find(|to| !own(to)).unwrap_or(&message.from)
}

/// What the store keeps from `email`. Counted once per change to the store, however often the
/// card is built.
fn correspondence<H: ReaderHost>(host: &H, email: &str) -> Correspondence {
    let store = host.store();
    *host.reader().correspondence.get_or_compute((email, store.revision()), || Correspondence::with(store, email))
}

/// One figure of their mail: how many, over what is counted.
fn count(k: &Kit, key: &'static str, count: usize, counts: &str) -> El {
    col()
        .key(key)
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .label(format!("{count} {counts}"))
        .child(text(count.to_string()).font(display::figure(k)).color(k.c.text_base).a11y_hidden())
        .child(text(counts.to_uppercase()).font(display::eyebrow(k)).color(k.c.text_faint).truncate().a11y_hidden())
}

/// `one` for a single thing, `many` for any other number of them.
fn plural<'a>(count: usize, one: &'a str, many: &'a str) -> &'a str {
    if count == 1 { one } else { many }
}

/// The button that lists every message from `who`, quiet under their figures.
fn all_mail<H: ReaderHost>(who: &Address, k: &Kit) -> El {
    let email = who.email.clone();
    let first = who.display_name().split_whitespace().next().unwrap_or(&who.email).to_owned();
    Button::new(format!("All mail from {first}"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Regular)
        .trailing_with(|ink| icon(&icons::NEXT, space::MD - space::XS).color(ink))
        .help("Show every message from them")
        .on_press(move |host: &mut H| host.show_mail_from(&email))
        .build(k)
        .key("reader-profile-all")
        .w_full()
}

#[cfg(test)]
mod tests;
