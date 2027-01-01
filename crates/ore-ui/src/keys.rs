//! Keyboard shortcuts: how the keyboard reaches an action ([`Keys`]), what a key press is to them
//! ([`Press`]), the first key of two that waits for the second ([`Lead`]), how a list of them reads
//! ([`Shortcut`], [`ShortcutGroup`]), and how a menu offers them ([`Offer`]). Each feature keeps one
//! table of its actions and the keys they come with ([`Binding`]); the window runs presses through
//! it, tooltips name its keys, Settings lists it and the menu bar offers it, each by the person's
//! own keys where they changed them ([`Keymap`]), so the four never disagree. One pressed over a web
//! page, which hears it in the window's place, is read as the window's ([`from_browser`]).

mod browser;
mod keymap;
mod latin;
mod paging;
mod typed;

use std::ops::Deref;

use rune::{Chord, ChordKey, ChordMod, KeyEvent, KeyPlatform, Tx};

pub use browser::from_browser;
pub use keymap::{Binding, Change, Keyboard, Keymap};
pub use latin::follow_input_source;
pub use paging::Paging;
pub use typed::{is_bare, typed_chord, typed_single};

/// How the keyboard reaches an action: a single key, typed on its own (or after its `lead`, as
/// Gmail's g then i) while single-key shortcuts are on and nothing takes typing, and chords that
/// work whether or not they are. Tooltips and lists name the first chord.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys {
    /// The key typed just before the single key, when it takes two: g in g then i.
    pub lead: Option<char>,
    pub single: Option<char>,
    pub chords: Chords,
}

impl Keys {
    /// No keys: the action is reached some other way.
    pub const NONE: Self = Self::chords(&[]);

    /// Only `key`, typed on its own.
    pub const fn single(key: char) -> Self {
        Self { single: Some(key), ..Self::NONE }
    }

    /// Only `key` typed right after `lead`: g then i.
    pub const fn then(lead: char, key: char) -> Self {
        Self { lead: Some(lead), single: Some(key), ..Self::NONE }
    }

    /// Only `chords`.
    pub const fn chords(chords: &[Chord]) -> Self {
        Self { lead: None, single: None, chords: Chords::new(chords) }
    }

    /// These keys, and `chords` besides.
    pub const fn or(self, chords: &[Chord]) -> Self {
        Self { chords: Chords::new(chords), ..self }
    }

    pub fn is_none(&self) -> bool {
        self.single.is_none() && self.chords.is_empty()
    }

    /// These keys but those `other` has too: the same single key after the same lead, a single key
    /// that leads the other's or that the other's leads, as g and g then i, which wait for each
    /// other; or a chord the same press types on this platform.
    pub fn without(&self, other: &Self) -> Self {
        let same_single = match (self.typed(), other.typed()) {
            ((Some(first), Some(second)), (Some(theirs), Some(then))) => (first, second) == (theirs, then),
            ((Some(first), _), (Some(theirs), _)) => first == theirs,
            _ => false,
        };
        self.less(same_single, &other.chords)
    }

    /// Those of these keys that `other` doesn't have as its own: unlike [`Self::without`], g is none of the
    /// keys of g then i.
    fn not_in(&self, other: &Self) -> Self {
        self.less(self.typed() == other.typed(), &other.chords)
    }

    /// These keys less their single key, when `single` says so, and the chords the same press types as
    /// one of `chords`.
    fn less(&self, single: bool, chords: &[Chord]) -> Self {
        let kept = |chord: &Chord| !chords.iter().any(|gone| typed::same_press(chord, gone));
        let chords = self.chords.iter().copied().filter(kept).collect();
        if single { Self { chords, ..Self::NONE } } else { Self { chords, ..*self } }
    }

    /// The one key typed on its own, or the two typed one after the other.
    fn typed(&self) -> (Option<char>, Option<char>) {
        match self.lead {
            Some(lead) => (Some(lead), self.single),
            None => (self.single, None),
        }
    }

    /// Whether a press can be one of these keys and one of `other`'s.
    pub fn shares(&self, other: &Self) -> bool {
        self.without(other) != *self
    }

    /// Whether `press` is one of these keys: its single key after the same lead, or none, or one
    /// of its chords.
    pub fn matches(&self, press: Press<'_>, tx: &Tx) -> bool {
        press.single.is_some_and(|typed| self.single == Some(typed) && self.lead == press.led)
            || self.chord_of(press.event, tx).is_some()
    }

    /// The chord of these keys that `event` is a press of.
    pub fn chord_of(&self, event: &KeyEvent, tx: &Tx) -> Option<Chord> {
        self.chords.iter().copied().find(|chord| typed::is_press_of(chord, event, tx))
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

/// The chords of a shortcut, first the one that tooltips, menus and lists name. They are few, and
/// held in place, so the keys a person chooses are as plain a value as those Ore comes with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chords {
    /// The chords, then [`Self::UNUSED`] in the places no chord takes.
    held: [Chord; Self::MOST],
    count: usize,
}

impl Chords {
    /// The most chords a shortcut has.
    pub const MOST: usize = 4;
    const UNUSED: Chord = Chord::new(ChordKey::Escape);

    /// `chords`, which are [`Self::MOST`] at most: a table with more doesn't compile.
    const fn new(chords: &[Chord]) -> Self {
        assert!(chords.len() <= Self::MOST, "a shortcut has too many chords");
        let mut held = [Self::UNUSED; Self::MOST];
        let mut at = 0;
        while at < chords.len() {
            held[at] = chords[at];
            at += 1;
        }
        Self { held, count: chords.len() }
    }
}

impl Deref for Chords {
    type Target = [Chord];

    fn deref(&self) -> &[Chord] {
        &self.held[..self.count]
    }
}

impl FromIterator<Chord> for Chords {
    /// The first [`Self::MOST`] of `chords`.
    fn from_iter<I: IntoIterator<Item = Chord>>(chords: I) -> Self {
        let mut held = [Self::UNUSED; Self::MOST];
        let mut count = 0;
        for (place, chord) in held.iter_mut().zip(chords) {
            *place = chord;
            count += 1;
        }
        Self { held, count }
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

/// Where in the window a shortcut's keys are read. Two read in one place can't have the same key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reads {
    /// While the mail shows.
    Mail,
    /// While the calendar shows.
    Calendar,
    /// While either does.
    Window,
    /// In a message being written, which floats over either: its keys are read before what they
    /// would type.
    Writing,
}

impl Reads {
    /// Whether a press can be read here and there.
    pub fn meets(self, other: Self) -> bool {
        !matches!((self, other), (Self::Mail, Self::Calendar) | (Self::Calendar, Self::Mail))
    }
}

/// What a shortcut does, and its keys: one line of a list of shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    /// The name its keys are kept under ([`Binding::name`]).
    pub name: &'static str,
    pub does: &'static str,
    /// The keys that do it now: its `own`, but those it gave up to another ([`Keymap::settle`]).
    pub keys: Keys,
    /// The keys it is to have: the person's for it, or those it comes with.
    pub own: Keys,
    /// The keys it comes with.
    pub built_in: Keys,
    pub reads: Reads,
    /// The name of a shortcut whose keys it may have as well, being the one read while both could
    /// be: New Event has New Message's while the calendar shows.
    pub over: Option<&'static str>,
}

impl Shortcut {
    /// Whether the person gave it keys of their own.
    pub fn is_changed(&self) -> bool {
        self.own != self.built_in
    }

    /// The keys the person put on it, which it didn't come with.
    pub fn put(&self) -> Keys {
        self.own.not_in(&self.built_in)
    }

    /// Whether a press of one of `keys`, were they this shortcut's, would be `other`'s too.
    pub fn clashes(&self, keys: &Keys, other: &Self) -> bool {
        self.meets(other) && keys.shares(&other.keys)
    }

    /// Whether one press could be this shortcut's and `other`'s, had they the same keys.
    fn meets(&self, other: &Self) -> bool {
        let apart = self.name == other.name || self.over == Some(other.name) || other.over == Some(self.name);
        !apart && self.reads.meets(other.reads)
    }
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
