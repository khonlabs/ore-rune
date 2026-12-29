//! Older mail than the open scope's list shows, while its servers hold some, so that the list goes on
//! for as long as the person scrolls. It is asked for a batch at a time, far enough ahead ([`LEAD`]) to
//! be here before they are, by the date of what they come to ([`ask`]): several accounts' mail in one
//! list was each read back to a day of its own, and what one lacks lies among the rows, not after them.
//!
//! Scrolled faster than a server answers, the list goes on all the same: under the last row lie the
//! places of rows to come ([`Foot::Places`]), as tall as they will be, and what comes takes them where
//! they lie, moving nothing. Once some couldn't be had, the list ends in why, and a button that asks
//! again. An empty list asks at once. A search's results ask for none.

use std::borrow::Cow;

use ore_core::density::Density;
use ore_core::{ServerError, Timestamp};
use ore_ui::{Scheme, space, widgets};
use rune::{El, col, el, row};
use rune_kit::{Button, ControlSize, Kit};

use crate::row::face_size;
use crate::{MessageListHost, list, newer, row_height, rows};

/// How many rows past those on screen are to be here. A server answers for a batch of fifty in about
/// a second, in which a fling passes some forty rows: three batches, so that a fling meets mail, and
/// that what a long one uses up is made good while the person reads.
pub(crate) const LEAD: usize = 150;

/// How many places of rows to come follow the last row: more than a tall window shows at once, compact
/// ones too.
const PLACES: usize = 40;

/// Whether the open scope's servers hold older mail than its list shows, and how asking for it
/// stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OlderMail {
    /// None to ask for: each server gave all it holds of the scope, or none can be asked.
    None,
    /// Some waits on a server, or is being read: it comes as the person scrolls to it.
    Coming,
    /// It couldn't be read, for this reason: it is asked for again only when the person says, or once
    /// the server is back.
    Failed(ServerError),
}

/// Asks for the older mail that may be missing among the rows on screen and the [`LEAD`] after them. True
/// when it asked. A search's results ask for none, nor does a list yet to be laid out.
pub(crate) fn ask<H: MessageListHost>(host: &mut H) -> bool {
    if host.message_list().search.shown().is_some() {
        return false;
    }
    let rows = rows(host);
    let shown = host.message_list();
    if !rows.is_empty() && shown.seen_in != Some(list(host)) {
        return false;
    }
    let wanted: Option<Timestamp> = rows.get(shown.visible.end + LEAD).and_then(|row| newer::dated(host.store(), *row));
    host.load_older(wanted)
}

/// What follows the last message's row while the list shows the open scope's mail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Foot {
    /// Nothing: all there is is here.
    None,
    /// The places of rows to come.
    Places,
    /// Why older mail couldn't be had.
    Why,
}

impl Foot {
    pub(crate) fn of<H: MessageListHost>(host: &H) -> Self {
        match host.older_mail() {
            OlderMail::None => Self::None,
            OlderMail::Coming => Self::Places,
            OlderMail::Failed(_) => Self::Why,
        }
    }

    /// How many rows it takes.
    pub(crate) fn rows(self) -> usize {
        match self {
            Self::None => 0,
            Self::Places => PLACES,
            Self::Why => 1,
        }
    }

    /// The key of its row `index`.
    pub(crate) fn key(self, index: usize) -> Cow<'static, str> {
        match (self, index) {
            (Self::Why, _) => Cow::Borrowed(WHY),
            (_, 0) => Cow::Borrowed(FOOTER),
            (_, index) => Cow::Owned(format!("{FOOTER}-{index}")),
        }
    }
}

/// Row `index` of what follows the last message's ([`Foot`]): the place of a row to come, or why older
/// mail couldn't be had and a button that asks again.
pub(crate) fn footer<H: MessageListHost>(host: &H, index: usize, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    match host.older_mail() {
        OlderMail::None => el(),
        OlderMail::Coming => place(index, host.density(), k),
        OlderMail::Failed(why) => col()
            .w_full()
            .center()
            .px(space::MD)
            .py(space::MD)
            .gap(space::SM)
            .child(widgets::note(k, format!("Couldn’t load older messages. {why}")))
            .child(try_again::<H>(k)),
    }
}

/// How wide the lines of a place are, as shares of the row, from its first line down: a few of them in
/// turn, as no two messages say as much.
const LINES: [[f32; 3]; 4] = [[0.35, 0.65, 0.85], [0.25, 0.80, 0.70], [0.45, 0.55, 0.90], [0.30, 0.70, 0.60]];
/// How tall a line of a place is.
const LINE: f32 = space::SM;

/// The place of a row to come, laid out as the row will be: its face and its lines, in one quiet flat
/// colour, and still. The list holds no place where it lies, so that a message's row takes it there
/// instead of pushing it down. The first is read out as older mail on its way, the rest not at all.
fn place(index: usize, density: Density, k: &Kit) -> El {
    let ink = k.c.border_muted;
    let bar = |share: f32| el().w_frac(share).h(LINE).radius(LINE / 2.0).fill(ink);
    let shares = LINES[index % LINES.len()];
    let lines = match density {
        Density::Full => col().grow(1.0).min_w(0.0).gap(space::SM + space::XS).children(shares.map(bar)),
        Density::Compact => row().grow(1.0).min_w(0.0).gap(space::MD).children([bar(0.2), bar(shares[1] * 0.8)]),
    };
    let face = face_size(density);
    let place = row()
        .w_full()
        .h(row_height(density))
        .px(space::SM + space::XS)
        .gap(space::SM + space::XS)
        .center_y()
        .no_scroll_anchor()
        .child(el().w(face).h(face).radius(face / 2.0).fill(ink))
        .child(lines);
    if index == 0 { place.role("status").label(LOADING) } else { place.a11y_hidden() }
}

/// What an empty list shows while the servers hold older mail of its scope: a spinner while it is on
/// its way, and once it failed, why and a button that asks again. None when they hold none, and the
/// list is simply empty.
pub(crate) fn empty<H: MessageListHost>(host: &H, scheme: &Scheme) -> Option<El> {
    let k = &scheme.kit;
    let shown = match host.older_mail() {
        OlderMail::None => return None,
        OlderMail::Coming => col().w_full().h_full().center().child(widgets::loader(k, LOADING)),
        OlderMail::Failed(why) => {
            widgets::empty_state_with_actions(k, "Couldn’t Load Messages", &why.to_string(), try_again::<H>(k))
        }
    };
    Some(shown.key(FOOTER))
}

/// The key of the first place of a row to come, and an empty list's while older mail waits.
pub(crate) const FOOTER: &str = "message-older";

/// The key of the row that says why older mail couldn't be had: not a place's, whose height is known.
const WHY: &str = "message-older-failed";

/// What a screen reader hears of older mail on its way.
const LOADING: &str = "Loading older messages";

/// The button that asks the servers again for the older mail they couldn't give.
fn try_again<H: MessageListHost>(k: &Kit) -> El {
    Button::new("Try Again")
        .control_size(ControlSize::Small)
        .on_press(|host: &mut H| host.retry_older())
        .build(k)
        .key("message-older-again")
}
