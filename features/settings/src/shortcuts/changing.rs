//! Changing a shortcut's keys: the person presses its line and then its new keys, and is asked first
//! where another shortcut has them ([`Changing::step`]). A key on its own takes the place of the
//! shortcut's single key, keys held together that of its chords, so each is changed without losing
//! the other. What they come with gives way by itself to what the person puts on another
//! ([`ore_ui::keys::Keymap::settle`]); only a key they put there themselves is taken by a change.

use ore_ui::keys::{Change, Keys, Reads, Shortcut, is_bare, typed_chord, typed_single};
use rune::{Chord, ChordKey, ChordMod, KeyEvent, KeyPlatform, Tx};

/// Where changing the shortcuts stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Changing {
    #[default]
    Idle,
    /// Shortcut `name` waits for its new keys, `heard` what was typed of them.
    Recording { name: &'static str, heard: Heard },
    /// The keys it is to have are another's: the person says whether they go to it.
    Asking(Taking),
    /// They say whether every shortcut goes back to the keys it comes with.
    RestoringAll,
}

/// What was typed since a shortcut waits for its keys, that didn't make any yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    Nothing,
    /// The first key of two, as Gmail's g: it waits for the second.
    Lead(char),
    /// Keys it can't have.
    Refused(Refusal),
}

/// Why keys can't be a shortcut's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// A key on its own, while the person has those off.
    SingleKeysOff,
    /// A key on its own, for what is done while writing: it types into the message, or moves in it.
    Types,
    /// Space: it presses what the keyboard is on.
    Presses,
    /// The system's, or the text's in every app: Quit, Copy.
    Kept(Chord),
}

/// Keys that would go to one shortcut from others.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Taking {
    /// The shortcut that would have them.
    pub(crate) name: &'static str,
    /// Whether it is to have back those it comes with, not new ones.
    pub(crate) restoring: bool,
    /// The keys the others would lose.
    pub(crate) keys: Keys,
    /// The shortcuts that have them now.
    pub(crate) from: Vec<&'static str>,
    changes: Vec<Change>,
}

/// What the person does on the page.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Event {
    /// Pressed the line of a shortcut.
    Record(&'static str),
    /// Typed keys for the one that waits.
    Typed(Typed),
    /// Takes every key from it.
    Remove,
    /// Gives it back those it comes with.
    Restore,
    /// Asks to give every shortcut those back.
    RestoreAll,
    /// Goes ahead with what is asked.
    Agree,
    /// Leaves things as they are.
    Cancel,
}

/// A key press, as the key of a shortcut.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Typed {
    pub(crate) single: Option<char>,
    pub(crate) chord: Option<Chord>,
    /// Pressed on its own, or with Shift alone.
    pub(crate) bare: bool,
}

impl Typed {
    /// What `event` is to `shortcuts`. Its chord goes by the name one of them has for it, if any: two names
    /// for one press, as - and 6 for a key of a French keyboard, would hide that both have it.
    pub(crate) fn of(event: &KeyEvent, shortcuts: &[Shortcut], tx: &Tx) -> Self {
        let named = shortcuts.iter().find_map(|shortcut| shortcut.keys.chord_of(event, tx));
        let chord = named.or_else(|| typed_chord(event, tx));
        Self { single: typed_single(event, tx), chord, bare: is_bare(event) }
    }
}

/// What the person's doing changes, for the caller to carry out.
#[derive(Debug, PartialEq)]
pub(crate) enum Effect {
    /// These, together.
    Change(Vec<Change>),
    /// Every shortcut, listed or not, goes back to the keys it comes with.
    RestoreAll,
}

/// The shortcuts as they are.
pub(crate) struct Board {
    pub(crate) shortcuts: Vec<Shortcut>,
    /// Whether single keys act.
    pub(crate) single_keys: bool,
}

impl Board {
    fn named(&self, name: &str) -> Option<&Shortcut> {
        self.shortcuts.iter().find(|shortcut| shortcut.name == name)
    }

    /// Whether `key` is the first of the two keys of a shortcut.
    fn leads(&self, key: char) -> bool {
        self.shortcuts.iter().any(|shortcut| shortcut.keys.lead == Some(key))
    }
}

impl Changing {
    /// The shortcut being changed.
    pub(crate) fn name(&self) -> Option<&'static str> {
        match self {
            Self::Recording { name, .. } | Self::Asking(Taking { name, .. }) => Some(name),
            Self::Idle | Self::RestoringAll => None,
        }
    }

    /// Takes in what the person did, on `board`; gives back what it changes of the shortcuts.
    pub(crate) fn step(&mut self, event: Event, board: &Board) -> Option<Effect> {
        let (next, effect) = match (std::mem::take(self), event) {
            (_, Event::Record(name)) => (Self::Recording { name, heard: Heard::Nothing }, None),
            (_, Event::RestoreAll) => (Self::RestoringAll, None),
            (Self::Recording { name, heard }, event) => match board.named(name) {
                Some(shortcut) => recorded(shortcut, heard, event, board),
                None => (Self::Idle, None),
            },
            (Self::Asking(taking), Event::Agree) => (Self::Idle, Some(Effect::Change(taking.changes))),
            (Self::RestoringAll, Event::Agree) => (Self::Idle, Some(Effect::RestoreAll)),
            (_, Event::Cancel) => (Self::Idle, None),
            (as_it_was, _) => (as_it_was, None),
        };
        *self = next;
        effect
    }
}

/// Where `event` leaves `shortcut`, which waits for its keys having `heard` some, and what changes.
fn recorded(shortcut: &Shortcut, heard: Heard, event: Event, board: &Board) -> (Changing, Option<Effect>) {
    match event {
        Event::Typed(typed) => match read(shortcut, heard, typed, board) {
            Ok(keys) => take(shortcut, beside(&shortcut.own, keys), keys, false, board),
            Err(heard) => (Changing::Recording { name: shortcut.name, heard }, None),
        },
        Event::Restore => take(shortcut, shortcut.built_in, shortcut.built_in, true, board),
        Event::Remove => (Changing::Idle, Some(Effect::Change(vec![Change::new(shortcut, Keys::NONE)]))),
        _ => (Changing::Idle, None),
    }
}

/// The keys `typed` makes for `shortcut`, after what was `heard`, or what there is to say of it
/// while it makes none.
fn read(shortcut: &Shortcut, heard: Heard, typed: Typed, board: &Board) -> Result<Keys, Heard> {
    let refused = |why| Err(Heard::Refused(why));
    if typed.bare && shortcut.reads == Reads::Writing {
        return refused(Refusal::Types);
    }
    match (typed.single, typed.chord) {
        (Some(' '), _) => refused(Refusal::Presses),
        (Some(_), _) if !board.single_keys => refused(Refusal::SingleKeysOff),
        (Some(key), _) => match heard {
            Heard::Lead(lead) => Ok(Keys::then(lead, key)),
            // The calendar reads one key at a time: only the mail has keys that wait for another.
            _ if shortcut.reads == Reads::Mail && board.leads(key) => Err(Heard::Lead(key)),
            _ => Ok(Keys::single(key)),
        },
        (None, Some(chord)) => {
            let keys = Keys::chords(&[chord]);
            if is_kept(&chord, shortcut.reads) && !shortcut.built_in.shares(&keys) {
                refused(Refusal::Kept(chord))
            } else {
                Ok(keys)
            }
        }
        (None, None) => Err(heard),
    }
}

/// The keys a shortcut that is to have `now` has once `typed` are its: a single key takes the
/// place of the single key, a chord that of the chords.
fn beside(now: &Keys, typed: Keys) -> Keys {
    if typed.single.is_some() { Keys { chords: now.chords, ..typed } } else { Keys { chords: typed.chords, ..*now } }
}

/// Gives `shortcut` the keys `new`, asking first when others have any of those it `takes` with them:
/// the ones just typed, or, `restoring` it, those it comes with. What the others came with they give up as
/// long as it has them; what the person put on them is changed to go.
fn take(shortcut: &Shortcut, new: Keys, takes: Keys, restoring: bool, board: &Board) -> (Changing, Option<Effect>) {
    let from: Vec<&Shortcut> = board.shortcuts.iter().filter(|other| shortcut.clashes(&takes, other)).collect();
    if new == shortcut.own && from.is_empty() {
        return (Changing::Idle, None);
    }
    let put = from.iter().filter(|other| other.put().shares(&takes));
    let lose = put.map(|other| Change::new(other, other.own.without(&takes)));
    let changes = std::iter::once(Change::new(shortcut, new)).chain(lose).collect();
    if from.is_empty() {
        return (Changing::Idle, Some(Effect::Change(changes)));
    }
    let free = from.iter().fold(takes, |free, other| free.without(&other.keys));
    let from = from.into_iter().map(|other| other.name).collect();
    let taking = Taking { name: shortcut.name, restoring, keys: takes.without(&free), from, changes };
    (Changing::Asking(taking), None)
}

/// Whether `chord` is the system's or the text's own, in every app: a shortcut `reads` it where one with it
/// would take it from them, or never hear it.
fn is_kept(chord: &Chord, reads: Reads) -> bool {
    let platform = KeyPlatform::current();
    let own: &[Chord] = match platform {
        KeyPlatform::Mac => &[
            command('q'),
            command('h'),
            command('h').with(ChordMod::Alt),
            command('m'),
            command('f').with(ChordMod::Ctrl),
            command('`'),
        ],
        // The desktop has every key held with its own (the Windows key).
        _ if chord.has(ChordMod::Super) => return true,
        _ => &[
            command('y'),
            Chord::new(ChordKey::Function(4)).with(ChordMod::Alt),
            Chord::new(ChordKey::Tab).with(ChordMod::Alt),
            Chord::new(ChordKey::Char(' ')).with(ChordMod::Alt),
        ],
    };
    let text = [command('c'), command('x'), command('v'), command('z').with(ChordMod::Shift)];
    // Away from a message being written these are Ore's, to choose every message and take a change back.
    let writing: &[Chord] = if reads == Reads::Writing { &[command('a'), command('z')] } else { &[] };
    own.iter().chain(&text).chain(writing).any(|kept| kept.same_keys(chord, platform))
}

/// `key` with ⌘ on a Mac, Ctrl elsewhere.
const fn command(key: char) -> Chord {
    Chord::new(ChordKey::Char(key)).with(ChordMod::Primary)
}

#[cfg(test)]
mod tests;
