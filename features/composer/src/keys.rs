//! The expanded composer's keys, while the keyboard is anywhere in it, before its fields see them:
//! ⇧⌘D sends, ⇧⌘A attaches files, ⇧⌘⌫ discards the draft, and ⌥⌘1 to ⌥⌘4 go to To, Cc, Bcc and
//! Subject. Its fields keep every other key, ⌘⌫ deleting to the start of the line among them.

use ore_ui::keys::{Keys, Press, Shortcut};
use rune::{Chord, ChordKey, ChordMod, KeyEvent, Tx};

use crate::dock::ComposerId;
use crate::leaving::{ask_to_discard, send};
use crate::writing::Field;
use crate::{ComposerHost, files};

pub(crate) const SEND: Chord = command_shift(ChordKey::Char('d'));
pub(crate) const ATTACH: Chord = command_shift(ChordKey::Char('a'));
pub(crate) const DISCARD: Chord = command_shift(ChordKey::Backspace);

/// What the composer's keys do, and the keys, in the order Settings lists them.
const KEYS: [(Action, Keys); 7] = [
    (Action::Send, Keys::chords(&[SEND])),
    (Action::Attach, Keys::chords(&[ATTACH])),
    (Action::Discard, Keys::chords(&[DISCARD])),
    (Action::GoTo(Field::To), Keys::chords(&[command_option('1')])),
    (Action::GoTo(Field::Cc), Keys::chords(&[command_option('2')])),
    (Action::GoTo(Field::Bcc), Keys::chords(&[command_option('3')])),
    (Action::GoTo(Field::Subject), Keys::chords(&[command_option('4')])),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Send,
    Attach,
    Discard,
    GoTo(Field),
}

impl Action {
    /// What it does, as a list of shortcuts names it.
    fn title(self) -> &'static str {
        match self {
            Self::Send => "Send",
            Self::Attach => "Attach Files…",
            Self::Discard => "Discard Draft",
            Self::GoTo(Field::To) => "Go to To",
            Self::GoTo(Field::Cc) => "Go to Cc",
            Self::GoTo(Field::Bcc) => "Go to Bcc",
            Self::GoTo(Field::Subject) => "Go to Subject",
            Self::GoTo(Field::Body) => "Go to Message",
        }
    }
}

/// The composer's keys, as Settings lists them.
pub(crate) fn shortcuts() -> Vec<Shortcut> {
    KEYS.iter().map(|&(action, keys)| Shortcut { does: action.title(), keys }).collect()
}

/// Runs what `ev` asks of composer `id`. True when the key is one of its own, even held down: it
/// acts once, and the field the keyboard is in never sees the key.
pub(crate) fn on_key<H: ComposerHost>(host: &mut H, id: ComposerId, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(action) = action(ev, tx) else { return false };
    if tx.key_repeat() {
        return true;
    }
    match action {
        Action::Send => send(host, id),
        Action::Attach => files::choose::<H>(id, tx),
        Action::Discard => ask_to_discard(host, id),
        Action::GoTo(field) => {
            if let Some(writing) = host.dock_mut().writing_mut(id) {
                writing.focus(field);
            }
        }
    }
    true
}

fn action(event: &KeyEvent, tx: &Tx) -> Option<Action> {
    let press = Press { event, single: None };
    KEYS.iter().find(|(_, keys)| keys.matches(press, tx)).map(|&(action, _)| action)
}

/// ⇧⌘ and `key` on a Mac, Ctrl+Shift and `key` elsewhere.
const fn command_shift(key: ChordKey) -> Chord {
    Chord::new(key).with(ChordMod::Primary).with(ChordMod::Shift)
}

/// ⌥⌘ and `key` on a Mac, Ctrl+Alt and `key` elsewhere.
const fn command_option(key: char) -> Chord {
    Chord::new(ChordKey::Char(key)).with(ChordMod::Primary).with(ChordMod::Alt)
}
