//! A composer waiting for what it starts from: the message it answers, or a draft written elsewhere,
//! read from this device or, a while later, from its server. The person needn't wait to answer: the
//! field the keyboard goes to once the answer starts shows at once ([`Opened::ahead_field`]), and
//! what they type there is taken up as it starts ([`Writing::take_up`](crate::writing::Writing::take_up)).
//! A draft has no such field, its own words not being there to write among: the place they come to
//! has the keyboard meanwhile, so that what is typed acts on none of the mail behind it.

use ore_ui::space;
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, row};
use rune_kit::{Kit, Loader};

use crate::dock::{ComposerId, Opened};
use crate::{ComposerHost, fields};

/// What a composer that waits has so far.
#[derive(Clone, Debug, Default)]
pub(crate) struct Preparing {
    /// What its message starts out saying, written for the person: nothing, mostly.
    pub(crate) saying: String,
    /// What the person types ahead.
    pub(crate) ahead: TextEdit,
}

impl Preparing {
    pub(crate) fn saying(saying: String) -> Self {
        Self { saying, ahead: TextEdit::default() }
    }

    /// Whether anything is written in it, by the person or for them.
    pub(crate) fn says_anything(&self) -> bool {
        !self.saying.is_empty() || !self.ahead.text.trim().is_empty()
    }
}

/// Composer `id` while it waits, opened for `opened_for`: the field typed in, if there is one, the
/// message `rows` lines tall at the least, over the sign that the rest is on its way.
pub(crate) fn view<H: ComposerHost>(
    id: ComposerId,
    opened_for: Opened,
    preparing: &Preparing,
    rows: usize,
    k: &Kit,
) -> El {
    let rest = row().w_full().grow(1.0).center().padding(space::MD).child(Loader::new().size(20.0).build(k));
    let waiting = col().key(id.key("preparing")).w_full().grow(1.0);
    match opened_for.ahead_field() {
        Some(field) => waiting.child(fields::ahead::<H>(id, field, &preparing.ahead, rows, k)).child(rest),
        None => waiting.child(held::<H>(id, rest)),
    }
}

/// `place`, where composer `id`'s words will be, with the keyboard until they are: what is typed there
/// goes nowhere. Tab moves on, and chords are the window's.
fn held<H: ComposerHost>(id: ComposerId, place: El) -> El {
    let key = id.key("opening");
    place
        .key(key.clone())
        .role("group")
        .label("Opening Draft")
        .focusable(true)
        .on_mount(move |_: &mut H, tx: &mut Tx| tx.focus(key.as_str(), false))
        .on_key(|_: &mut H, ev: &KeyEvent, _: &mut Tx| !(ev.mods.cmd || ev.mods.ctrl || ev.key == Key::Tab))
        .on_focus_change(move |host: &mut H, focused, _: &mut Tx| host.dock_mut().ahead_mut(id).focused = focused)
}

#[cfg(test)]
mod tests;
