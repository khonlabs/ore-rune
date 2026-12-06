//! Keys that work anywhere in the window, after the focused control has passed on them. The
//! window's own ([`WINDOW`], [`VIEW`], [`LIST`]): c or ⌘N writes a new message, ⇧⌘N gets new mail,
//! / or ⌘F searches, ⌘Z takes back the last change, ⌘, opens Settings, ⌘+ (or ⌘=) and ⌘- set what
//! messages say larger and smaller and ⌘0 back as written, j and k (or ↓ and ↑) move through the
//! list, ⇧↓ and ⇧↑ choose the rows they pass over and ⌘A every row. Then the reader's, on the
//! chosen messages: e archives, ⌫ moves to Trash, r or ⌘R replies, ; opens up the whole
//! conversation (see [`reader::on_key`]). ⇧⌘B shows and hides the sidebar whatever else is going
//! on.
//!
//! Single keys act only while the person keeps them on and nothing takes typing; Settings lists
//! every key from the same tables ([`shortcuts`]), and the menu bar offers what they do
//! ([`offer`], `menus`).

mod latin;

use ore_feature_composer as composer;
use ore_feature_message_list as message_list;
use ore_feature_reader as reader;
use ore_feature_settings as settings;
use ore_ui::keys::{Keys, Offer, Press, Shortcut, ShortcutGroup};
use ore_ui::prose::TextScale;
use rune::{Chord, ChordKey, ChordMod, Key, KeyEvent, Tx};
use rune_kit::shell;

use crate::App;
use crate::app::Mail;

/// What the window's own keys do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    NewMessage,
    GetMail,
    Search,
    Undo,
    Settings,
    Sidebar,
    BiggerText,
    SmallerText,
    ActualSize,
    Next,
    Previous,
    ChooseNext,
    ChoosePrevious,
    ChooseAll,
}

/// c or ⌘N: a new message. The chord works from wherever the keyboard is, a composer included.
pub(crate) const NEW_MESSAGE: Keys = Keys::single('c').or(&[command(ChordKey::Char('n'))]);
/// ⌘Z: takes back the last change.
pub(crate) const UNDO: Keys = Keys::chords(&[command(ChordKey::Char('z'))]);

/// The window's keys for the mail, in the order Settings lists them.
const WINDOW: [(Action, Keys); 5] = [
    (Action::NewMessage, NEW_MESSAGE),
    (Action::GetMail, Keys::chords(&[command(ChordKey::Char('n')).with(ChordMod::Shift)])),
    (Action::Search, Keys::single('/').or(&[command(ChordKey::Char('f'))])),
    (Action::Undo, UNDO),
    (Action::Settings, Keys::chords(&[settings::OPEN])),
];

/// The window's keys for how it shows, in the order Settings lists them. The sidebar's are read
/// before anything else, by `rune_kit` ([`shell::is_sidebar_toggle`], ⌃⌘S on a Mac besides ⇧⌘B):
/// the table names them for Settings. ⌘+ is ⌘⇧= on a US keyboard, so ⌘= grows the text too.
const VIEW: [(Action, Keys); 4] = [
    (Action::Sidebar, Keys::chords(&[command(ChordKey::Char('b')).with(ChordMod::Shift)])),
    (Action::BiggerText, Keys::chords(&[command(ChordKey::Char('+')), command(ChordKey::Char('='))])),
    (Action::SmallerText, Keys::chords(&[command(ChordKey::Char('-'))])),
    (Action::ActualSize, Keys::chords(&[command(ChordKey::Char('0'))])),
];

/// The window's keys for the list, in the order Settings lists them.
const LIST: [(Action, Keys); 5] = [
    (Action::Next, Keys::single('j').or(&[Chord::new(ChordKey::Down)])),
    (Action::Previous, Keys::single('k').or(&[Chord::new(ChordKey::Up)])),
    (Action::ChooseNext, Keys::chords(&[Chord::new(ChordKey::Down).with(ChordMod::Shift)])),
    (Action::ChoosePrevious, Keys::chords(&[Chord::new(ChordKey::Up).with(ChordMod::Shift)])),
    (Action::ChooseAll, Keys::chords(&[command(ChordKey::Char('a'))])),
];

impl Action {
    /// What it does, as Settings names it.
    fn title(self) -> &'static str {
        match self {
            Self::NewMessage => "New Message",
            Self::GetMail => "Get All New Mail",
            Self::Search => "Search",
            Self::Undo => "Undo",
            Self::Settings => "Settings",
            Self::Sidebar => "Show or Hide Sidebar",
            Self::BiggerText => "Bigger Text",
            Self::SmallerText => "Smaller Text",
            Self::ActualSize => "Actual Size",
            Self::Next => "Next Message",
            Self::Previous => "Previous Message",
            Self::ChooseNext => "Choose Next Too",
            Self::ChoosePrevious => "Choose Previous Too",
            Self::ChooseAll => "Choose All",
        }
    }

    /// Whether it acts while something takes typing: what the keyboard is typing into would
    /// otherwise keep its key.
    fn while_typing(self) -> bool {
        matches!(
            self,
            Self::NewMessage
                | Self::GetMail
                | Self::Search
                | Self::Settings
                | Self::Sidebar
                | Self::BiggerText
                | Self::SmallerText
                | Self::ActualSize
        )
    }
}

/// The window's own keys, table by table, in the order they are read.
fn tables() -> impl Iterator<Item = &'static (Action, Keys)> {
    WINDOW.iter().chain(&VIEW).chain(&LIST)
}

pub(crate) fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if shell::is_sidebar_toggle(ev) {
        return run(s, Action::Sidebar, tx);
    }
    if asking(s) {
        return false;
    }
    let typing = tx.text_focused();
    let press = Press { event: ev, single: single_key(s, ev, tx) };
    match tables().find(|(_, keys)| keys.matches(press, tx)) {
        Some(&(action, _)) if !typing || action.while_typing() => run(s, action, tx),
        // Keys belong to whatever is being typed into, and chords besides these to the menus.
        _ if typing => false,
        _ => reader::on_key(s, press, tx),
    }
}

/// Whether the reader, a composer or the Outbox asks something over the window (a menu, a list, a
/// question), or Settings or the account sheet is open: nothing behind it moves, by key or from the
/// menu bar, but the sidebar.
pub(super) fn asking(s: &App) -> bool {
    s.reader.is_asking()
        || s.dock.is_asking()
        || s.outbox.is_open()
        || s.settings.is_open()
        || s.account_sheet.is_open()
}

/// `action` as the menu bar offers it now, with its keys: Settings… as a Mac names the item that
/// opens it, the sidebar's as what it would do, and whether there is a message to write (an
/// account to write from), a server to get mail from, mail to search, or a size left for the text
/// to take. Whether anything
/// asks over the window is the menu bar's to weigh ([`asking`]).
pub(super) fn offer(s: &App, action: Action) -> Offer<Action> {
    let keys = tables().find(|(each, _)| *each == action).map_or(Keys::chords(&[]), |&(_, keys)| keys);
    let (title, enabled) = match action {
        Action::Settings => ("Settings…", true),
        Action::Sidebar if s.sidebar.is_open() => ("Hide Sidebar", true),
        Action::Sidebar => ("Show Sidebar", true),
        Action::NewMessage => (action.title(), !s.store.accounts().is_empty()),
        Action::GetMail => (action.title(), s.can_get_mail()),
        Action::Search | Action::ChooseAll => (action.title(), s.mail == Mail::Open),
        Action::BiggerText => (action.title(), s.text_scale.bigger().is_some()),
        Action::SmallerText => (action.title(), s.text_scale.smaller().is_some()),
        Action::ActualSize => (action.title(), !s.text_scale.is_actual()),
        _ => (action.title(), true),
    };
    Offer { command: action, title, keys, enabled }
}

/// Every key, as Settings lists them: the window's for the mail and the list, the reader's, the
/// window's for how it shows, then the composer's.
pub(crate) fn shortcuts() -> Vec<ShortcutGroup> {
    let listed = |table: &[(Action, Keys)]| -> Vec<Shortcut> {
        table.iter().map(|&(action, keys)| Shortcut { does: action.title(), keys }).collect()
    };
    let mut groups = vec![
        ShortcutGroup { title: "Mail", shortcuts: listed(&WINDOW) },
        ShortcutGroup { title: "Message List", shortcuts: listed(&LIST) },
    ];
    groups.extend(reader::shortcuts());
    groups.push(ShortcutGroup { title: "View", shortcuts: listed(&VIEW) });
    groups.push(composer::shortcuts());
    groups
}

/// Does `action`. False when it does nothing.
pub(super) fn run(s: &mut App, action: Action, tx: &mut Tx) -> bool {
    match action {
        Action::NewMessage => s.new_message(),
        Action::GetMail => s.get_mail(),
        // From the search field too: it selects what was typed, to type over.
        Action::Search if s.mail == Mail::Open => {
            message_list::focus_search(s);
            true
        }
        Action::Undo => s.undo(tx.clock()),
        Action::Sidebar => {
            s.sidebar.toggle();
            true
        }
        Action::Settings => {
            s.settings.open();
            true
        }
        Action::BiggerText => s.text_scale.bigger().is_some_and(|scale| s.scale_text(scale)),
        Action::SmallerText => s.text_scale.smaller().is_some_and(|scale| s.scale_text(scale)),
        Action::ActualSize => s.scale_text(TextScale::ACTUAL),
        Action::Next => message_list::step(s, 1),
        Action::Previous => message_list::step(s, -1),
        Action::ChooseNext => message_list::extend(s, 1),
        Action::ChoosePrevious => message_list::extend(s, -1),
        // Selected text in the reader keeps ⌘A, to select all of that text.
        Action::ChooseAll if s.mail == Mail::Open && tx.text_selection().is_none() => {
            message_list::choose_all(s);
            true
        }
        Action::Search | Action::ChooseAll => false,
    }
}

/// The single key `ev` types, the same key on every layout, while single keys act: the person
/// keeps them on, nothing takes typing, and no modifier but Shift is held.
fn single_key(s: &App, ev: &KeyEvent, tx: &Tx) -> Option<char> {
    let Key::Text(typed) = &ev.key else { return None };
    if !s.choices.single_keys || tx.text_focused() || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
        return None;
    }
    latin::shortcut_char(typed, tx.key_base(), tx.physical_key(), ev.mods.shift)
}

/// `key` with ⌘ on a Mac, Ctrl elsewhere.
const fn command(key: ChordKey) -> Chord {
    Chord::new(key).with(ChordMod::Primary)
}

#[cfg(test)]
mod tests;
