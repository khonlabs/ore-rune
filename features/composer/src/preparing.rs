//! A composer waiting for what it starts from: the message it answers, or a draft written elsewhere,
//! read from this device or, a while later, from its server. The person needn't wait to answer: the
//! field the keyboard goes to once the answer starts shows at once ([`Opened::ahead_field`]), and
//! what they type there is taken up as it starts ([`Writing::take_up`](crate::writing::Writing::take_up)).

use ore_ui::space;
use rune::{El, TextEdit, col, row};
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
    col()
        .key(id.key("preparing"))
        .w_full()
        .grow(1.0)
        .children(opened_for.ahead_field().map(|field| fields::ahead::<H>(id, field, &preparing.ahead, rows, k)))
        .child(rest)
}

#[cfg(test)]
mod tests;
