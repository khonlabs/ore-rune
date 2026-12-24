//! A key press read as the key of a shortcut: the single key it types ([`typed_single`]), or the
//! chord it is ([`typed_chord`]), written as the tables write theirs, so a chord the person presses
//! to choose it is the chord that answers to that press from then on.

use rune::{Chord, ChordKey, ChordMod, Key, KeyEvent, KeyPlatform, Tx};

use super::latin;

/// The single key `event` types, the same key on every layout: none while a modifier besides Shift
/// is held.
pub fn typed_single(event: &KeyEvent, tx: &Tx) -> Option<char> {
    let Key::Text(typed) = &event.key else { return None };
    if is_held(event) {
        return None;
    }
    latin::shortcut_char(typed, tx.key_base(), tx.physical_key(), event.mods.shift)
}

/// The chord `event` is: its key as it is without Shift, on the person's layout or, where that
/// types another script, on a US keyboard, with what is held. None for a key no shortcut can have,
/// as a modifier alone, or one that types nothing Ore can name.
pub fn typed_chord(event: &KeyEvent, tx: &Tx) -> Option<Chord> {
    let key = match &event.key {
        Key::Text(typed) => {
            let mut typed = typed.chars();
            ChordKey::Char(key_of(typed.next().filter(|_| typed.next().is_none())?, tx)?)
        }
        Key::Command(typed) => ChordKey::Char(key_of(*typed, tx)?),
        Key::Enter => ChordKey::Enter,
        Key::Tab => ChordKey::Tab,
        Key::Escape => ChordKey::Escape,
        Key::Backspace => ChordKey::Backspace,
        Key::Delete => ChordKey::Delete,
        Key::Insert => ChordKey::Insert,
        Key::Home => ChordKey::Home,
        Key::End => ChordKey::End,
        Key::PageUp => ChordKey::PageUp,
        Key::PageDown => ChordKey::PageDown,
        Key::Left => ChordKey::Left,
        Key::Right => ChordKey::Right,
        Key::Up => ChordKey::Up,
        Key::Down => ChordKey::Down,
        Key::Function(number) => ChordKey::Function(*number),
        _ => return None,
    };
    let mods = event.mods;
    let mac = KeyPlatform::current() == KeyPlatform::Mac;
    // `cmd` is the platform's own: ⌘ on a Mac, Ctrl elsewhere, where Ctrl alone is it too.
    let held = [
        (ChordMod::Primary, mods.cmd || (mods.logo && mac) || (mods.ctrl && !mac)),
        (ChordMod::Ctrl, mods.ctrl && mac),
        (ChordMod::Super, mods.logo && !mac),
        (ChordMod::Alt, mods.alt),
        (ChordMod::Shift, mods.shift),
    ];
    Some(held.into_iter().filter(|(_, held)| *held).fold(Chord::new(key), |chord, (held, _)| chord.with(held)))
}

/// The character the key that typed `typed` is named by: what it types on its own.
fn key_of(typed: char, tx: &Tx) -> Option<char> {
    match tx.key_base() {
        Some(base) if base.is_ascii() => Some(base),
        Some(_) => match tx.physical_key().and_then(latin::us) {
            Some((plain, _)) => Some(plain),
            None => Some(typed).filter(char::is_ascii),
        },
        // A key with no layout behind it (a script's) is read by what it typed.
        None => Some(typed),
    }
}

/// Whether `event` is a key pressed on its own, or with Shift alone, that a field types or moves
/// its caret by: a function key does neither.
pub fn is_bare(event: &KeyEvent) -> bool {
    !is_held(event) && !matches!(event.key, Key::Function(_))
}

/// Whether a modifier that makes a key a command is held.
fn is_held(event: &KeyEvent) -> bool {
    let mods = event.mods;
    mods.cmd || mods.ctrl || mods.alt || mods.logo
}

/// Whether one press is both chords here: the same keys, or one names by what Shift types what the
/// other names by its key, as ⌘+ and ⇧⌘=.
pub(super) fn same_press(one: &Chord, other: &Chord) -> bool {
    by_its_key(one).same_keys(&by_its_key(other), KeyPlatform::current())
}

/// `chord`, its key named by what it types without Shift: ⇧⌘= for ⌘+.
fn by_its_key(chord: &Chord) -> Chord {
    let ChordKey::Char(typed) = chord.key() else { return *chord };
    let Some(plain) = latin::unshifted(typed) else { return *chord };
    let mods = [ChordMod::Primary, ChordMod::Ctrl, ChordMod::Alt, ChordMod::Super].into_iter();
    let held = mods.filter(|&held| chord.has(held));
    held.fold(Chord::new(ChordKey::Char(plain)).with(ChordMod::Shift), Chord::with)
}

#[cfg(test)]
mod tests;
