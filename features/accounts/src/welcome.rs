//! The window before Ore has any account: a welcome, and a button to add each kind of account.

use ore_core::adding::{Kind, Offer, Service};
use ore_ui::{Scheme, icons, space};
use rune::{Align, El, TextStyle, col, el, icon, text};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{AccountsHost, add, offers};

/// The tile the welcome's mark sits on.
const TILE: f32 = 9.0 * space::GRID;
/// The mark on it.
const MARK: f32 = 5.0 * space::GRID;
/// The welcome's own words: a title over the window, larger than any other.
const TITLE: (f32, f32) = (22.0, 28.0);
/// Each button's width: one column of them, the longest name and room around it.
const BUTTON_WIDTH: f32 = 30.0 * space::GRID;

/// The welcome, filling what it is laid in.
pub fn view<H: AccountsHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let tile = el()
        .size(TILE, TILE)
        .radius(space::MD)
        .fill(k.c.layer_02)
        .center()
        .a11y_hidden()
        .child(icon(&icons::INBOX, MARK).color(k.c.icon_accent));
    let title = TextStyle { size: TITLE.0, line_height: TITLE.1, ..k.ty.body_medium };
    let words = col()
        .gap(space::SM)
        .items_center()
        .child(text("Welcome to Ore").font(title).color(k.c.text_base).align(Align::Center))
        .child(text("Add an account to get started.").font(k.ty.ui).color(k.c.text_muted).align(Align::Center));
    let buttons = col().gap(space::SM).items_center().children(offers(host).into_iter().map(|offer| {
        let variant = if offer == Offer::default() { ButtonVariant::Submit } else { ButtonVariant::Neutral };
        Button::new(offer.name())
            .variant(variant)
            .control_size(ControlSize::Large)
            .on_press(move |host: &mut H| add(host, offer))
            .build(k)
            .w(BUTTON_WIDTH)
            .key(key(offer))
    }));
    col()
        .key("welcome")
        .w_full()
        .h_full()
        .center()
        .gap(space::XL)
        .padding(space::XL)
        .child(tile)
        .child(words)
        .child(buttons)
}

/// The element key of the button that adds what is offered.
pub(crate) fn key(offer: Offer) -> &'static str {
    match offer {
        Offer::Password(Kind::Icloud) => "welcome-add-icloud",
        Offer::Web(Service::Google) => "welcome-add-gmail",
        Offer::Web(Service::Microsoft) => "welcome-add-outlook",
        Offer::Password(Kind::Imap) => "welcome-add-imap",
    }
}
