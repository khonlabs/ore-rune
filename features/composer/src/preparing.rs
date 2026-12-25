//! A composer waiting for what it starts from: the message it answers, or a draft written elsewhere,
//! read from this device or, a while later, from its server. The person needn't wait to answer: the
//! field the keyboard goes to once the answer starts shows at once ([`Opened::ahead_field`]), and
//! what they type there is taken up as it starts ([`Writing::take_up`](crate::writing::Writing::take_up)).
//! What a reply says is kept in Drafts meanwhile as anything written is, as the draft it goes on as, but
//! without what it quotes ([`start::ahead`](crate::start::ahead)): the server it is read from may take a
//! while, or never answer.
//! A draft has no such field, its own words not being there to write among: the place they come to
//! has the keyboard meanwhile, so that what is typed acts on none of the mail behind it. Files dropped on
//! any of them, and pictures pasted, wait with it, and go in as it starts.

use std::path::PathBuf;

use ore_core::{DraftId, DraftVersion, MessageId, OutgoingAttachment, filename};
use ore_ui::space;
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, row};
use rune_kit::{Kit, Loader};

use crate::autosave::{Effect, Event, Saving};
use crate::dock::{ComposerId, Opened};
use crate::files::Place;
use crate::{ComposerHost, fields};

/// What a composer that waits has so far.
#[derive(Debug)]
pub(crate) struct Preparing {
    /// The draft it will write, which what is typed ahead is kept as already.
    pub(crate) draft: DraftId,
    /// The message that is filed as in Drafts, once it was kept.
    pub(crate) filed: Option<MessageId>,
    pub(crate) saving: Saving,
    /// What its message starts out saying, written for the person: nothing, mostly.
    pub(crate) saying: String,
    /// Which version of the draft it takes up its server had when it was asked for, where a server says.
    pub(crate) version: Option<DraftVersion>,
    /// What the person types ahead.
    pub(crate) ahead: TextEdit,
    /// What the person attached ahead, in the order they did.
    pub(crate) given: Vec<Given>,
}

/// Something the person gave a composer before it started, to go where its place says once it does.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Given {
    /// A file, to be read then.
    File(PathBuf, Place),
    /// A picture they pasted.
    Picture(OutgoingAttachment, Place),
}

impl Given {
    /// Whether it will be attached, rather than set among the words.
    pub(crate) fn attaches(&self) -> bool {
        let (Self::File(_, place) | Self::Picture(_, place)) = self;
        place.attaches(&self.name())
    }

    /// Its name, which shows while it waits.
    pub(crate) fn name(&self) -> String {
        match self {
            Self::File(path, _) => filename::of_path(path),
            Self::Picture(picture, _) => picture.name.clone(),
        }
    }
}

impl Preparing {
    pub(crate) fn new(draft: DraftId) -> Self {
        Self {
            draft,
            filed: None,
            saving: Saving::Saved,
            saying: String::new(),
            version: None,
            ahead: TextEdit::default(),
            given: Vec::new(),
        }
    }

    /// The person leaves it, its composer closing or the app to quit: whether to keep what it holds now.
    pub(crate) fn set_down(&mut self) -> Effect {
        let finished = self.ahead.finish_composition();
        self.saving.step(if finished { Event::Changed } else { Event::Leave })
    }

    /// Whether it holds anything of the person's own: written in it, by them or for them, or attached.
    pub(crate) fn holds_theirs(&self) -> bool {
        !self.saying.is_empty() || !self.ahead.text.trim().is_empty() || !self.given.is_empty()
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
        None => waiting.child(held::<H>(id, typed_in(id, opened_for), rest)),
    }
}

/// The key of what has the keyboard in composer `id`, opened for `opened_for`, while it waits.
pub(crate) fn typed_in(id: ComposerId, opened_for: Opened) -> String {
    opened_for.ahead_field().map_or_else(|| id.key("opening"), |field| id.key(fields::key(field)))
}

/// `place`, keyed `key`, where composer `id`'s words will be, with the keyboard until they are: what is typed
/// there goes nowhere. Tab moves on, and chords are the window's.
fn held<H: ComposerHost>(id: ComposerId, key: String, place: El) -> El {
    place
        .key(key.clone())
        .role("group")
        .label("Opening Draft")
        .focusable(true)
        .on_mount(move |_: &mut H, tx: &mut Tx| tx.focus(key.as_str(), false))
        .on_key(|_: &mut H, ev: &KeyEvent, _: &mut Tx| !(ev.mods.cmd || ev.mods.ctrl || ev.key == Key::Tab))
        .on_focus_change(move |host: &mut H, focused, _: &mut Tx| {
            if let Some(ahead) = host.dock_mut().ahead_mut(id) {
                ahead.focused = focused;
            }
        })
}

#[cfg(test)]
mod tests;
