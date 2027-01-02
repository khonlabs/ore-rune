//! Add Account before the person has said whose mail it is: the mail most people have on a tile each, the
//! other providers whose servers Ore knows in two columns below, and last any other server.

use ore_core::adding::Offer;
use ore_ui::{space, surface};
use rune::{Align, El, col, el, row, text};
use rune_kit::Kit;

use crate::{AccountsHost, add, offers, provider};

/// The mark on a tile, and the one beside a name in the columns.
const TILE_MARK: f32 = 5.0 * space::GRID;
const LISTED_MARK: f32 = 3.5 * space::GRID;
/// How many columns the other providers stand in.
const COLUMNS: usize = 2;

/// The providers to choose among, as far as `host` can add their mail.
pub(crate) fn view<H: AccountsHost>(host: &H, k: &Kit) -> El {
    let tiles = row().w_full().gap(space::SM).children(offers(host).into_iter().map(|offer| tile::<H>(k, offer)));
    let presets: Vec<Offer> = Offer::presets().collect();
    let columns = presets
        .chunks(COLUMNS)
        .map(|pair| row().w_full().gap(space::SM).children(pair.iter().map(|&offer| listed::<H>(k, offer))));
    let other = provider::Choice::of(Offer::OTHER).row::<H>(k, [k.radius.md - surface::LINE; 4]).key(key(Offer::OTHER));
    col()
        .w_full()
        .gap(space::MD)
        .child(tiles)
        .child(apart(k, "or another provider"))
        .child(col().w_full().children(columns))
        .child(col().w_full().radius(k.radius.md).border(surface::LINE, surface::hairline(k)).child(other))
        .key("account-sheet-providers")
}

/// One of the mails most people have: its mark over its name.
fn tile<H: AccountsHost>(k: &Kit, offer: Offer) -> El {
    let tile = col()
        .grow(1.0)
        .w(0.0)
        .gap(space::SM)
        .py(space::MD)
        .items_center()
        .radius(k.radius.md)
        .border(surface::LINE, surface::hairline(k))
        .child(provider::mark(k, offer, TILE_MARK))
        .child(text(offer.name()).font(k.ty.ui_medium).color(k.c.text_base).align(Align::Center).truncate());
    chosen_by::<H>(k, tile, offer)
}

/// One of the other providers: its name beside its mark.
fn listed<H: AccountsHost>(k: &Kit, offer: Offer) -> El {
    let listed = row()
        .grow(1.0)
        .w(0.0)
        .gap(space::SM + space::XS)
        .padding(space::XS + space::XS / 2.0)
        .center_y()
        .radius(k.radius.sm)
        .child(provider::mark(k, offer, LISTED_MARK))
        .child(text(offer.name()).font(k.ty.ui).color(k.c.text_base).truncate());
    chosen_by::<H>(k, listed, offer)
}

/// `choice`, which goes on to the form of `offer` when it is pressed.
fn chosen_by<H: AccountsHost>(k: &Kit, choice: El, offer: Offer) -> El {
    let choice = choice
        .focusable(true)
        .press_on_return()
        .role("button")
        .label(format!("{}, {}", offer.name(), provider::covers(offer)))
        .on_press(move |host: &mut H| add(host, offer))
        .key(key(offer));
    k.interactive(choice)
}

/// A line across the column, `says` in its middle.
pub(crate) fn apart(k: &Kit, says: &'static str) -> El {
    let line = || el().h(surface::LINE).grow(1.0).fill(surface::hairline(k));
    row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(line())
        .child(text(says).font(k.ty.caption()).color(k.c.text_faint))
        .child(line())
}

/// The element key of what goes on to the form of `offer`.
pub(crate) fn key(offer: Offer) -> String {
    format!("account-sheet-add-{}", provider::slug(offer))
}
