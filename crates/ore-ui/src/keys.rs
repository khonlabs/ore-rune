//! Keyboard shortcuts: how the keyboard reaches an action ([`Keys`]), what a key press is to them
//! ([`Press`]), and how a list of them reads ([`Shortcut`], [`ShortcutGroup`]). Each feature keeps
//! one table of its actions and their keys; the window runs presses through it, tooltips name its
//! keys, and Settings lists it, so the three never disagree.

use rune::{Chord, ChordKey, ChordMod, KeyEvent, Tx};

/// How the keyboard reaches an action: a single key, typed on its own while single-key shortcuts
/// are on and nothing takes typing, and chords that work whether or not they are. Tooltips and
/// lists name the first chord.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys {
    pub single: Option<char>,
    pub chords: &'static [Chord],
}

impl Keys {
    /// Only `key`, typed on its own.
    pub const fn single(key: char) -> Self {
        Self { single: Some(key), chords: &[] }
    }

    /// Only `chords`.
    pub const fn chords(chords: &'static [Chord]) -> Self {
        Self { single: None, chords }
    }

    /// These keys, and `chords` besides.
    pub const fn or(self, chords: &'static [Chord]) -> Self {
        Self { single: self.single, chords }
    }

    /// Whether `press` is one of these keys.
    pub fn matches(&self, press: Press<'_>, tx: &Tx) -> bool {
        press.single.is_some_and(|typed| self.single == Some(typed))
            || self.chords.iter().any(|chord| chord.matches_tx(press.event, tx))
    }

    /// The key a tooltip names: the single key while single-key shortcuts are on, otherwise the
    /// first chord. Written as `rune_kit` buttons read a shortcut, which they lay out for the
    /// platform: "shift+i" reads ⇧I on a Mac and Shift+I elsewhere.
    pub fn hint(&self, single_keys: bool) -> Option<String> {
        let single = self.single.filter(|_| single_keys).map(single_chord);
        single.or_else(|| self.chords.first().copied()).map(|chord| chord.to_string())
    }
}

/// The chord typing `key` on its own is: a capital is typed with Shift ("I" is ⇧I).
pub fn single_chord(key: char) -> Chord {
    let chord = Chord::new(ChordKey::Char(key));
    if key.is_uppercase() { chord.with(ChordMod::Shift) } else { chord }
}

/// A key press, as shortcuts read it.
#[derive(Clone, Copy, Debug)]
pub struct Press<'a> {
    pub event: &'a KeyEvent,
    /// The single key it types, the same key on every keyboard layout; `None` while single keys
    /// don't apply: the person turned them off, or something takes typing.
    pub single: Option<char>,
}

/// What a shortcut does, and its keys: one line of a list of shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub does: &'static str,
    pub keys: Keys,
}

/// Shortcuts that belong together, under a title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutGroup {
    pub title: &'static str,
    pub shortcuts: Vec<Shortcut>,
}

#[cfg(test)]
mod tests;
