//! Keys that work anywhere in the window, after the focused control has passed on them: ⇧⌘B
//! shows and hides the sidebar, ⌘F and / search, ⌘Z takes back the last change, ↑ and ↓ (or k
//! and j) move through the list, and the reader's single keys act on the open message (e
//! archives, ⌫ moves to Trash; see [`reader::command_for`]).

mod latin;

use ore_feature_message_list as message_list;
use ore_feature_reader::{self as reader, Command};
use rune::{Key, KeyEvent, Tx};
use rune_kit::shell;

use crate::App;
use crate::app::Mail;

pub(crate) fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if shell::is_sidebar_toggle(ev) {
        s.sidebar.toggle();
        return true;
    }
    // From the search field too: it selects what was typed, to type over.
    if is_find(ev) && s.mail == Mail::Open {
        message_list::focus_search(s);
        return true;
    }
    // Keys belong to whatever is being typed into, chords besides ⌘Z to the menus, and while
    // the reader asks something (a menu, a question) nothing behind it moves.
    if tx.text_focused() || s.reader.is_asking() {
        return false;
    }
    if is_undo(ev) {
        return s.undo(tx.clock());
    }
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
        return false;
    }
    match &ev.key {
        Key::Down => message_list::step(s, 1, tx),
        Key::Up => message_list::step(s, -1, tx),
        Key::Backspace | Key::Delete => reader::run(s, Command::Trash, tx),
        Key::Text(typed) => match latin::shortcut_char(typed, tx.key_base(), tx.physical_key(), ev.mods.shift) {
            Some('j') => message_list::step(s, 1, tx),
            Some('k') => message_list::step(s, -1, tx),
            Some('/') if s.mail == Mail::Open => {
                message_list::focus_search(s);
                true
            }
            Some(key) => reader::command_for(key).is_some_and(|command| reader::run(s, command, tx)),
            None => false,
        },
        _ => false,
    }
}

/// ⌘F on a Mac, Ctrl+F elsewhere.
fn is_find(ev: &KeyEvent) -> bool {
    ev.is_command('f') && !ev.mods.shift && !ev.mods.alt
}

/// ⌘Z on a Mac, Ctrl+Z elsewhere; with Shift it would be redo.
fn is_undo(ev: &KeyEvent) -> bool {
    ev.is_command('z') && !ev.mods.shift && !ev.mods.alt
}

#[cfg(test)]
mod tests;
