//! The expanded composer's keys, while the keyboard is anywhere in it, before its fields see them:
//! ⇧⌘D sends, ⇧⌘A attaches files, ⇧⌘⌫ discards the draft, and ⌥⌘1 to ⌥⌘4 go to To, Cc, Bcc and
//! Subject. Its fields keep every other key, ⌘⌫ deleting to the start of the line among them.

use rune::{Chord, ChordKey, ChordMod, KeyEvent, Tx};

use crate::dock::ComposerId;
use crate::leaving::{ask_to_discard, send};
use crate::writing::Field;
use crate::{ComposerHost, files};

pub(crate) const SEND: Chord = command_shift(ChordKey::Char('d'));
pub(crate) const ATTACH: Chord = command_shift(ChordKey::Char('a'));
pub(crate) const DISCARD: Chord = command_shift(ChordKey::Backspace);
const GO_TO: [(Chord, Field); 4] = [
    (command_option('1'), Field::To),
    (command_option('2'), Field::Cc),
    (command_option('3'), Field::Bcc),
    (command_option('4'), Field::Subject),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Send,
    Attach,
    Discard,
    GoTo(Field),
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

fn action(ev: &KeyEvent, tx: &Tx) -> Option<Action> {
    let fixed = [(SEND, Action::Send), (ATTACH, Action::Attach), (DISCARD, Action::Discard)];
    let go_to = GO_TO.map(|(chord, field)| (chord, Action::GoTo(field)));
    fixed.into_iter().chain(go_to).find(|(chord, _)| chord.matches_tx(ev, tx)).map(|(_, action)| action)
}

/// ⇧⌘ and `key` on a Mac, Ctrl+Shift and `key` elsewhere.
const fn command_shift(key: ChordKey) -> Chord {
    Chord::new(key).with(ChordMod::Primary).with(ChordMod::Shift)
}

/// ⌥⌘ and `key` on a Mac, Ctrl+Alt and `key` elsewhere.
const fn command_option(key: char) -> Chord {
    Chord::new(ChordKey::Char(key)).with(ChordMod::Primary).with(ChordMod::Alt)
}
