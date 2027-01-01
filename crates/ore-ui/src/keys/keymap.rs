//! The keys as the person has them: each table's own ([`Binding`]) but where they chose others, less
//! what a shortcut gives up because they put it on another ([`Keymap`]). A choice is kept by the
//! shortcut's name and in the terms a settings file reads back ([`Keymap::written`]), so it outlasts
//! the action being moved, retitled or given other keys to come with. What gives way to it is worked
//! out from the choices and never kept ([`Keymap::settle`]), so it comes back with them.

use std::collections::BTreeMap;

use rune::Tx;
use rune::prefs::FromPrefsValue;
use rune::rune_json::Value;

use super::{Chords, Keys, Press, Reads, Shortcut};

/// One line of a feature's table of keys.
#[derive(Clone, Copy, Debug)]
pub struct Binding<C> {
    /// The name the person's own keys for it are kept under. Never changed: what an earlier Ore kept
    /// reads by it.
    pub name: &'static str,
    /// What its keys do.
    pub command: C,
    /// The keys it comes with.
    pub keys: Keys,
}

impl<C: Copy> Binding<C> {
    pub const fn new(name: &'static str, command: C, keys: Keys) -> Self {
        Self { name, command, keys }
    }
}

/// The keys of every shortcut, each by its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keymap {
    /// The person's own, where they changed them.
    chosen: BTreeMap<String, Keys>,
    /// What a settings file holds that this Ore can't read as keys, a newer one's say: as it stands
    /// there, to be written back.
    unread: BTreeMap<String, Value>,
    /// What is left to each shortcut that gave keys up to another.
    left: BTreeMap<&'static str, Keys>,
}

/// New keys for the shortcut kept as `name`: none to give it back the ones it comes with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub name: &'static str,
    pub keys: Option<Keys>,
}

impl Change {
    /// `shortcut` with `keys` from now on.
    pub fn new(shortcut: &Shortcut, keys: Keys) -> Self {
        Self { name: shortcut.name, keys: (keys != shortcut.built_in).then_some(keys) }
    }
}

impl Keymap {
    /// The keys of `binding`: the person's own, or those it comes with, but what it gave up.
    pub fn keys<C>(&self, binding: &Binding<C>) -> Keys {
        self.left.get(binding.name).copied().unwrap_or_else(|| self.own(binding))
    }

    fn own<C>(&self, binding: &Binding<C>) -> Keys {
        self.chosen.get(binding.name).copied().unwrap_or(binding.keys)
    }

    /// Whether the person changed any keys.
    pub fn is_changed(&self) -> bool {
        !self.chosen.is_empty()
    }

    /// What the first of `bindings` that `press` is a key of does.
    pub fn find<'b, C: Copy + 'b>(
        &self,
        bindings: impl IntoIterator<Item = &'b Binding<C>>,
        press: Press<'_>,
        tx: &Tx,
    ) -> Option<C> {
        bindings.into_iter().find(|binding| self.keys(binding).matches(press, tx)).map(|binding| binding.command)
    }

    /// Whether `key` is the first of the two keys of any of `bindings`: g, of g then i.
    pub fn leads<'b, C: 'b>(&self, bindings: impl IntoIterator<Item = &'b Binding<C>>, key: char) -> bool {
        bindings.into_iter().any(|binding| self.keys(binding).lead == Some(key))
    }

    /// `binding` as a line of a list of shortcuts, which says it `does` and is read where `reads`
    /// says.
    pub fn shortcut<C>(&self, binding: &Binding<C>, does: &'static str, reads: Reads) -> Shortcut {
        Shortcut {
            name: binding.name,
            does,
            keys: self.keys(binding),
            own: self.own(binding),
            built_in: binding.keys,
            reads,
            over: None,
        }
    }

    /// Takes in `change`. [`Self::settle`] is to follow, once every change made with it is in.
    pub fn change(&mut self, change: Change) {
        match change.keys {
            Some(keys) => self.chosen.insert(change.name.to_owned(), keys),
            None => self.chosen.remove(change.name),
        };
        self.unread.remove(change.name);
    }

    /// Works out which of `shortcuts` has each key, so that no press is ever two's: one the person put on a
    /// shortcut is gone from every other it would be read with. A key they put on two, as they can while
    /// one of them isn't listed, is the first's. To be told every shortcut that works, each time one
    /// changes or others come to work.
    pub fn settle(&mut self, shortcuts: &[Shortcut]) {
        let mut put: Vec<(&Shortcut, Keys)> = Vec::new();
        for shortcut in shortcuts {
            let keys = left_to(shortcut, shortcut.put(), &put);
            put.push((shortcut, keys));
        }
        let left = shortcuts.iter().map(|shortcut| (shortcut, left_to(shortcut, shortcut.own, &put)));
        let less = left.filter(|(shortcut, keys)| *keys != shortcut.own);
        self.left = less.map(|(shortcut, keys)| (shortcut.name, keys)).collect();
    }

    /// What the person changed, for a settings file: the keys of each shortcut by its name, each as
    /// it is typed ("e", "g i", "mod+shift+r"), none for one they took every key from, and what the
    /// file held that didn't read.
    pub fn written(&self) -> BTreeMap<&str, Value> {
        let chosen = self.chosen.iter().map(|(name, keys)| (name.as_str(), Value::from(write(keys))));
        let unread = self.unread.iter().map(|(name, written)| (name.as_str(), written.clone()));
        chosen.chain(unread).collect()
    }

    /// What was kept as [`Self::written`] writes it. A shortcut whose keys don't read has those it
    /// comes with.
    pub fn read(kept: BTreeMap<String, Value>) -> Self {
        let mut keymap = Self::default();
        for (name, written) in kept {
            match Vec::from_prefs_value(&written).and_then(|keys: Vec<String>| read(&keys)) {
                Some(keys) => {
                    keymap.chosen.insert(name, keys);
                }
                None => {
                    keymap.unread.insert(name, written);
                }
            }
        }
        keymap
    }
}

/// What is left of `keys`, of `shortcut`, once those `put` on the others it is read with are gone.
fn left_to(shortcut: &Shortcut, keys: Keys, put: &[(&Shortcut, Keys)]) -> Keys {
    let others = put.iter().filter(|(other, _)| shortcut.meets(other));
    others.fold(keys, |left, (_, theirs)| left.without(theirs))
}

fn write(keys: &Keys) -> Vec<String> {
    let single = keys.single.map(|single| match keys.lead {
        Some(lead) => format!("{lead} {single}"),
        None => single.to_string(),
    });
    single.into_iter().chain(keys.chords.iter().map(ToString::to_string)).collect()
}

fn read(written: &[String]) -> Option<Keys> {
    let mut keys = Keys::NONE;
    let mut chords = Vec::new();
    for key in written {
        match *key.chars().collect::<Vec<_>>() {
            [single] if keys.single.is_none() => keys.single = Some(single),
            [lead, ' ', single] if keys.single.is_none() => (keys.lead, keys.single) = (Some(lead), Some(single)),
            _ => chords.push(key.parse().ok()?),
        }
    }
    (chords.len() <= Chords::MOST).then(|| Keys { chords: chords.into_iter().collect(), ..keys })
}

/// The keyboard as the person set it up, for tooltips and menus to name its keys.
#[derive(Clone, Copy, Debug)]
pub struct Keyboard<'a> {
    pub keymap: &'a Keymap,
    /// Whether single keys act.
    pub single_keys: bool,
}

impl Keyboard<'_> {
    /// The key a tooltip or a menu item names for `binding` ([`Keys::hint`]).
    pub fn hint<C>(&self, binding: &Binding<C>) -> Option<String> {
        self.keymap.keys(binding).hint(self.single_keys)
    }
}

#[cfg(test)]
mod tests;
