//! Keyboard shortcuts: how the keyboard reaches an action ([`Keys`]), what a key press is to them
//! ([`Press`]), the first key of two that waits for the second ([`Lead`]), how a list of them reads ([`Shortcut`], [`ShortcutGroup`]), and how a menu offers
//! them ([`Offer`]). Each feature keeps one table of its actions and their keys; the window runs
//! presses through it, tooltips name its keys, Settings lists it and the menu bar offers it, so
//! the four never disagree.

use rune::{Chord, ChordKey, ChordMod, KeyEvent, KeyPlatform, Tx};

/// How the keyboard reaches an action: a single key, typed on its own (or after its `lead`, as
/// Gmail's g then i) while single-key shortcuts are on and nothing takes typing, and chords that
/// work whether or not they are. Tooltips and lists name the first chord.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys {
    /// The key typed just before the single key, when it takes two: g in g then i.
    pub lead: Option<char>,
    pub single: Option<char>,
    pub chords: &'static [Chord],
}

impl Keys {
    /// Only `key`, typed on its own.
    pub const fn single(key: char) -> Self {
        Self { lead: None, single: Some(key), chords: &[] }
    }

    /// Only `key` typed right after `lead`: g then i.
    pub const fn then(lead: char, key: char) -> Self {
        Self { lead: Some(lead), single: Some(key), chords: &[] }
    }

    /// Only `chords`.
    pub const fn chords(chords: &'static [Chord]) -> Self {
        Self { lead: None, single: None, chords }
    }

    /// These keys, and `chords` besides.
    pub const fn or(self, chords: &'static [Chord]) -> Self {
        Self { chords, ..self }
    }

    /// Whether `press` is one of these keys: its single key after the same lead, or none, or one
    /// of its chords.
    pub fn matches(&self, press: Press<'_>, tx: &Tx) -> bool {
        press.single.is_some_and(|typed| self.single == Some(typed) && self.lead == press.led)
            || self.chords.iter().any(|chord| chord.matches_tx(press.event, tx))
    }

    /// The key a tooltip or a menu item names: the single key while single-key shortcuts are on,
    /// after its lead when it has one, otherwise the first chord. Written as the platform writes
    /// it: ⇧I on a Mac and Shift+I elsewhere, as `rune_kit` buttons lay out a shortcut and menu
    /// items show one as given.
    pub fn hint(&self, single_keys: bool) -> Option<String> {
        let single = self.single.filter(|_| single_keys).map(|key| match self.lead {
            Some(lead) => format!("{} {}", single_chord(lead).label(), single_chord(key).label()),
            None => single_chord(key).label(),
        });
        single.or_else(|| self.chords.first().map(|chord| chord.label()))
    }

    /// The key a menu item shows beside it and answers to: the first chord. Never the single key,
    /// which the menu would take whether or not single-key shortcuts are on. A chord writes itself
    /// the way a shortcut reads ("mod+shift+r"), so every chord is one.
    pub fn menu_key(&self) -> Option<rune::Shortcut> {
        self.chords.first().and_then(|chord| chord.to_string().parse().ok())
    }
}

/// `chords` on a Mac, none elsewhere: Apple Mail's chords that hold ⌃ with ⌘, or ⌥⌘ with an
/// arrow. Elsewhere ⌘ is Ctrl too, so ⌃⌘A would come down to Ctrl+A, which selects all, and
/// Ctrl+Alt with an arrow is the desktop's own, to change workspace.
pub const fn on_mac(chords: &'static [Chord]) -> &'static [Chord] {
    mac_or(chords, &[])
}

/// `mac` on a Mac, `elsewhere` everywhere else: for an action whose Mac chord means something else
/// off it, as ⌥⌘→ moves to another workspace on Linux.
pub const fn mac_or(mac: &'static [Chord], elsewhere: &'static [Chord]) -> &'static [Chord] {
    match KeyPlatform::current() {
        KeyPlatform::Mac => mac,
        _ => elsewhere,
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
    /// The lead typed just before it, that waited for it ([`Lead`]): g, when this is the i of g
    /// then i.
    pub led: Option<char>,
}

impl<'a> Press<'a> {
    /// `event`, typing `single`, with no lead before it.
    pub fn new(event: &'a KeyEvent, single: Option<char>) -> Self {
        Self { event, single, led: None }
    }
}

/// How long a lead waits for the key after it, in seconds: Gmail's g then i is two quick keys.
pub const LEAD_WAIT: f64 = 1.5;

/// The first key of a two-key shortcut, while it waits for the second: g, before the i of g then
/// i. [`Lead::step`] reads each key press.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Lead {
    #[default]
    Idle,
    /// `key` was typed at `since`, the clock's seconds, and leads the next key typed by
    /// [`LEAD_WAIT`].
    Waiting { key: char, since: f64 },
}

/// What a key press is to a lead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Led {
    /// It is a lead, now waiting: the press is taken, and nothing else reads it.
    Waits,
    /// It goes on to the shortcuts, after `lead` (when one waited for it).
    Key { lead: Option<char> },
}

impl Lead {
    /// Reads a key press at `now`: `typed` is its single key (`None` for any other key, or while
    /// single keys don't apply), and `leads` tells which single keys lead others. A lead that
    /// waits leads the key after it, whatever that is, then lets go; one that waited too long
    /// leads nothing.
    pub fn step(&mut self, typed: Option<char>, now: f64, leads: impl Fn(char) -> bool) -> Led {
        let waiting = match *self {
            Self::Waiting { key, since } if now - since <= LEAD_WAIT => Some(key),
            Self::Waiting { .. } | Self::Idle => None,
        };
        match (waiting, typed) {
            (None, Some(key)) if leads(key) => {
                *self = Self::Waiting { key, since: now };
                Led::Waits
            }
            (lead, _) => {
                *self = Self::Idle;
                Led::Key { lead }
            }
        }
    }

    /// The key that waits, if one does at `now`.
    pub fn waiting(&self, now: f64) -> Option<char> {
        match *self {
            Self::Waiting { key, since } if now - since <= LEAD_WAIT => Some(key),
            Self::Waiting { .. } | Self::Idle => None,
        }
    }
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

/// A command as a menu offers it now: what it reads ("Flag", or "Unflag" once all are flagged),
/// the keys that run it too, and whether it would do anything. `command` is the feature's own,
/// for the app to hand back to it when the person picks the item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer<C> {
    pub command: C,
    pub title: &'static str,
    pub keys: Keys,
    pub enabled: bool,
}

#[cfg(test)]
mod tests;
