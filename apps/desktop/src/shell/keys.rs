//! Keys that work anywhere in the window, after the focused control has passed on them. While the
//! calendar shows, its own come first ([`calendar::keys`]: c or ⌘N for a new event, d, w, m, y and
//! a or ⌘1 to ⌘5 for its views, t for today, j and k for the pages either side, ⌘+ and ⌘- for its
//! hours), and a key it has is its alone. Then the window's own ([`WINDOW`], [`VIEW`], [`LIST`]): c or ⌘N writes a new
//! message, ⇧⌘N gets new mail, / or ⌘F searches the half that shows, ⌘Z takes back the last change,
//! ⌘, opens Settings, ⌃⌘1 and ⌃⌘2 (Alt+1 and Alt+2 off a Mac) show the mail and the calendar, ⌘+
//! (or ⌘=) and ⌘- set what messages say larger and smaller and ⌘0 back as written, j and k (or ↓
//! and ↑) move through the list, ⇧↓ and ⇧↑ choose the rows they pass over, ⌘A every row, and
//! Escape closes the open message, or lets go of the chosen ones, for the list alone. Then,
//! while the mail shows, the reader's, on the chosen messages: e archives, ⌫ moves to Trash, r or
//! ⌘R replies, ; opens up the whole conversation (see [`reader::on_key`]). ⇧⌘B shows and hides the
//! sidebar whatever else is going on. ⌘J shows and hides the assistant beside the mail; pressed in
//! a composer it is the composer's, which writes with AI there.
//!
//! Single keys act only while the person keeps them on and nothing takes typing; Settings lists
//! every key from the same tables ([`shortcuts`]), and the menu bar offers what they do
//! ([`offer`], `menus`).

mod latin;

use ore_feature_assistant as assistant;
use ore_feature_calendar as calendar;
use ore_feature_composer as composer;
use ore_feature_message_list as message_list;
use ore_feature_reader as reader;
use ore_feature_settings::{self as settings, UpdatesOffer};
use ore_ui::keys::{Keys, Offer, Press, Shortcut, ShortcutGroup, mac_or};
use ore_ui::prose::TextScale;
use rune::{Chord, ChordKey, ChordMod, Key, KeyEvent, Tx};
use rune_kit::shell;

use super::room;
use crate::App;
use crate::app::{Half, Mail};

/// What the window's own keys do, and the items of the menu bar that have none: Check for
/// Updates…
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    NewMessage,
    GetMail,
    Search,
    Undo,
    Settings,
    /// Restart to Update once a newer Ore is downloaded, Check for Updates… otherwise: no keys.
    Updates,
    ShowMail,
    ShowCalendar,
    Sidebar,
    /// Shows the assistant's panel beside the mail, or hides it.
    Assistant,
    BiggerText,
    SmallerText,
    ActualSize,
    Next,
    Previous,
    ChooseNext,
    ChoosePrevious,
    ChooseAll,
    CloseMessage,
}

/// c or ⌘N: a new message. The chord works from wherever the keyboard is, a composer included.
pub(crate) const NEW_MESSAGE: Keys = Keys::single('c').or(&[command(ChordKey::Char('n'))]);
/// ⇧⌘N: asks every server what changed, now. The chord works from wherever the keyboard is.
pub(crate) const GET_MAIL: Keys = Keys::chords(&[command(ChordKey::Char('n')).with(ChordMod::Shift)]);
/// ⌘J: shows and hides the assistant beside the mail. A composer the keyboard is in takes the key
/// first, to write with AI there.
pub(crate) const ASSISTANT: Keys = Keys::chords(&[command(ChordKey::Char('j'))]);
/// Escape: closes the open message, or lets go of the chosen ones, back to the board.
pub(crate) const CLOSE_MESSAGE: Keys = Keys::chords(&[Chord::new(ChordKey::Escape)]);
/// No keys.
const NONE: Keys = Keys::chords(&[]);
/// ⌘Z: takes back the last change.
pub(crate) const UNDO: Keys = Keys::chords(&[command(ChordKey::Char('z'))]);

/// The window's keys for the mail, in the order Settings lists them.
const WINDOW: [(Action, Keys); 5] = [
    (Action::NewMessage, NEW_MESSAGE),
    (Action::GetMail, GET_MAIL),
    (Action::Search, Keys::single('/').or(&[command(ChordKey::Char('f'))])),
    (Action::Undo, UNDO),
    (Action::Settings, Keys::chords(&[settings::OPEN])),
];

/// The window's keys for how it shows, in the order Settings lists them. The halves' are Apple
/// Mail's chords for its windows on a Mac; elsewhere ⌃⌘ is Ctrl alone, and Ctrl with a digit shows
/// a calendar view. The sidebar's are read before anything else, by `rune_kit`
/// ([`shell::is_sidebar_toggle`], ⌃⌘S on a Mac besides ⇧⌘B): the table names them for Settings.
/// ⌘+ is ⌘⇧= on a US keyboard, so ⌘= grows the text too.
const VIEW: [(Action, Keys); 7] = [
    (Action::ShowMail, Keys::chords(mac_or(&[command_control('1')], &[alt('1')]))),
    (Action::ShowCalendar, Keys::chords(mac_or(&[command_control('2')], &[alt('2')]))),
    (Action::Sidebar, Keys::chords(&[command(ChordKey::Char('b')).with(ChordMod::Shift)])),
    (Action::Assistant, ASSISTANT),
    (Action::BiggerText, Keys::chords(&[command(ChordKey::Char('+')), command(ChordKey::Char('='))])),
    (Action::SmallerText, Keys::chords(&[command(ChordKey::Char('-'))])),
    (Action::ActualSize, Keys::chords(&[command(ChordKey::Char('0'))])),
];

/// The window's keys for the list, in the order Settings lists them.
const LIST: [(Action, Keys); 6] = [
    (Action::Next, Keys::single('j').or(&[Chord::new(ChordKey::Down)])),
    (Action::Previous, Keys::single('k').or(&[Chord::new(ChordKey::Up)])),
    (Action::ChooseNext, Keys::chords(&[Chord::new(ChordKey::Down).with(ChordMod::Shift)])),
    (Action::ChoosePrevious, Keys::chords(&[Chord::new(ChordKey::Up).with(ChordMod::Shift)])),
    (Action::ChooseAll, Keys::chords(&[command(ChordKey::Char('a'))])),
    (Action::CloseMessage, CLOSE_MESSAGE),
];

impl Action {
    /// What it does, as Settings, the menu bar and the toolbar name it.
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::NewMessage => "New Message",
            Self::GetMail => "Get All New Mail",
            Self::Search => "Search",
            Self::Undo => "Undo",
            Self::Settings => "Settings",
            Self::Updates => "Check for Updates",
            Self::ShowMail => "Show Mail",
            Self::ShowCalendar => "Show Calendar",
            Self::Sidebar => "Show or Hide Sidebar",
            Self::Assistant => "Show or Hide Assistant",
            Self::BiggerText => "Bigger Text",
            Self::SmallerText => "Smaller Text",
            Self::ActualSize => "Actual Size",
            Self::Next => "Next Message",
            Self::Previous => "Previous Message",
            Self::ChooseNext => "Choose Next Too",
            Self::ChoosePrevious => "Choose Previous Too",
            Self::ChooseAll => "Choose All",
            Self::CloseMessage => "Close Message",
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
                | Self::ShowMail
                | Self::ShowCalendar
                | Self::Sidebar
                | Self::Assistant
                | Self::BiggerText
                | Self::SmallerText
                | Self::ActualSize
        )
    }
}

impl Action {
    /// Whether it does anything while `half` shows: getting mail, the assistant beside the mail,
    /// the size of the mail's text and the list's keys are the mail's.
    fn works_in(self, half: Half) -> bool {
        match self {
            Self::GetMail
            | Self::Assistant
            | Self::BiggerText
            | Self::SmallerText
            | Self::ActualSize
            | Self::Next
            | Self::Previous
            | Self::ChooseNext
            | Self::ChoosePrevious
            | Self::ChooseAll
            | Self::CloseMessage => half == Half::Mail,
            Self::NewMessage
            | Self::Search
            | Self::Undo
            | Self::Settings
            | Self::Updates
            | Self::ShowMail
            | Self::ShowCalendar
            | Self::Sidebar => true,
        }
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
    // The assistant's key is the composer's while a message is being written, wherever the
    // keyboard is: it helps with the writing then.
    if writes_with_ai(s) && ASSISTANT.matches(press, tx) {
        return tx.key_repeat() || composer::assist(s);
    }
    // While typing only chords match, and none of the calendar's means anything to a field.
    if s.half == Half::Calendar
        && let Some(command) = calendar::keys::command_for(press, tx)
    {
        return calendar::keys::run(s, command, tx);
    }
    match tables().find(|(action, keys)| action.works_in(s.half) && keys.matches(press, tx)) {
        Some(&(action, _)) if !typing || action.while_typing() => run(s, action, tx),
        // Keys belong to whatever is being typed into, and chords besides these to the menus.
        _ if typing => false,
        _ => s.half == Half::Mail && reader::on_key(s, press, tx),
    }
}

/// Whether the reader, the calendar, a composer or the Outbox asks something over the window (a
/// menu, a month, a list, a question), or Settings or the account sheet is open: nothing behind it
/// moves, by key or from the menu bar, but the sidebar.
pub(super) fn asking(s: &App) -> bool {
    s.reader.is_asking()
        || s.calendar.half.is_asking()
        || s.dock.is_asking()
        || s.outbox.is_open()
        || s.settings.is_open()
        || s.account_sheet.is_open()
}

/// `action` as the menu bar offers it now, with its keys: Settings… as a Mac names the item that
/// opens it, the sidebar's and the updates' as what they would do, and whether there is a message
/// to write (an account to write from), a server to get mail from, mail or a calendar to search, a
/// half to show, a size left for the text to take, or a copy that keeps itself current. Whether
/// anything asks over the window is the menu bar's to weigh ([`asking`]).
pub(super) fn offer(s: &App, action: Action) -> Offer<Action> {
    let keys = tables().find(|(each, _)| *each == action).map_or(NONE, |&(_, keys)| keys);
    // While the calendar shows, a key it has is its alone: New Message's are New Event's.
    let keys = if s.half == Half::Calendar && calendar::keys::takes(&keys) { NONE } else { keys };
    // While a message is being written the assistant's key reads beside Write with AI…, the
    // composer's ([`composing`]).
    let keys = if action == Action::Assistant && writes_with_ai(s) { NONE } else { keys };
    let (title, enabled) = match action {
        Action::Settings => ("Settings…", true),
        Action::Updates => match s.updates_offer() {
            Some(UpdatesOffer::Restart(_)) => ("Restart to Update", true),
            Some(UpdatesOffer::Installing(_)) => ("Restart to Update", false),
            offer => ("Check for Updates…", offer.is_some()),
        },
        Action::Sidebar if room::shows(s) => ("Hide Sidebar", true),
        Action::Sidebar => ("Show Sidebar", true),
        Action::Assistant => {
            let title = if s.assistant_panel.is_open() { "Hide Assistant" } else { "Show Assistant" };
            (title, s.half == Half::Mail && s.mail == Mail::Open && assistant::offered(s))
        }
        Action::NewMessage => (action.title(), !s.store.accounts().is_empty()),
        Action::GetMail => (action.title(), s.can_get_mail()),
        Action::ShowMail => (action.title(), s.half != Half::Mail),
        Action::ShowCalendar => (action.title(), s.half != Half::Calendar),
        Action::Search if s.half == Half::Calendar => (action.title(), true),
        Action::Search | Action::ChooseAll => (action.title(), s.mail == Mail::Open),
        Action::CloseMessage => (action.title(), !s.selection.is_empty()),
        Action::BiggerText => (action.title(), s.text_scale.bigger().is_some()),
        Action::SmallerText => (action.title(), s.text_scale.smaller().is_some()),
        Action::ActualSize => (action.title(), !s.text_scale.is_actual()),
        _ => (action.title(), true),
    };
    Offer { command: action, title, keys, enabled }
}

/// Whether the assistant's key is the composer's now, its Write with AI…: while a message is being
/// written. It shows and hides the assistant beside the mail otherwise.
fn writes_with_ai(s: &App) -> bool {
    s.dock.takes_text()
}

/// The composer's `offer` as the menu bar shows it: Write with AI… has the assistant's key only
/// while a message is being written, the assistant beside the mail having it otherwise
/// ([`offer`]), so the key is one item's.
pub(super) fn composing(s: &App, offer: Offer<composer::Command>) -> Offer<composer::Command> {
    let elsewhere = offer.command == composer::Command::Assist && !writes_with_ai(s);
    Offer { keys: if elsewhere { NONE } else { offer.keys }, ..offer }
}

/// Every key, as Settings lists them: the window's for the mail and the list, the reader's, the
/// calendar's, the window's for how it shows, then the composer's.
pub(crate) fn shortcuts() -> Vec<ShortcutGroup> {
    let listed = |table: &[(Action, Keys)]| -> Vec<Shortcut> {
        table.iter().map(|&(action, keys)| Shortcut { does: action.title(), keys }).collect()
    };
    let mut groups = vec![
        ShortcutGroup { title: "Mail", shortcuts: listed(&WINDOW) },
        ShortcutGroup { title: "Message List", shortcuts: listed(&LIST) },
    ];
    groups.extend(reader::shortcuts());
    groups.push(calendar::keys::shortcuts());
    groups.push(ShortcutGroup { title: "View", shortcuts: listed(&VIEW) });
    groups.push(composer::shortcuts());
    groups
}

/// Does `action`. False when it does nothing.
pub(super) fn run(s: &mut App, action: Action, tx: &mut Tx) -> bool {
    match action {
        Action::NewMessage => s.new_message(),
        Action::GetMail => s.get_mail(),
        // From the search field too: it selects what was typed, to type over. The calendar's
        // heads its sidebar, which shows to hold it.
        Action::Search if s.half == Half::Calendar => {
            room::show(s);
            s.calendar.half.focus_search();
            true
        }
        Action::Search if s.mail == Mail::Open => {
            message_list::focus_search(s);
            true
        }
        Action::Undo => s.undo(tx.clock()),
        Action::Sidebar => {
            room::toggle(s);
            true
        }
        Action::Assistant => s.mail == Mail::Open && assistant::toggle(s),
        Action::Settings => {
            s.settings.open();
            true
        }
        // Checking opens Settings › General, whose row tells how the look goes.
        Action::Updates => match s.updates_offer() {
            Some(UpdatesOffer::Restart(_)) => {
                s.restart_to_update();
                true
            }
            Some(UpdatesOffer::Check | UpdatesOffer::Wait | UpdatesOffer::Download(_)) => {
                s.check_for_updates_in_settings();
                true
            }
            Some(UpdatesOffer::Installing(_)) | None => false,
        },
        Action::ShowMail => show(s, Half::Mail),
        Action::ShowCalendar => show(s, Half::Calendar),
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
        Action::CloseMessage => message_list::close(s),
        Action::Search | Action::ChooseAll => false,
    }
}

/// Shows `half`. False when it shows already.
fn show(s: &mut App, half: Half) -> bool {
    let other = s.half != half;
    s.show_half(half);
    other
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

/// `key` with ⌃⌘, on a Mac.
const fn command_control(key: char) -> Chord {
    command(ChordKey::Char(key)).with(ChordMod::Ctrl)
}

const fn alt(key: char) -> Chord {
    Chord::new(ChordKey::Char(key)).with(ChordMod::Alt)
}

#[cfg(test)]
mod tests;
