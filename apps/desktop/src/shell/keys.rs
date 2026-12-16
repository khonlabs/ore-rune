//! Keys that work anywhere in the window, after the focused control has passed on them. While the
//! person is in the calendar, its own come first ([`calendar::keys`]: c or ⌘N for a new event, d, w, m, y and
//! a or ⌘1 to ⌘5 for its views, t for today, j and k for the pages either side, ⌘+ and ⌘- for its
//! hours), and a key it has is its alone. Then the window's own ([`WINDOW`], [`VIEW`], [`LIST`],
//! [`GO`], [`PICK`]): c or ⌘N writes a new message, ⇧⌘N gets new mail, / or ⌘F searches the half
//! that shows, z or ⌘Z takes back the last change, ⌘, opens Settings and ? its list of keys, ⌃⌘1
//! and ⌃⌘2 (Alt+1 and Alt+2 off a Mac) show the mail and the calendar, ⌘+ (or ⌘=) and ⌘- set what
//! messages say larger and smaller and ⌘0 back as written. For the list alone: ↓ and ↑ open the
//! next row and the one before, ⇧↓ and ⇧↑ choose the rows they pass over, ⌘A every row; Gmail's x
//! checks the row the keyboard is on, j and k move it (opening the row there until several are
//! checked), o or Return opens it, u or Escape closes the open message or lets go of the chosen
//! ones, g then i, s, t, d or a goes to the Inboxes, Flagged, Sent, Drafts or All Mail, and * then
//! a, n, r, u, s or t checks every row, none, the read, unread, flagged or unflagged ones. g and *
//! wait for the key after them ([`Lead`]). Then, while the mail shows, the reader's, on the chosen
//! messages: e archives, ⌫ moves to Trash, r or ⌘R replies, ; opens up the whole conversation (see
//! [`reader::on_key`]). ⌘T opens a tab and ⌘W closes the pane the person is in, or the tab, ⌃Tab
//! and ⌃⇧Tab go from tab to tab, and ⌘[ and ⌘] go back and forward through the mail the tab has
//! been at. ⇧⌘B shows and hides the sidebar whatever else is going on. ⌘J shows and
//! hides the assistant beside the mail; pressed in a composer it is the composer's, which writes
//! with AI there.
//!
//! Single keys act only while the person keeps them on and nothing takes typing; Settings lists
//! every key from the same tables ([`shortcuts`]), and the menu bar offers what they do
//! ([`offer`], `menus`).

mod latin;

use ore_core::{MailboxRole, Scope};
use ore_feature_assistant as assistant;
use ore_feature_calendar as calendar;
use ore_feature_composer as composer;
use ore_feature_message_list::{self as message_list, Pick};
use ore_feature_reader as reader;
use ore_feature_settings::{self as settings, Page, UpdatesOffer};
use ore_feature_workspace::{Shows, Way};
use ore_ui::keys::{Keys, Lead, Led, Offer, Press, Shortcut, ShortcutGroup, mac_or};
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
    /// Opens another tab, home.
    NewTab,
    /// Closes the pane the person is in, or the tab where it has one.
    Close,
    NextTab,
    PreviousTab,
    Back,
    Forward,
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
pub(crate) const NEW_MESSAGE: Keys = Keys::single('c').or(&[command(ChordKey::Char('n'))]);
/// ⇧⌘N: asks every server what changed, now. The chord works from wherever the keyboard is.
pub(crate) const GET_MAIL: Keys = Keys::chords(&[command(ChordKey::Char('n')).with(ChordMod::Shift)]);
/// ⌘J: shows and hides the assistant beside the mail. A message being written takes the key, to
/// write with AI there.
pub(crate) const ASSISTANT: Keys = Keys::chords(&[command(ChordKey::Char('j'))]);
/// ⌘T: another tab.
pub(crate) const NEW_TAB: Keys = Keys::chords(&[command(ChordKey::Char('t'))]);
/// ⌘W: closes the pane the person is in, or the tab.
pub(crate) const CLOSE: Keys = Keys::chords(&[command(ChordKey::Char('w'))]);
/// ⌘[ and ⌘]: back and forward. A message being written takes them, to indent.
pub(crate) const BACK: Keys = Keys::chords(&[command(ChordKey::Char('['))]);
pub(crate) const FORWARD: Keys = Keys::chords(&[command(ChordKey::Char(']'))]);
/// / or ⌘F: the search of what the person is in.
pub(crate) const SEARCH: Keys = Keys::single('/').or(&[command(ChordKey::Char('f'))]);
/// No keys.
const NONE: Keys = Keys::chords(&[]);
/// z or ⌘Z: takes back the last change.
pub(crate) const UNDO: Keys = Keys::single('z').or(&[command(ChordKey::Char('z'))]);

/// The window's keys for the mail, in the order Settings lists them.
const WINDOW: [(Action, Keys); 5] = [
    (Action::NewMessage, NEW_MESSAGE),
    (Action::GetMail, GET_MAIL),
    (Action::Search, SEARCH),
    (Action::Undo, UNDO),
    (Action::Settings, Keys::chords(&[settings::OPEN])),
];

/// The window's keys for its tabs, in the order Settings lists them: a browser's.
const TABS: [(Action, Keys); 6] = [
    (Action::NewTab, NEW_TAB),
    (Action::Close, CLOSE),
    (Action::NextTab, Keys::chords(&[Chord::new(ChordKey::Tab).with(ChordMod::Ctrl)])),
    (Action::PreviousTab, Keys::chords(&[Chord::new(ChordKey::Tab).with(ChordMod::Ctrl).with(ChordMod::Shift)])),
    (Action::Back, BACK),
    (Action::Forward, FORWARD),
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

/// The window's keys for the list, in the order Settings lists them: the system's arrows, which
/// choose as they go, and Gmail's keys, which move among checked rows and check them.
const LIST: [(Action, Keys); 10] = [
    (Action::Next, Keys::chords(&[Chord::new(ChordKey::Down)])),
    (Action::Previous, Keys::chords(&[Chord::new(ChordKey::Up)])),
    (Action::Older, Keys::single('j')),
    (Action::Newer, Keys::single('k')),
    (Action::ChooseNext, Keys::chords(&[Chord::new(ChordKey::Down).with(ChordMod::Shift)])),
    (Action::ChoosePrevious, Keys::chords(&[Chord::new(ChordKey::Up).with(ChordMod::Shift)])),
    (Action::ChooseAll, Keys::chords(&[command(ChordKey::Char('a'))])),
    (Action::Check, Keys::single('x')),
    (Action::OpenMessage, Keys::single('o').or(&[Chord::new(ChordKey::Enter)])),
    (Action::CloseMessage, Keys::single('u').or(&[Chord::new(ChordKey::Escape)])),
];

/// Gmail's g then a letter, in the order Settings lists them.
const GO: [(Action, Keys); 5] = [
    (Action::GoTo(Place::Inbox), Keys::then('g', 'i')),
    (Action::GoTo(Place::Flagged), Keys::then('g', 's')),
    (Action::GoTo(Place::Sent), Keys::then('g', 't')),
    (Action::GoTo(Place::Drafts), Keys::then('g', 'd')),
    (Action::GoTo(Place::AllMail), Keys::then('g', 'a')),
];

/// Gmail's * then a letter, in the order Settings lists them.
const PICK: [(Action, Keys); 6] = [
    (Action::Pick(Pick::All), Keys::then('*', 'a')),
    (Action::Pick(Pick::None), Keys::then('*', 'n')),
    (Action::Pick(Pick::Read), Keys::then('*', 'r')),
    (Action::Pick(Pick::Unread), Keys::then('*', 'u')),
    (Action::Pick(Pick::Flagged), Keys::then('*', 's')),
    (Action::Pick(Pick::Unflagged), Keys::then('*', 't')),
];

/// ?: every key, in Settings.
const SHORTCUTS: [(Action, Keys); 1] = [(Action::Shortcuts, Keys::single('?'))];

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
            Self::Close => "Close Pane or Tab",
            Self::NextTab => "Next Tab",
            Self::PreviousTab => "Previous Tab",
            Self::Back => "Back",
            Self::Forward => "Forward",
            Self::Sidebar => "Show or Hide Sidebar",
            Self::Assistant => "Show or Hide Chat",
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
                | Self::Back
                | Self::Forward
                | Self::Sidebar
                | Self::Assistant
                | Self::BiggerText
                | Self::SmallerText
                | Self::ActualSize
        )
    }
}

impl Action {
    /// Whether it does anything while the person is in `half`: getting mail, the way back through
    /// it, the size of its text and the list's keys are the mail's.
    fn works_in(self, half: Half) -> bool {
        match self {
            Self::GetMail
            | Self::Back
            | Self::Forward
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
            | Self::Assistant
            | Self::Shortcuts => true,
        }
    }
}

/// The window's own keys, table by table, in the order they are read.
fn tables() -> impl Iterator<Item = &'static (Action, Keys)> {
    WINDOW.iter().chain(&TABS).chain(&VIEW).chain(&LIST).chain(&GO).chain(&PICK).chain(&SHORTCUTS)
}

/// Whether `key` leads others while the mail shows: g and *, as in Gmail.
fn leads(key: char) -> bool {
    tables().any(|(action, keys)| action.works_in(Half::Mail) && keys.lead == Some(key))
}

pub(crate) fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if shell::is_sidebar_toggle(ev) {
        return run(s, Action::Sidebar, tx);
    }
    if asking(s) {
        return false;
    }
    let typing = tx.text_focused();
    let single = single_key(s, ev, tx);
    // Gmail's g and * wait for the key after them, while the mail shows; the calendar has g for
    // its own.
    let led = match s.half() {
        Half::Mail => s.lead.step(single, tx.clock(), leads),
        Half::Calendar => {
            s.lead = Lead::Idle;
            Led::Key { lead: None }
        }
    };
    let Led::Key { lead } = led else { return true };
    let press = Press { event: ev, single, led: lead };
    // The assistant's key is the composer's while the person is in a message being written,
    // whether or not the keyboard is: it helps with the writing then.
    let writes = writes(s);
    if writes && ASSISTANT.matches(press, tx) {
        return tx.key_repeat() || composer::assist(s);
    }
    // While typing only chords match, and none of the calendar's means anything to a field.
    if s.half() == Half::Calendar
        && let Some(command) = calendar::keys::command_for(press, tx)
    {
        return calendar::keys::run(s, command, tx);
    }
    let its_own = |keys: &Keys| !(writes && composer::takes(keys));
    match tables().find(|(action, keys)| action.works_in(s.half()) && its_own(keys) && keys.matches(press, tx)) {
        Some(&(action, _)) if !typing || action.while_typing() => run(s, action, tx),
        // Keys belong to whatever is being typed into, and chords besides these to the menus.
        _ if typing => false,
        // What files and answers a message does so only while the person sees it.
        _ => s.half() == Half::Mail && s.shows_mail() && reader::on_key(s, press, tx),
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
    // While the calendar shows, a key it has is its alone: New Message's are New Event's. So is one
    // of a message being written: the assistant's reads beside Write with AI… then
    // ([`composing`]), and the ways' indent.
    let taken = (s.half() == Half::Calendar && calendar::keys::takes(&keys)) || (writes(s) && composer::takes(&keys));
    let keys = if taken { NONE } else { keys };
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
            (title, s.mail == Mail::Open)
        }
        Action::Close if !s.has_panes() => ("Close Window", true),
        Action::Close => {
            let alone = s.workspace.tab().panes().len() == 1;
            (if alone { "Close Tab" } else { "Close Pane" }, true)
        }
        Action::NewTab => (action.title(), s.has_panes()),
        Action::NextTab | Action::PreviousTab => (action.title(), s.has_panes() && s.workspace.tabs().len() > 1),
        Action::Back => (action.title(), s.workspace.can_go(Way::Back)),
        Action::Forward => (action.title(), s.workspace.can_go(Way::Forward)),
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

/// Whether the person is in a message being written: its pane is the one they used last. The keys
/// its composer has are its alone then, the assistant's among them, its Write with AI….
fn writes(s: &App) -> bool {
    let used = s.workspace.tab().focused();
    used.is_some_and(|pane| matches!(pane.shows, Shows::Draft(_))) && s.dock.takes_text()
}

/// The composer's `offer` as the menu bar shows it: Write with AI… has the assistant's key only
/// while the person is in a message being written, the assistant beside the mail having it otherwise
/// ([`offer`]), so the key is one item's.
pub(super) fn composing(s: &App, offer: Offer<composer::Command>) -> Offer<composer::Command> {
    let elsewhere = offer.command == composer::Command::Assist && !writes(s);
    Offer { keys: if elsewhere { NONE } else { offer.keys }, ..offer }
}

/// Every key, as Settings lists them: the window's for the mail, the list and its tabs, the reader's, the
/// calendar's, the window's for how it shows, then the composer's.
pub(crate) fn shortcuts() -> Vec<ShortcutGroup> {
    let listed = |table: &[(Action, Keys)]| -> Vec<Shortcut> {
        table.iter().map(|&(action, keys)| Shortcut { does: action.title(), keys }).collect()
    };
    let mut groups = vec![
        ShortcutGroup { title: "Mail", shortcuts: [listed(&WINDOW), listed(&SHORTCUTS)].concat() },
        ShortcutGroup { title: "Message List", shortcuts: [listed(&LIST), listed(&PICK)].concat() },
        ShortcutGroup { title: "Go To", shortcuts: listed(&GO) },
        ShortcutGroup { title: "Tabs and Panes", shortcuts: listed(&TABS) },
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
        Action::Assistant if s.mail == Mail::Open => {
            assistant::toggle(s);
            true
        }
        Action::NewTab if s.has_panes() => {
            s.new_tab();
            true
        }
        Action::Close => {
            s.close_current(tx);
            true
        }
        Action::NextTab if s.has_panes() => s.step_tab(1),
        Action::PreviousTab if s.has_panes() => s.step_tab(-1),
        Action::Back => s.go(Way::Back),
        Action::Forward => s.go(Way::Forward),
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
        Action::Assistant
        | Action::Search
        | Action::ChooseAll
        | Action::NewTab
        | Action::NextTab
        | Action::PreviousTab => false,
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
