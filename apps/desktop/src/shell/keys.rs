//! Keys that work anywhere in the window, after the focused control has passed on them: ⇧⌘B
//! shows and hides the sidebar, ⌘N writes a new message, ⌘F and / search, ⌘Z takes back the last
//! change, ↑ and ↓ (or k and j) move through the list, ⇧↑ and ⇧↓ choose the rows they pass over,
//! ⌘A chooses every row, ⌘R, ⇧⌘R and ⇧⌘F answer the open message, as in Apple Mail, and the
//! reader's single keys act on the chosen messages (e archives, ⌫ moves to Trash, r replies,
//! ; opens up the open one's whole conversation; see [`reader::on_key`]).

mod latin;

use ore_core::Answer;
use ore_feature_message_list as message_list;
use ore_feature_reader::{self as reader, Command};
use rune::{Chord, ChordKey, ChordMod, Key, KeyEvent, Tx};
use rune_kit::shell;

use crate::App;
use crate::app::Mail;

/// ⌘N: a new message, from wherever the keyboard is, a composer included.
pub(crate) const NEW_MESSAGE: Chord = command(ChordKey::Char('n'));

/// Apple Mail's chords for answering the open message.
const ANSWERS: [(Chord, Answer); 3] = [
    (command(ChordKey::Char('r')), Answer::Reply),
    (command(ChordKey::Char('r')).with(ChordMod::Shift), Answer::ReplyAll),
    (command(ChordKey::Char('f')).with(ChordMod::Shift), Answer::Forward),
];

pub(crate) fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if shell::is_sidebar_toggle(ev) {
        s.sidebar.toggle();
        return true;
    }
    // While the reader, a composer or the Outbox asks something (a menu, a list, a question)
    // nothing behind it moves.
    let asking = s.reader.is_asking() || s.dock.is_asking() || s.outbox.is_open();
    if NEW_MESSAGE.matches_tx(ev, tx) && !asking {
        return s.new_message();
    }
    // From the search field too: it selects what was typed, to type over.
    if is_find(ev) && s.mail == Mail::Open {
        message_list::focus_search(s);
        return true;
    }
    // Keys belong to whatever is being typed into, and chords besides these to the menus.
    if tx.text_focused() || asking {
        return false;
    }
    if is_undo(ev) {
        return s.undo(tx.clock());
    }
    if let Some(&(_, answer)) = ANSWERS.iter().find(|(chord, _)| chord.matches_tx(ev, tx)) {
        return reader::answer(s, answer);
    }
    // Selected text in the reader keeps ⌘A, to select all of that text.
    if is_select_all(ev) && s.mail == Mail::Open && tx.text_selection().is_none() {
        message_list::choose_all(s);
        return true;
    }
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
        return false;
    }
    match &ev.key {
        Key::Down if ev.mods.shift => message_list::extend(s, 1),
        Key::Up if ev.mods.shift => message_list::extend(s, -1),
        Key::Down => message_list::step(s, 1),
        Key::Up => message_list::step(s, -1),
        Key::Backspace | Key::Delete => reader::run(s, Command::Trash, tx),
        Key::Text(typed) => match latin::shortcut_char(typed, tx.key_base(), tx.physical_key(), ev.mods.shift) {
            Some('j') => message_list::step(s, 1),
            Some('k') => message_list::step(s, -1),
            Some('/') if s.mail == Mail::Open => {
                message_list::focus_search(s);
                true
            }
            Some(key) => reader::on_key(s, key, tx),
            None => false,
        },
        _ => false,
    }
}

/// `key` with ⌘ on a Mac, Ctrl elsewhere.
const fn command(key: ChordKey) -> Chord {
    Chord::new(key).with(ChordMod::Primary)
}

/// ⌘F on a Mac, Ctrl+F elsewhere.
fn is_find(ev: &KeyEvent) -> bool {
    ev.is_command('f') && !ev.mods.shift && !ev.mods.alt
}

/// ⌘A on a Mac, Ctrl+A elsewhere.
fn is_select_all(ev: &KeyEvent) -> bool {
    ev.is_command('a') && !ev.mods.shift && !ev.mods.alt
}

/// ⌘Z on a Mac, Ctrl+Z elsewhere; with Shift it would be redo.
fn is_undo(ev: &KeyEvent) -> bool {
    ev.is_command('z') && !ev.mods.shift && !ev.mods.alt
}

#[cfg(test)]
mod tests;
