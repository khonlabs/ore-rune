use ore_core::MailIntent;
use ore_feature_message_list as message_list;
use rune::{Key, KeyEvent, Tx};
use rune_kit::shell;

use crate::App;

/// Keys that work anywhere in the window, after the focused control has passed on them:
/// ⇧⌘B shows and hides the sidebar; ↑/↓ (or k/j) move through the list; e archives.
pub(crate) fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if shell::is_sidebar_toggle(ev) {
        s.sidebar.toggle();
        return true;
    }
    // Single keys belong to whatever is being typed into, and chords to the menus.
    if tx.text_focused() || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
        return false;
    }
    match &ev.key {
        Key::Down => message_list::step(s, 1, tx),
        Key::Up => message_list::step(s, -1, tx),
        Key::Text(t) if !ev.mods.shift => match t.as_str() {
            "j" => message_list::step(s, 1, tx),
            "k" => message_list::step(s, -1, tx),
            "e" => archive_open_message(s),
            _ => false,
        },
        _ => false,
    }
}

fn archive_open_message(s: &mut App) -> bool {
    let Some(message) = s.selection.message else { return false };
    s.perform(MailIntent::Archive { message });
    true
}
