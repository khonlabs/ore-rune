//! What a field suggests as the person types in it, in a list that hangs from the field: people to
//! write to or invite, say. The field keeps the keyboard, so each of its keys goes to the list
//! first ([`ListKey`]), and the list only moves its highlight and shows it.

use rune::{Key, KeyEvent, TextEdit};
use rune_kit::PopupItem;

/// What is suggested, never nothing, one of it highlighted: the first, until the person moves on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestions<T> {
    found: Vec<T>,
    active: usize,
}

impl<T> Suggestions<T> {
    /// Suggests `found`; none when nothing was.
    pub fn of(found: Vec<T>) -> Option<Self> {
        (!found.is_empty()).then_some(Self { found, active: 0 })
    }

    pub fn found(&self) -> &[T] {
        &self.found
    }

    /// The one highlighted, which Return chooses.
    pub fn active(&self) -> &T {
        &self.found[self.active]
    }

    /// Where the one highlighted is among those [`found`](Self::found).
    pub fn active_at(&self) -> usize {
        self.active
    }

    /// Highlights the next one, or the one before; past either end, round to the other.
    pub fn step(&mut self, forward: bool) {
        let count = self.found.len();
        self.active = (self.active + if forward { 1 } else { count - 1 }) % count;
    }

    /// Highlights the one at `at`, while there is one there.
    pub fn highlight(&mut self, at: usize) {
        if at < self.found.len() {
            self.active = at;
        }
    }
}

/// What a key pressed in the field does to its list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKey {
    /// ↓ or ↑: the highlight moves.
    Move { forward: bool },
    /// Return: the one highlighted is chosen.
    Choose,
    /// Escape: the list goes away, until the next keystroke.
    Dismiss,
    /// Tab, or ⇧Tab (`back`): the keyboard leaves the field, unless the field has Tab choose.
    Tab { back: bool },
}

impl ListKey {
    /// What `ev` does to the list that hangs from `field`: none of a key that is the field's own,
    /// as every key is while a word is still being composed.
    pub fn of(field: &TextEdit, ev: &KeyEvent) -> Option<Self> {
        if field.preedit().is_some() || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
            return None;
        }
        match ev.key {
            Key::Down | Key::Up if !ev.mods.shift => Some(Self::Move { forward: ev.key == Key::Down }),
            Key::Enter if !ev.mods.shift => Some(Self::Choose),
            Key::Escape => Some(Self::Dismiss),
            Key::Tab => Some(Self::Tab { back: ev.mods.shift }),
            _ => None,
        }
    }
}

/// The row of a person suggested, by the name they go by, with their address beside it: the row's
/// own `id` in the list.
pub fn person(name: &str, email: &str) -> PopupItem {
    match name.trim() {
        "" => PopupItem::new(email, email),
        name => PopupItem::new(email, name).description(email),
    }
}

/// The key of the row `id` of the list keyed `list`, for a screen reader to read it from the field.
pub fn row_key(list: &str, id: &str) -> String {
    format!("{list}-option-{id}")
}

#[cfg(test)]
mod tests;
