//! The keys that move through what scrolls, a page at a time or to either end, as a browser's do.
//! They are no shortcut of anyone's to change.

use rune::{Key, KeyEvent, Tx};

use super::typed::is_bare;

/// Where such a key goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paging {
    /// A page further: Space and Page Down.
    Down,
    /// A page back: Shift+Space and Page Up.
    Up,
    /// To where it starts: Home.
    Start,
    /// To where it ends: End.
    End,
}

impl Paging {
    /// Where `event` goes, when it is one of these keys pressed on its own.
    pub fn of(event: &KeyEvent) -> Option<Self> {
        if !is_bare(event) {
            return None;
        }
        match (&event.key, event.mods.shift) {
            (Key::Text(typed), back) if typed == " " => Some(if back { Self::Up } else { Self::Down }),
            (Key::PageDown, false) => Some(Self::Down),
            (Key::PageUp, false) => Some(Self::Up),
            (Key::Home, false) => Some(Self::Start),
            (Key::End, false) => Some(Self::End),
            _ => None,
        }
    }

    /// Moves what scrolls by `key` there, at once.
    pub fn scroll(self, key: impl Into<String>, tx: &mut Tx) {
        match self {
            Self::Down => tx.scroll_page(key, 1),
            Self::Up => tx.scroll_page(key, -1),
            Self::Start => tx.scroll_to_y(key, 0.0),
            Self::End => tx.scroll_to_bottom_instant(key),
        }
    }
}

#[cfg(test)]
mod tests;
