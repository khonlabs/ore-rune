use ore_core::{Action, MailIntent};
use ore_feature_message_list as message_list;
use rune::{Key, KeyEvent, Tx};
use rune_kit::shell;

use crate::App;

/// Keys that work anywhere in the window, after the focused control has passed on them:
/// ⇧⌘B shows and hides the sidebar; ⌘Z takes back the last change; ↑/↓ (or k/j) move through
/// the list; e archives and ⌫ moves to Trash.
pub(crate) fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if shell::is_sidebar_toggle(ev) {
        s.sidebar.toggle();
        return true;
    }
    // Keys belong to whatever is being typed into, chords besides ⌘Z to the menus.
    if tx.text_focused() {
        return false;
    }
    if is_undo(ev) {
        return s.undo();
    }
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
        return false;
    }
    match &ev.key {
        Key::Down => message_list::step(s, 1, tx),
        Key::Up => message_list::step(s, -1, tx),
        Key::Backspace | Key::Delete => act_on_open_message(s, Action::Trash),
        Key::Text(t) if !ev.mods.shift => match t.as_str() {
            "j" => message_list::step(s, 1, tx),
            "k" => message_list::step(s, -1, tx),
            "e" => act_on_open_message(s, Action::Archive),
            _ => false,
        },
        _ => false,
    }
}

/// ⌘Z on a Mac, Ctrl+Z elsewhere; with Shift it would be redo.
fn is_undo(ev: &KeyEvent) -> bool {
    ev.is_command('z') && !ev.mods.shift && !ev.mods.alt
}

fn act_on_open_message(s: &mut App, action: Action) -> bool {
    let Some(message) = s.selection.message else { return false };
    s.perform(MailIntent::one(action, message));
    true
}
