//! The keys as the person has them: those Ore comes with (`shell::keys` and each feature's own
//! tables), but where they chose others in Settings, kept for the next launch.

use ore_ui::keys::{Change, Keyboard, Keymap};

use super::prefs::Preference;
use crate::{App, shell};

impl App {
    /// The keyboard as the person set it up, for whatever names a key.
    pub(crate) fn keyboard(&self) -> Keyboard<'_> {
        Keyboard { keymap: &self.keymap, single_keys: self.choices.single_keys }
    }

    /// Takes in `changes` to the shortcuts, made in Settings, together. Kept for the next launch.
    pub(crate) fn change_shortcuts(&mut self, changes: Vec<Change>) {
        for change in changes {
            self.keymap.change(change);
        }
        self.keep_shortcuts();
    }

    /// Gives every shortcut back the keys it comes with, the tabs' too while the window has none. Kept for
    /// the next launch.
    pub(crate) fn restore_shortcuts(&mut self) {
        self.keymap = Keymap::default();
        self.keep_shortcuts();
    }

    fn keep_shortcuts(&mut self) {
        self.settle_shortcuts();
        self.preferences.keep(Preference::Keymap(self.keymap.clone()));
    }

    /// Leaves each key to one shortcut: as Ore starts, which may come with one for something new that is
    /// the person's already, as they change one, and as they turn tabs, which have their own, on or off.
    pub(super) fn settle_shortcuts(&mut self) {
        self.keymap.settle(&shell::shortcuts_by_claim(self));
    }
}

#[cfg(test)]
mod tests;
