//! The keys as the person has them: each table's own ([`Binding`]) but where they chose others
//! ([`Keymap`]). A choice is kept by the shortcut's name and in the terms a settings file reads
//! back ([`Keymap::written`]), so it outlasts the action being moved, retitled or given other keys
//! to come with.

use std::collections::BTreeMap;

use rune::Tx;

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

/// The keys the person changed, by the names of their shortcuts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keymap {
    changed: BTreeMap<String, Keys>,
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
    /// The keys of `binding`: the person's own, or those it comes with.
    pub fn keys<C>(&self, binding: &Binding<C>) -> Keys {
        self.changed.get(binding.name).copied().unwrap_or(binding.keys)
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
        Shortcut { name: binding.name, does, keys: self.keys(binding), built_in: binding.keys, reads, over: None }
    }

    pub fn change(&mut self, change: Change) {
        match change.keys {
            Some(keys) => self.changed.insert(change.name.to_owned(), keys),
            None => self.changed.remove(change.name),
        };
    }

    /// Takes from each of `shortcuts` the person never changed the keys they gave to another: Ore
    /// may come with a key for something new that is already theirs, and theirs stays.
    pub fn give_way(&mut self, shortcuts: &[Shortcut]) {
        let (theirs, built_in): (Vec<&Shortcut>, Vec<&Shortcut>) =
            shortcuts.iter().partition(|shortcut| self.changed.contains_key(shortcut.name));
        for shortcut in built_in {
            let clashing = theirs.iter().filter(|chosen| chosen.clashes(&chosen.keys, shortcut));
            let left = clashing.fold(shortcut.keys, |left, chosen| left.without(&chosen.keys));
            self.change(Change::new(shortcut, left));
        }
    }

    /// What the person changed, for a settings file: the keys of each shortcut by its name, each as
    /// it is typed ("e", "g i", "mod+shift+r"), none for one they took every key from.
    pub fn written(&self) -> BTreeMap<&str, Vec<String>> {
        self.changed.iter().map(|(name, keys)| (name.as_str(), write(keys))).collect()
    }

    /// What was kept as [`Self::written`] writes it. A shortcut with a key that doesn't read has
    /// those it comes with.
    pub fn read(kept: BTreeMap<String, Vec<String>>) -> Self {
        let read = |(name, keys): (String, Vec<String>)| Some((name, read(&keys)?));
        Self { changed: kept.into_iter().filter_map(read).collect() }
    }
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
