//! Keys that work anywhere in the window, after the focused control has passed on them. While the
//! person is in the calendar, its own come first ([`calendar::keys`]: c or ⌘N for a new event, d, w,
//! m, y and a or ⌘1 to ⌘5 for its views, t for today, j and k for the pages either side, ⌘+ and ⌘-
//! for its hours), and a key it has is its alone. Then the window's own ([`WINDOW`], [`VIEW`], [`LIST`],
//! [`GO`], [`PICK`]): c or ⌘N writes a new message, ⌘R gets new mail, / or ⌘F searches the half
//! that shows, z or ⌘Z takes back the last change, ⌘, opens Settings and ? its list of keys, ⌃⌘1
//! and ⌃⌘2 (Alt+1 and Alt+2 off a Mac) show the mail and the calendar, ⌘+ (or ⌘=) and ⌘- set what
//! messages say larger and smaller and ⌘0 back as written. For the list alone: ↓ and ↑ open the
//! next row and the one before, ⇧↓ and ⇧↑ choose the rows they pass over, ⌘A every row; Gmail's x
//! checks the row the keyboard is on, j and k move it (opening the row there until several are
//! checked), o or Return opens it, u or Escape closes the open message or lets go of the chosen
//! ones, g then i, s, t, d or a goes to the Inboxes, Flagged, Sent, Drafts or All Mail, and * then
//! a, n, r, u, s or t checks every row, none, the read, unread, flagged or unflagged ones. g and *
//! wait for the key after them ([`Lead`]). Then, while the mail shows, the reader's, on the chosen
//! messages: e archives, ⌫ moves to Trash, r or ⌥⌘R replies, ; opens up the whole conversation (see
//! [`reader::on_key`]). ⌘T opens a tab, ⌘W closes the one that shows, the last one starting over on
//! the Inboxes, and ⌃Tab and ⌃⇧Tab go from tab to tab, where the window works in tabs; without
//! them ⌘W closes the window. ⇧⌘B shows and hides the sidebar whatever else is going on. ⌘J shows
//! and hides the assistant beside the mail; pressed in a composer it is the composer's, which writes
//! with AI there.
//!
//! These are the keys Ore comes with: each table is read through the person's own ([`Keymap`]),
//! which they change in Settings. Single keys act only while the person keeps them on and nothing
//! takes typing; Settings lists every key from the same tables ([`shortcuts`]), and the menu bar
//! offers what they do ([`offer`], `menus`).

use ore_core::{MailboxRole, Scope};
use ore_feature_assistant as assistant;
use ore_feature_calendar as calendar;
use ore_feature_composer as composer;
use ore_feature_message_list::{self as message_list, Pick};
use ore_feature_reader as reader;
use ore_feature_settings::{self as settings, Page, UpdatesOffer};
use ore_feature_workspace::Shows;
use ore_ui::keys::{
    Binding, Keymap, Keys, Lead, Led, Offer, Paging, Press, Reads, Shortcut, ShortcutGroup, is_bare, mac_or,
    typed_single,
};
use ore_ui::prose::TextScale;
use rune::{Chord, ChordKey, ChordMod, KeyEvent, Tx};

use super::room;
use crate::App;
use crate::app::{Closes, Half, Mail};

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
    NewTab,
    /// Closes the tab that shows, or the window where it has none ([`Closes`]).
    Close,
    NextTab,
    PreviousTab,
    Sidebar,
    /// Shows the assistant's panel beside the mail, or hides it.
    Assistant,
    BiggerText,
    SmallerText,
    ActualSize,
    Next,
    Previous,
    /// Gmail's j: the keyboard on to the next row, the checked ones kept.
    Older,
    /// Gmail's k: the keyboard back to the row before.
    Newer,
    ChooseNext,
    ChoosePrevious,
    ChooseAll,
    /// Gmail's x: the row the keyboard is on checked, or unchecked.
    Check,
    /// Gmail's o, or Return: the row the keyboard is on opened.
    OpenMessage,
    CloseMessage,
    /// Gmail's * then a letter: rows of a kind checked.
    Pick(Pick),
    /// Gmail's g then a letter: a mailbox shown.
    GoTo(Place),
    /// Gmail's ?: Settings' list of every key.
    Shortcuts,
}

/// Where g then a letter goes, as Gmail's: the scopes across accounts, and the Drafts of the account
/// the window shows (or the first).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Inbox,
    Flagged,
    Sent,
    Drafts,
    AllMail,
}

/// c or ⌘N: a new message. The chord works from wherever the keyboard is, a composer included.
pub(crate) const NEW_MESSAGE: Binding<Action> =
    Binding::new("window.new-message", Action::NewMessage, Keys::single('c').or(&[command('n')]));
/// ⌘R, as a browser reloads its page, or ⇧⌘N, Apple Mail's: asks every server what changed, now.
/// The chords work from wherever the keyboard is.
pub(crate) const GET_MAIL: Binding<Action> =
    Binding::new("window.get-mail", Action::GetMail, Keys::chords(&[command('r'), command('n').with(ChordMod::Shift)]));
/// ⌘J: shows and hides the assistant beside the mail. A composer the keyboard is in takes the key
/// first, to write with AI there ([`composer::ASSIST`]).
pub(crate) const ASSISTANT: Binding<Action> =
    Binding::new("window.assistant", Action::Assistant, Keys::chords(&[command('j')]));
/// ⌘T: another tab.
pub(crate) const NEW_TAB: Binding<Action> = Binding::new("tabs.new", Action::NewTab, Keys::chords(&[command('t')]));
/// z or ⌘Z: takes back the last change.
pub(crate) const UNDO: Binding<Action> =
    Binding::new("window.undo", Action::Undo, Keys::single('z').or(&[command('z')]));
/// ⇧⌘B, or ⌃⌘S on a Mac, AppKit's: shows and hides the sidebar.
pub(crate) const SIDEBAR: Binding<Action> = Binding::new(
    "window.sidebar",
    Action::Sidebar,
    Keys::chords(mac_or(
        &[command('b').with(ChordMod::Shift), command_control('s')],
        &[command('b').with(ChordMod::Shift)],
    )),
);

/// The window's keys for the mail, in the order Settings lists them.
const WINDOW: [Binding<Action>; 6] = [
    NEW_MESSAGE,
    GET_MAIL,
    Binding::new("window.search", Action::Search, Keys::single('/').or(&[command('f')])),
    UNDO,
    Binding::new(settings::OPEN.name, Action::Settings, settings::OPEN.keys),
    Binding::new("window.shortcuts", Action::Shortcuts, Keys::single('?')),
];

/// ⌘W: closes the tab that shows, or the window where it has none.
const CLOSE: Binding<Action> = Binding::new("tabs.close", Action::Close, Keys::chords(&[command('w')]));

/// The window's keys for its tabs, in the order Settings lists them: a browser's.
const TABS: [Binding<Action>; 4] = [
    NEW_TAB,
    CLOSE,
    Binding::new("tabs.next", Action::NextTab, Keys::chords(&[Chord::new(ChordKey::Tab).with(ChordMod::Ctrl)])),
    Binding::new(
        "tabs.previous",
        Action::PreviousTab,
        Keys::chords(&[Chord::new(ChordKey::Tab).with(ChordMod::Ctrl).with(ChordMod::Shift)]),
    ),
];

/// The window's keys for how it shows, in the order Settings lists them. The halves' are Apple
/// Mail's chords for its windows on a Mac; elsewhere ⌃⌘ is Ctrl alone, and Ctrl with a digit shows
/// a calendar view. ⌘+ is ⌘⇧= on a US keyboard, so ⌘= grows the text too.
const VIEW: [Binding<Action>; 7] = [
    Binding::new("window.mail", Action::ShowMail, Keys::chords(mac_or(&[command_control('1')], &[alt('1')]))),
    Binding::new("window.calendar", Action::ShowCalendar, Keys::chords(mac_or(&[command_control('2')], &[alt('2')]))),
    SIDEBAR,
    ASSISTANT,
    Binding::new("text.bigger", Action::BiggerText, Keys::chords(&[command('+'), command('=')])),
    Binding::new("text.smaller", Action::SmallerText, Keys::chords(&[command('-')])),
    Binding::new("text.actual-size", Action::ActualSize, Keys::chords(&[command('0')])),
];

/// The window's keys for the list, in the order Settings lists them: the system's arrows, which
/// choose as they go, and Gmail's keys, which move among checked rows and check them.
const LIST: [Binding<Action>; 10] = [
    Binding::new("list.next", Action::Next, Keys::chords(&[Chord::new(ChordKey::Down)])),
    Binding::new("list.previous", Action::Previous, Keys::chords(&[Chord::new(ChordKey::Up)])),
    Binding::new("list.older", Action::Older, Keys::single('j')),
    Binding::new("list.newer", Action::Newer, Keys::single('k')),
    Binding::new(
        "list.choose-next",
        Action::ChooseNext,
        Keys::chords(&[Chord::new(ChordKey::Down).with(ChordMod::Shift)]),
    ),
    Binding::new(
        "list.choose-previous",
        Action::ChoosePrevious,
        Keys::chords(&[Chord::new(ChordKey::Up).with(ChordMod::Shift)]),
    ),
    Binding::new("list.choose-all", Action::ChooseAll, Keys::chords(&[command('a')])),
    Binding::new("list.check", Action::Check, Keys::single('x')),
    Binding::new("list.open", Action::OpenMessage, Keys::single('o').or(&[Chord::new(ChordKey::Enter)])),
    Binding::new("list.close", Action::CloseMessage, Keys::single('u').or(&[Chord::new(ChordKey::Escape)])),
];

/// Gmail's g then a letter, in the order Settings lists them.
const GO: [Binding<Action>; 5] = [
    Binding::new("go.inbox", Action::GoTo(Place::Inbox), Keys::then('g', 'i')),
    Binding::new("go.flagged", Action::GoTo(Place::Flagged), Keys::then('g', 's')),
    Binding::new("go.sent", Action::GoTo(Place::Sent), Keys::then('g', 't')),
    Binding::new("go.drafts", Action::GoTo(Place::Drafts), Keys::then('g', 'd')),
    Binding::new("go.all-mail", Action::GoTo(Place::AllMail), Keys::then('g', 'a')),
];

/// Gmail's * then a letter, in the order Settings lists them.
const PICK: [Binding<Action>; 6] = [
    Binding::new("check.all", Action::Pick(Pick::All), Keys::then('*', 'a')),
    Binding::new("check.none", Action::Pick(Pick::None), Keys::then('*', 'n')),
    Binding::new("check.read", Action::Pick(Pick::Read), Keys::then('*', 'r')),
    Binding::new("check.unread", Action::Pick(Pick::Unread), Keys::then('*', 'u')),
    Binding::new("check.flagged", Action::Pick(Pick::Flagged), Keys::then('*', 's')),
    Binding::new("check.unflagged", Action::Pick(Pick::Unflagged), Keys::then('*', 't')),
];

/// The shortcuts that have another's keys as well, being the one read while both could be: New
/// Event while the calendar shows, for New Message, and Write with AI… while a message is being
/// written, for the assistant beside the mail.
const OVER: [(&str, &str); 2] =
    [(calendar::keys::NEW_EVENT.name, NEW_MESSAGE.name), (composer::ASSIST.name, ASSISTANT.name)];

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
            Self::NewTab => "New Tab",
            Self::Close => "Close Tab",
            Self::NextTab => "Next Tab",
            Self::PreviousTab => "Previous Tab",
            Self::Sidebar => "Show or Hide Sidebar",
            Self::Assistant => "Show or Hide Assistant",
            Self::BiggerText => "Bigger Text",
            Self::SmallerText => "Smaller Text",
            Self::ActualSize => "Actual Size",
            Self::Next => "Next Message",
            Self::Previous => "Previous Message",
            Self::Older => "Older Message",
            Self::Newer => "Newer Message",
            Self::ChooseNext => "Choose Next Too",
            Self::ChoosePrevious => "Choose Previous Too",
            Self::ChooseAll => "Choose All",
            Self::Check => "Check Message",
            Self::OpenMessage => "Open Message",
            Self::CloseMessage => "Close Message",
            Self::Pick(Pick::All) => "Check All",
            Self::Pick(Pick::None) => "Check None",
            Self::Pick(Pick::Read) => "Check Read",
            Self::Pick(Pick::Unread) => "Check Unread",
            Self::Pick(Pick::Flagged) => "Check Flagged",
            Self::Pick(Pick::Unflagged) => "Check Unflagged",
            Self::GoTo(Place::Inbox) => "Go to Inboxes",
            Self::GoTo(Place::Flagged) => "Go to Flagged",
            Self::GoTo(Place::Sent) => "Go to Sent",
            Self::GoTo(Place::Drafts) => "Go to Drafts",
            Self::GoTo(Place::AllMail) => "Go to All Mail",
            Self::Shortcuts => "Keyboard Shortcuts",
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
                | Self::NewTab
                | Self::Close
                | Self::NextTab
                | Self::PreviousTab
                | Self::Sidebar
                | Self::Assistant
                | Self::BiggerText
                | Self::SmallerText
                | Self::ActualSize
        )
    }
}

impl Action {
    /// Whether it does anything while the person is in `half`: getting mail, the assistant beside
    /// the mail, the size of the mail's text and the list's keys are the mail's.
    fn works_in(self, half: Half) -> bool {
        match self {
            Self::GetMail
            | Self::Assistant
            | Self::BiggerText
            | Self::SmallerText
            | Self::ActualSize
            | Self::Next
            | Self::Previous
            | Self::Older
            | Self::Newer
            | Self::ChooseNext
            | Self::ChoosePrevious
            | Self::ChooseAll
            | Self::Check
            | Self::OpenMessage
            | Self::CloseMessage
            | Self::Pick(_)
            | Self::GoTo(_) => half == Half::Mail,
            Self::NewMessage
            | Self::Search
            | Self::Undo
            | Self::Settings
            | Self::Updates
            | Self::ShowMail
            | Self::ShowCalendar
            | Self::NewTab
            | Self::Close
            | Self::NextTab
            | Self::PreviousTab
            | Self::Sidebar
            | Self::Shortcuts => true,
        }
    }

    /// Whether it does anything in `s` as it stands: the tabs' where the window works in tabs. What
    /// doesn't leaves its keys to others.
    fn works_now(self, s: &App) -> bool {
        match self {
            Self::NewTab | Self::NextTab | Self::PreviousTab if !s.has_tabs() => false,
            _ => self.works_in(s.half()),
        }
    }

    /// Where its keys are read.
    fn reads(self) -> Reads {
        if self.works_in(Half::Calendar) { Reads::Window } else { Reads::Mail }
    }
}

/// The window's own keys, table by table, in the order they are read.
fn tables() -> impl Iterator<Item = &'static Binding<Action>> {
    WINDOW.iter().chain(&TABS).chain(&VIEW).chain(&LIST).chain(&GO).chain(&PICK)
}

/// Whether `key` leads others while the mail shows: g and *, as in Gmail.
fn leads(keymap: &Keymap, key: char) -> bool {
    keymap.leads(tables(), key) || reader::leads(keymap, key)
}

pub(crate) fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // The sidebar shows and hides whatever asks over the window: by a chord, as what asks may
    // type the keys pressed on their own, or move by them.
    if !is_bare(ev) && s.keymap.keys(&SIDEBAR).matches(Press::new(ev, None), tx) {
        return run(s, Action::Sidebar, tx);
    }
    if asking(s) {
        return false;
    }
    // On a composer's button, where Tab takes the keyboard, what is typed is meant for the message.
    let typing = tx.text_focused() || composer::holds_keyboard(&s.dock, tx);
    let single = (s.choices.single_keys && !typing).then(|| typed_single(ev, tx)).flatten();
    // Gmail's g and * wait for the key after them, while the mail shows; the calendar has g for
    // its own.
    let led = match s.half() {
        Half::Mail => s.lead.step(single, tx.clock(), |key| leads(&s.keymap, key)),
        Half::Calendar => {
            s.lead = Lead::Idle;
            Led::Key { lead: None }
        }
    };
    let Led::Key { lead } = led else { return true };
    let press = Press { event: ev, single, led: lead };
    // The composer's key for writing with AI is its own while a message is being written, wherever
    // the keyboard is, though the assistant beside the mail has it too.
    if writes_with_ai(s) && s.keymap.keys(&composer::ASSIST).matches(press, tx) {
        return tx.key_repeat() || composer::assist(s);
    }
    // While typing only chords match, and none of the calendar's means anything to a field.
    if s.half() == Half::Calendar
        && !(typing && is_bare(ev))
        && let Some(command) = calendar::keys::command_for(&s.keymap, press, tx)
    {
        return calendar::keys::run(s, command, tx);
    }
    match s.keymap.find(tables().filter(|binding| binding.command.works_now(s)), press, tx) {
        Some(action) if !typing || (action.while_typing() && !is_bare(ev)) => run(s, action, tx),
        // Keys belong to whatever is being typed into, and chords besides these to the menus.
        _ if typing => false,
        // What files and answers a message does so only while the person sees it.
        _ => s.half() == Half::Mail && s.shows_mail() && (reader::on_key(s, press, tx) || page(s, ev, tx)),
    }
}

/// Moves the message being read by a page's keys, or the list while none is. Left to Rune they go
/// by where the pointer rests, or to what scrolls first in the window, the sidebar. What has the
/// keyboard keeps them: they press it, or move what it is in.
fn page(s: &App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(by) = Paging::of(ev).filter(|_| tx.focused().is_none()) else { return false };
    if s.shows_pane(Shows::Page) && reader::page(s, by, tx) {
        return true;
    }
    let lists = s.shows_pane(Shows::List);
    if lists {
        message_list::page(s, by, tx);
    }
    lists
}

/// Whether the reader, the calendar, a composer or the Outbox asks something over the window (a
/// menu, a month, a list, a question), Settings or the account sheet is open, or the window says
/// what quitting waits for, or asks about it: nothing behind it moves, by key or from the menu bar, but the sidebar.
pub(crate) fn asking(s: &App) -> bool {
    s.reader.is_asking()
        || s.calendar.half.is_asking()
        || s.dock.is_asking()
        || s.outbox.is_open()
        || s.settings.is_open()
        || s.account_sheet.is_open()
        || s.quitting.has_dialog()
}

/// `action` as the menu bar offers it now, with its keys: Settings… as a Mac names the item that
/// opens it, the sidebar's and the updates' as what they would do, and whether there is a message
/// to write (an account to write from), a server to get mail from, mail or a calendar to search, a
/// half to show, a size left for the text to take, or a copy that keeps itself current. Whether
/// anything asks over the window is the menu bar's to weigh ([`asking`]).
pub(super) fn offer(s: &App, action: Action) -> Offer<Action> {
    let keys = tables().find(|binding| binding.command == action).map_or(Keys::NONE, |binding| s.keymap.keys(binding));
    // While the calendar shows, a key it has is its alone: New Message's are New Event's.
    let keys = if s.half() == Half::Calendar { calendar::keys::left_of(keys, &s.keymap) } else { keys };
    // While a message is being written a key the assistant shares with Write with AI…, the
    // composer's, reads beside that ([`composing`]).
    let keys = if action == Action::Assistant && writes_with_ai(s) {
        keys.without(&s.keymap.keys(&composer::ASSIST))
    } else {
        keys
    };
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
            let title = if s.shows_pane(Shows::Chat) { "Hide Assistant" } else { "Show Assistant" };
            (title, s.half() == Half::Mail && s.mail == Mail::Open && assistant::offered(s))
        }
        Action::Close => match s.closes() {
            Closes::Tab => (action.title(), true),
            Closes::Nothing => (action.title(), false),
            Closes::Window => ("Close Window", true),
        },
        Action::NewTab => (action.title(), s.has_panes() && s.has_tabs()),
        Action::NextTab | Action::PreviousTab => (action.title(), s.has_panes() && s.workspace.tabs().len() > 1),
        Action::NewMessage => (action.title(), !s.store.accounts().is_empty()),
        Action::GetMail => (action.title(), s.can_get_mail()),
        Action::ShowMail => (action.title(), s.half() != Half::Mail),
        Action::ShowCalendar => (action.title(), s.half() != Half::Calendar),
        Action::Search if s.half() == Half::Calendar => (action.title(), true),
        Action::Search | Action::ChooseAll => (action.title(), s.mail == Mail::Open),
        Action::CloseMessage => (action.title(), !s.selection.is_empty()),
        Action::BiggerText => (action.title(), s.text_scale.bigger().is_some()),
        Action::SmallerText => (action.title(), s.text_scale.smaller().is_some()),
        Action::ActualSize => (action.title(), !s.text_scale.is_actual()),
        _ => (action.title(), true),
    };
    Offer { command: action, title, keys, enabled }
}

/// Whether the keys of Write with AI…, the composer's, are read wherever the keyboard is: while a
/// message is being written. The assistant beside the mail has those it shares otherwise.
fn writes_with_ai(s: &App) -> bool {
    s.dock.takes_text()
}

/// The composer's `offer` as the menu bar shows it: Write with AI… has a key it shares with the
/// assistant beside the mail only while a message is being written, the assistant having it
/// otherwise ([`offer`]), so the key is one item's.
pub(super) fn composing(s: &App, offer: Offer<composer::Command>) -> Offer<composer::Command> {
    if offer.command != composer::Command::Assist || writes_with_ai(s) {
        return offer;
    }
    Offer { keys: offer.keys.without(&s.keymap.keys(&ASSISTANT)), ..offer }
}

/// Every key that works in `s`, as Settings lists them and the person has them: the window's for the
/// mail, the list and its tabs (where it works in tabs), the reader's, the calendar's, the window's
/// for how it shows, then the composer's.
pub(crate) fn shortcuts(s: &App) -> Vec<ShortcutGroup> {
    let keymap = &s.keymap;
    let listed = |table: &[Binding<Action>]| -> Vec<Shortcut> {
        table.iter().map(|binding| keymap.shortcut(binding, binding.command.title(), binding.command.reads())).collect()
    };
    let mut groups = vec![
        ShortcutGroup { title: "Mail", shortcuts: listed(&WINDOW) },
        ShortcutGroup { title: "Message List", shortcuts: [listed(&LIST), listed(&PICK)].concat() },
        ShortcutGroup { title: "Go To", shortcuts: listed(&GO) },
    ];
    let mut view = listed(&VIEW);
    if s.has_tabs() {
        groups.push(ShortcutGroup { title: "Tabs", shortcuts: listed(&TABS) });
    } else {
        view.push(keymap.shortcut(&CLOSE, "Close Window", CLOSE.command.reads()));
    }
    groups.extend(reader::shortcuts(keymap));
    groups.push(calendar::keys::shortcuts(keymap));
    groups.push(ShortcutGroup { title: "View", shortcuts: view });
    groups.push(composer::shortcuts(keymap));
    for shortcut in groups.iter_mut().flat_map(|group| &mut group.shortcuts) {
        shortcut.over = OVER.iter().find(|(name, _)| *name == shortcut.name).map(|&(_, under)| under);
    }
    groups
}

/// Every shortcut that works in `s`, first the one that has a key the person put on two. The tabs' come
/// last: while the window has none they aren't listed, so nobody asks before their keys go to another.
pub(crate) fn shortcuts_by_claim(s: &App) -> Vec<Shortcut> {
    let mut shortcuts: Vec<Shortcut> = shortcuts(s).into_iter().flat_map(|group| group.shortcuts).collect();
    shortcuts.sort_by_key(|shortcut| TABS.iter().any(|binding| binding.name == shortcut.name));
    shortcuts
}

/// Does `action`. False when it does nothing.
pub(super) fn run(s: &mut App, action: Action, tx: &mut Tx) -> bool {
    match action {
        Action::NewMessage => s.new_message(),
        Action::GetMail => s.get_mail(),
        // From the search field too: it selects what was typed, to type over. The calendar's
        // heads its sidebar, which shows to hold it.
        Action::Search if s.half() == Half::Calendar => {
            room::show(s);
            s.calendar.half.focus_search();
            true
        }
        Action::Search if s.mail == Mail::Open => {
            s.workspace.open(Shows::List);
            message_list::focus_search(s);
            true
        }
        Action::Undo => s.undo(tx.clock()),
        Action::Sidebar => {
            room::toggle(s);
            true
        }
        Action::Assistant => s.mail == Mail::Open && assistant::toggle(s),
        Action::NewTab if s.has_panes() => s.new_tab(),
        Action::Close => s.close_current(tx),
        Action::NextTab if s.has_panes() => s.step_tab(1),
        Action::PreviousTab if s.has_panes() => s.step_tab(-1),
        Action::Settings => {
            s.settings.open();
            true
        }
        // Checking opens Settings › General, whose row tells how the look goes.
        Action::Updates => match s.updates_offer() {
            Some(UpdatesOffer::Restart(_)) => {
                s.install_update();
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
        Action::Older => message_list::move_on(s, 1),
        Action::Newer => message_list::move_on(s, -1),
        Action::Check => message_list::check(s),
        Action::OpenMessage => message_list::open(s),
        Action::Pick(pick) => s.mail == Mail::Open && message_list::pick(s, pick),
        Action::GoTo(place) => go_to(s, place),
        Action::Shortcuts => {
            s.settings.open();
            s.settings.show(Page::Shortcuts);
            true
        }
        Action::ChooseNext => message_list::extend(s, 1),
        Action::ChoosePrevious => message_list::extend(s, -1),
        // Selected text in the reader keeps ⌘A, to select all of that text.
        Action::ChooseAll if s.mail == Mail::Open && tx.text_selection().is_none() => {
            message_list::choose_all(s);
            true
        }
        // Back to the list, where the window has no room for both.
        Action::CloseMessage => {
            let closed = message_list::close(s);
            if closed && s.workspace.tab().has_open(Shows::List) {
                s.workspace.open(Shows::List);
            }
            closed
        }
        Action::Search | Action::ChooseAll | Action::NewTab | Action::NextTab | Action::PreviousTab => false,
    }
}

/// Shows `place`'s mail, as the sidebar does when it is chosen there. False when there is no
/// such place: Drafts, with no account that keeps them.
fn go_to(s: &mut App, place: Place) -> bool {
    let scope = match place {
        Place::Inbox => Scope::AllInboxes,
        Place::Flagged => Scope::Flagged,
        Place::Sent => Scope::AllSent,
        Place::AllMail => Scope::AllMail,
        Place::Drafts => {
            let account = s.shown_account().or_else(|| s.store.accounts().first().map(|account| account.id));
            let drafts = account.and_then(|account| s.store.mailbox_with_role(account, MailboxRole::Drafts));
            let Some(drafts) = drafts else { return false };
            Scope::Mailbox(drafts.id)
        }
    };
    s.show_scope(scope);
    true
}

/// Shows `half`. False when it shows already.
fn show(s: &mut App, half: Half) -> bool {
    let other = s.half() != half;
    s.show_half(half);
    other
}

/// `key` with ⌘ on a Mac, Ctrl elsewhere.
const fn command(key: char) -> Chord {
    Chord::new(ChordKey::Char(key)).with(ChordMod::Primary)
}

/// `key` with ⌃⌘, on a Mac.
const fn command_control(key: char) -> Chord {
    command(key).with(ChordMod::Ctrl)
}

const fn alt(key: char) -> Chord {
    Chord::new(ChordKey::Char(key)).with(ChordMod::Alt)
}

#[cfg(test)]
mod tests;
