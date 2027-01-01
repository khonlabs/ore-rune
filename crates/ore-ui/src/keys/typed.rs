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

/// The chord `event` is: its key by the one name Ore has for it ([`names`]), with what is held.
/// None for a key no shortcut can have, as a modifier alone, or one that types nothing Ore can
/// name.
pub fn typed_chord(event: &KeyEvent, tx: &Tx) -> Option<Chord> {
    let typed = match &event.key {
        Key::Text(typed) => {
            let mut typed = typed.chars();
            typed.next().filter(|_| typed.next().is_none())?
        }
        Key::Command(typed) => *typed,
        other => return key_that_types_nothing(other).map(|key| held_with(key, event)),
    };
    let chord = |name| held_with(ChordKey::Char(name), event);
    if is_read_by_place(event, tx) {
        return placed(tx).or(Some(typed).filter(char::is_ascii)).map(chord);
    }
    names(typed, event, tx).map(chord).find(|chord| chord.matches_tx(event, tx))
}

/// Whether `event` is a press of `chord`.
pub(super) fn is_press_of(chord: &Chord, event: &KeyEvent, tx: &Tx) -> bool {
    if is_read_by_place(event, tx) {
        return typed_chord(event, tx).is_some_and(|typed| same_press(chord, &typed));
    }
    chord.matches_tx(event, tx)
}

/// Whether the key of `event` is read by where it sits, its layout's script being another than Latin.
fn is_read_by_place(event: &KeyEvent, tx: &Tx) -> bool {
    matches!(event.key, Key::Text(_) | Key::Command(_)) && tx.key_base().is_some_and(latin::is_read_by_place)
}

/// What a US keyboard has in the place of the key pressed.
fn placed(tx: &Tx) -> Option<char> {
    tx.physical_key().and_then(latin::us).map(|(plain, _)| plain)
}

/// What the key that typed `typed` can be named by on a layout of Latin letters, the best first: what it types on
/// its own, then what a US keyboard has in its place, as no table of Ore's names é or ß, then what it typed.
/// Held with others, a key of the row of digits is its digit before all, whether that takes Shift or not:
/// it answers to it on every layout, so 1 and & would be two names for one key of a French one.
fn names(typed: char, event: &KeyEvent, tx: &Tx) -> impl Iterator<Item = char> {
    let (own, placed) = (tx.key_base(), placed(tx));
    let digits = [own, Some(typed), placed].into_iter().flatten().filter(char::is_ascii_digit);
    let digit = digits.take(if is_held(event) { 1 } else { 0 });
    digit.chain(own.filter(char::is_ascii)).chain(placed).chain([typed])
}

fn key_that_types_nothing(key: &Key) -> Option<ChordKey> {
    Some(match key {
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
    })
}

/// `key` with what `event` holds.
fn held_with(key: ChordKey, event: &KeyEvent) -> Chord {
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
    held.into_iter().filter(|(_, held)| *held).fold(Chord::new(key), |chord, (held, _)| chord.with(held))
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
