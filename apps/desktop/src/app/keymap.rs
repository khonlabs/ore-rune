//! The keys as the person has them: those Ore comes with (`shell::keys` and each feature's own
//! tables), but where they chose others in Settings, kept for the next launch.

use ore_ui::keys::{Change, Keyboard, Shortcut};

use super::prefs::Preference;
use crate::{App, shell};

impl App {
    /// The keyboard as the person set it up, for whatever names a key.
    pub(crate) fn keyboard(&self) -> Keyboard<'_> {
        Keyboard { keymap: &self.keymap, single_keys: self.choices.single_keys }
    }

    /// Takes in `changes` to the shortcuts, made in Settings, together: a key that goes from one to
    /// another is never both's. Kept for the next launch.
    pub(crate) fn change_shortcuts(&mut self, changes: Vec<Change>) {
        for change in changes {
            self.keymap.change(change);
        }
        self.preferences.keep(Preference::Keymap(self.keymap.clone()));
    }

    /// Has the shortcuts the person never changed give up the keys they gave to others: as Ore
    /// starts, one new since they chose; as they turn tabs on, the tabs'.
    pub(super) fn give_way_to_chosen_keys(&mut self) {
        let listed: Vec<Shortcut> = shell::shortcuts(self).into_iter().flat_map(|group| group.shortcuts).collect();
        self.keymap.give_way(&listed);
    }
}

#[cfg(test)]
mod tests;
