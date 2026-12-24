//! The calendar's keys, and what the menu bar offers of it ([`Command`]): New Event (c, Google
//! Calendar's, or ⌘N, Apple Calendar's; the mail's New Message keys, which the calendar takes while
//! it shows), Quick Event (⌥⌘N) and Save Event (⌘S) in the editor, the views (d, w, m, y and a,
//! Google Calendar's, or ⌘1 to ⌘5, Apple Calendar's), Today (t), Go to Date… (g, ⇧⌘T), the pages
//! either side (j and k, or ⌥⌘→ and ⌥⌘← on a Mac and Ctrl+PgDn and Ctrl+PgUp elsewhere, where ⌃⌥
//! with an arrow changes workspace, and ← and →), Refresh Calendars (⌘R or ⇧⌘N, the mail's Get All
//! New Mail), how tall an hour of the day and the week is (⌘+ or ⌘=, ⌘- and ⌘0, the chords of the
//! mail's text size), picking the next or the previous of the events the page draws (↓ or Tab, ↑ or
//! ⇧Tab; past either end Tab moves on through the window's controls), and the event picked: Open
//! Event (e, ⌘O or Return) shows its details, Edit Event (⌘E), Duplicate Event (⌘D), Join Video
//! Call (⇧⌘J), Email Guests…, Accept, Maybe and Decline, ⌥ with an arrow moves it a quarter hour
//! earlier or later or to the day before or after, as dragging it would, Delete Event (⌫, ⌦ or ⌘⌫,
//! the mail's Trash and Apple Calendar's), Copy, Cut and Paste Event (⌘C, ⌘X, ⌘V, text's while it
//! is typed or selected), and Escape lets go of it. While the editor is open, what would change the
//! event picked behind it waits: its details, its answer, its time, deleting it.
//!
//! One table, read by the person's own keys where they changed them: the window runs presses
//! through it while the calendar shows, Settings lists it and the menu bar offers it. A field being typed in keeps the keys held without ⌘, ⌃ or ⌥, and ⌥ with
//! the arrows, which move its caret.

use ore_calendar::event::{EventId, Response};
use ore_calendar::moving::QUARTER_HOUR;
use ore_ui::keys::{Binding, Keymap, Keys, Offer, Press, Reads, ShortcutGroup, is_bare, mac_or};
use rune::{Chord, ChordKey, ChordMod, Tx};

use crate::actions::{self, Actions};
use crate::header::{go_to_today, move_page, show};
use crate::{CalendarHost, HourHeight, Kind, Page, clipboard, editor, go_to, quick_event, time_grid};

/// What the calendar does from a key or from the menu bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Opens a new event in the editor.
    NewEvent,
    /// Opens Quick Event's field, to add an event in a sentence.
    QuickEvent,
    /// Saves the event in the editor.
    Save,
    /// Shows the view, around the same day.
    Show(Kind),
    Today,
    GoToDate,
    Previous,
    Next,
    /// Asks every account's calendar service what changed, now.
    Refresh,
    ZoomIn,
    ZoomOut,
    ActualZoom,
    /// Picks the next of the events the page draws, as the keyboard goes through them.
    NextEvent,
    /// Picks the previous of the events the page draws.
    PreviousEvent,
    /// Shows the details of the event picked.
    OpenEvent,
    /// Opens the event picked in the editor.
    Edit,
    /// Opens a copy of the event picked in the editor.
    Duplicate,
    /// Joins the video call of the event picked.
    JoinCall,
    /// Opens a message to the guests of the event picked.
    EmailGuests,
    /// Answers the invitation to the event picked.
    Accept,
    Maybe,
    Decline,
    /// Moves the event picked a step.
    Nudge(Nudge),
    /// Keeps the event picked to paste.
    Copy,
    /// Keeps the event picked to paste, and deletes it.
    Cut,
    /// Adds a copy of the event kept.
    Paste,
    /// Deletes the event picked.
    Delete,
    /// Lets go of the event picked.
    Deselect,
}

/// A step the event picked takes from the keyboard, as dragging it would take it: a quarter hour
/// down or up the hours, or a day across them. An event of whole days moves by days alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nudge {
    Earlier,
    Later,
    DayBefore,
    DayAfter,
}

impl Nudge {
    pub(crate) const ALL: [Self; 4] = [Self::Earlier, Self::Later, Self::DayBefore, Self::DayAfter];

    /// How far it moves the event: days, and minutes.
    pub(crate) const fn by(self) -> (i32, i32) {
        match self {
            Self::Earlier => (0, -QUARTER_HOUR),
            Self::Later => (0, QUARTER_HOUR),
            Self::DayBefore => (-1, 0),
            Self::DayAfter => (1, 0),
        }
    }

    /// What it does, as the menus and a screen reader name it.
    pub(crate) fn title(self) -> &'static str {
        Command::Nudge(self).title()
    }

    /// Its name among an event's actions.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Earlier => "earlier",
            Self::Later => "later",
            Self::DayBefore => "day-before",
            Self::DayAfter => "day-after",
        }
    }
}

/// c or ⌘N: a new event.
pub const NEW_EVENT: Binding<Command> =
    Binding::new("calendar.new-event", Command::NewEvent, Keys::single('c').or(&[command('n')]));

/// ⌥⌘N: Quick Event, a new event in a sentence.
pub(crate) const QUICK_EVENT: Binding<Command> =
    Binding::new("calendar.quick-event", Command::QuickEvent, Keys::chords(&[command_option(ChordKey::Char('n'))]));

/// ⌘S: saves the event in the editor, whose Save button names it.
pub(crate) const SAVE: Binding<Command> =
    Binding::new("calendar.save-event", Command::Save, Keys::chords(&[command('s')]));

/// The editor, in the order the File menu offers it.
const EDITING: [Binding<Command>; 3] = [NEW_EVENT, QUICK_EVENT, SAVE];

/// The views, in the order the header and the View menu offer them.
const VIEWS: [Binding<Command>; 5] = [
    Binding::new("calendar.day", Command::Show(Kind::Day), Keys::single('d').or(&[command('1')])),
    Binding::new("calendar.week", Command::Show(Kind::Week), Keys::single('w').or(&[command('2')])),
    Binding::new("calendar.month", Command::Show(Kind::Month), Keys::single('m').or(&[command('3')])),
    Binding::new("calendar.year", Command::Show(Kind::Year), Keys::single('y').or(&[command('4')])),
    Binding::new("calendar.schedule", Command::Show(Kind::Schedule), Keys::single('a').or(&[command('5')])),
];

/// Moving through the pages, in the order the Calendar menu offers it.
const PAGES: [Binding<Command>; 4] = [
    Binding::new("calendar.today", Command::Today, Keys::single('t')),
    Binding::new("calendar.go-to-date", Command::GoToDate, Keys::single('g').or(&[command('t').with(ChordMod::Shift)])),
    Binding::new(
        "calendar.previous",
        Command::Previous,
        Keys::single('k').or(mac_or(
            &[command_option(ChordKey::Left), Chord::new(ChordKey::Left)],
            &[ctrl(ChordKey::PageUp), Chord::new(ChordKey::Left)],
        )),
    ),
    Binding::new(
        "calendar.next",
        Command::Next,
        Keys::single('j').or(mac_or(
            &[command_option(ChordKey::Right), Chord::new(ChordKey::Right)],
            &[ctrl(ChordKey::PageDown), Chord::new(ChordKey::Right)],
        )),
    ),
];

/// ⌘R or ⇧⌘N: asks every calendar service what changed, now, as the mail's Get All New Mail does.
pub(crate) const REFRESH: Binding<Command> = Binding::new(
    "calendar.refresh",
    Command::Refresh,
    Keys::chords(&[command('r'), command('n').with(ChordMod::Shift)]),
);

/// Asking the calendar services.
const SERVICES: [Binding<Command>; 1] = [REFRESH];

/// How tall an hour is, in the order the View menu offers it. ⌘+ is ⌘⇧= on a US keyboard, so ⌘=
/// zooms in too.
const ZOOM: [Binding<Command>; 3] = [
    Binding::new("calendar.zoom-in", Command::ZoomIn, Keys::chords(&[command('+'), command('=')])),
    Binding::new("calendar.zoom-out", Command::ZoomOut, Keys::chords(&[command('-')])),
    Binding::new("calendar.actual-size", Command::ActualZoom, Keys::chords(&[command('0')])),
];

/// Going through the events the page draws: no menu offers it.
const PICKING: [Binding<Command>; 2] = [
    Binding::new(
        "calendar.next-event",
        Command::NextEvent,
        Keys::chords(&[Chord::new(ChordKey::Down), Chord::new(ChordKey::Tab)]),
    ),
    Binding::new(
        "calendar.previous-event",
        Command::PreviousEvent,
        Keys::chords(&[Chord::new(ChordKey::Up), Chord::new(ChordKey::Tab).with(ChordMod::Shift)]),
    ),
];

/// The event picked, in the order the Event menu offers it. Escape lets go of it once its details
/// are closed: they hear it first, wherever the keyboard is.
const EVENTS: [Binding<Command>; 14] = [
    Binding::new(
        "calendar.open-event",
        Command::OpenEvent,
        Keys::single('e').or(&[command('o'), Chord::new(ChordKey::Enter)]),
    ),
    Binding::new("calendar.edit-event", Command::Edit, Keys::chords(&[command('e')])),
    Binding::new("calendar.duplicate-event", Command::Duplicate, Keys::chords(&[command('d')])),
    Binding::new("calendar.join-call", Command::JoinCall, Keys::chords(&[command('j').with(ChordMod::Shift)])),
    Binding::new("calendar.email-guests", Command::EmailGuests, Keys::NONE),
    Binding::new("calendar.accept", Command::Accept, Keys::NONE),
    Binding::new("calendar.maybe", Command::Maybe, Keys::NONE),
    Binding::new("calendar.decline", Command::Decline, Keys::NONE),
    Binding::new("calendar.move-earlier", Command::Nudge(Nudge::Earlier), Keys::chords(&[option(ChordKey::Up)])),
    Binding::new("calendar.move-later", Command::Nudge(Nudge::Later), Keys::chords(&[option(ChordKey::Down)])),
    Binding::new("calendar.move-day-before", Command::Nudge(Nudge::DayBefore), Keys::chords(&[option(ChordKey::Left)])),
    Binding::new("calendar.move-day-after", Command::Nudge(Nudge::DayAfter), Keys::chords(&[option(ChordKey::Right)])),
    Binding::new(
        "calendar.delete-event",
        Command::Delete,
        Keys::chords(&[
            Chord::new(ChordKey::Backspace),
            Chord::new(ChordKey::Delete),
            Chord::new(ChordKey::Backspace).with(ChordMod::Primary),
        ]),
    ),
    Binding::new("calendar.deselect-event", Command::Deselect, Keys::chords(&[Chord::new(ChordKey::Escape)])),
];

impl Command {
    /// Whether it is Copy, Cut or Paste, whose keys text keeps while it is typed or selected.
    pub(crate) fn is_clipboard(self) -> bool {
        matches!(self, Self::Copy | Self::Cut | Self::Paste)
    }

    /// What it does, as Settings, the menu bar and the toolbar name it.
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::NewEvent => "New Event",
            Self::QuickEvent => "Quick Event",
            Self::Save => "Save Event",
            Self::Show(kind) => kind.title(),
            Self::Today => "Go to Today",
            Self::GoToDate => "Go to Date…",
            Self::Previous => "Previous",
            Self::Next => "Next",
            Self::Refresh => "Refresh Calendars",
            Self::ZoomIn => "Zoom In",
            Self::ZoomOut => "Zoom Out",
            Self::ActualZoom => "Actual Size",
            Self::NextEvent => "Next Event",
            Self::PreviousEvent => "Previous Event",
            Self::OpenEvent => "Open Event",
            Self::Edit => "Edit Event",
            Self::Duplicate => "Duplicate Event",
            Self::JoinCall => "Join Video Call",
            Self::EmailGuests => "Email Guests…",
            Self::Accept => "Accept",
            Self::Maybe => "Maybe",
            Self::Decline => "Decline",
            Self::Nudge(Nudge::Earlier) => "Move 15 Minutes Earlier",
            Self::Nudge(Nudge::Later) => "Move 15 Minutes Later",
            Self::Nudge(Nudge::DayBefore) => "Move to the Day Before",
            Self::Nudge(Nudge::DayAfter) => "Move to the Day After",
            Self::Copy => "Copy Event",
            Self::Cut => "Cut Event",
            Self::Paste => "Paste Event",
            Self::Delete => "Delete Event",
            Self::Deselect => "Deselect Event",
        }
    }
}

/// Copy, Cut and Paste of events. A field being typed in, or text selected, keeps these keys: the
/// menu bar offers them without keys, for its own to stay the text's.
const CLIPBOARD: [Binding<Command>; 3] = [
    Binding::new("calendar.copy-event", Command::Copy, Keys::chords(&[command('c')])),
    Binding::new("calendar.cut-event", Command::Cut, Keys::chords(&[command('x')])),
    Binding::new("calendar.paste-event", Command::Paste, Keys::chords(&[command('v')])),
];

/// Every key of the calendar's, table by table.
fn tables() -> impl Iterator<Item = &'static Binding<Command>> {
    EDITING
        .iter()
        .chain(&VIEWS)
        .chain(&PAGES)
        .chain(&SERVICES)
        .chain(&ZOOM)
        .chain(&PICKING)
        .chain(&EVENTS)
        .chain(&CLIPBOARD)
}

/// The command `press` asks for by `keymap`, if any. While the calendar shows, a key it has is its alone,
/// whether or not the command would do anything: ⌘+ zooms, and never grows the hidden mail's text.
/// A key held without ⌘, ⌃ or ⌥ is the field's while one is typed in: an arrow moves its caret.
pub fn command_for(keymap: &Keymap, press: Press<'_>, tx: &Tx) -> Option<Command> {
    if tx.text_focused() && is_bare(press.event) {
        return None;
    }
    let texts = tx.text_focused() || tx.text_selection().is_some();
    let command = keymap.find(tables(), press, tx)?;
    (!(texts && command.is_clipboard())).then_some(command)
}

/// What the calendar leaves of `keys`, the window's, while it shows: a key it has too is its alone,
/// and the window's item shows it no longer.
pub fn left_of(keys: Keys, keymap: &Keymap) -> Keys {
    tables().fold(keys, |left, binding| left.without(&keymap.keys(binding)))
}

/// The calendar's keys as `keymap` has them, as Settings lists them: what has none is there to be
/// given some.
pub fn shortcuts(keymap: &Keymap) -> ShortcutGroup {
    let shortcuts = tables().map(|binding| keymap.shortcut(binding, binding.command.title(), Reads::Calendar));
    ShortcutGroup { title: "Calendar", shortcuts: shortcuts.collect() }
}

/// Every command as the menu bar offers it now, in the table's order: what it reads ("Next Week")
/// and whether it would do anything.
pub fn offers<H: CalendarHost>(host: &H) -> Vec<Offer<Command>> {
    let half = host.calendar_half();
    let browsing = half.browsing();
    let height = host.calendar_choices().hour_height;
    let searching = half.is_searching();
    let hours = half.shows_hours();
    let store = host.calendars();
    let picked_id = half.picked();
    let picked = picked_id.and_then(|id| Actions::of(store, id));
    let editor = half.editor.editor();
    // While the editor is open, what would change the event picked behind it waits.
    let free = editor.is_none();
    let answers = free && picked.as_ref().is_some_and(|actions| actions.answer.is_some());
    let editing_picked = picked_id.is_some_and(|id| half.editor.edits(id));
    let keymap = host.keyboard().keymap;
    let offer = |binding: &Binding<Command>| {
        let command = binding.command;
        let (title, enabled) = match command {
            Command::NewEvent => (command.title(), store.default_calendar().is_some()),
            Command::QuickEvent => (command.title(), store.default_calendar().is_some() && !half.quick_event.is_open()),
            Command::Save => match editor {
                Some(editor) if editor.draft().is_new() => ("Add Event", half.editor.can_save()),
                _ => (command.title(), half.editor.can_save()),
            },
            Command::Show(kind) => (kind.title(), kind != browsing.kind() || searching),
            Command::Today => (command.title(), true),
            Command::GoToDate => (command.title(), !half.go_to.is_open()),
            Command::Previous => (stepping(browsing.page(), -1), true),
            Command::Next => (stepping(browsing.page(), 1), true),
            Command::Refresh => (command.title(), host.can_refresh_services()),
            Command::ZoomIn => (command.title(), hours && height.taller().is_some()),
            Command::ZoomOut => (command.title(), hours && height.shorter().is_some()),
            Command::ActualZoom => (command.title(), hours && !height.is_actual_size()),
            Command::NextEvent => (command.title(), next_pick(host, 1).is_some()),
            Command::PreviousEvent => (command.title(), next_pick(host, -1).is_some()),
            Command::OpenEvent => (command.title(), free && picked.is_some() && browsing.details().is_none()),
            Command::Edit => {
                (command.title(), !editing_picked && picked.as_ref().is_some_and(|actions| actions.may_edit))
            }
            Command::Duplicate => (command.title(), picked.as_ref().is_some_and(|actions| actions.may_duplicate)),
            Command::JoinCall => (command.title(), picked.as_ref().is_some_and(|actions| actions.call.is_some())),
            Command::EmailGuests => (command.title(), picked.as_ref().is_some_and(|actions| actions.email.is_some())),
            Command::Accept | Command::Maybe | Command::Decline => (command.title(), answers),
            Command::Nudge(nudge) => {
                let (days, minutes) = nudge.by();
                let moves = picked_id.and_then(|id| actions::nudged(store, id, days, minutes, half.zone()));
                (command.title(), free && moves.is_some())
            }
            Command::Copy => (command.title(), picked.as_ref().is_some_and(|actions| actions.may_duplicate)),
            Command::Cut => {
                let may = picked.as_ref().is_some_and(|actions| actions.may_duplicate && actions.may_delete);
                (command.title(), free && may)
            }
            Command::Paste => (command.title(), free && half.clipboard.holds() && store.default_calendar().is_some()),
            Command::Delete => (command.title(), free && picked.as_ref().is_some_and(|actions| actions.may_delete)),
            Command::Deselect => (command.title(), picked_id.is_some()),
        };
        // The menu bar's own Copy, Cut and Paste keep these keys for text.
        let keys = keymap.keys(binding);
        let keys = if command.is_clipboard() { keys.without(&binding.keys) } else { keys };
        Offer { command, title, keys, enabled }
    };
    tables().map(offer).collect()
}

/// Does `command`. False when it does nothing: there is no calendar to add an event to or nothing
/// to save, the view shows already, the page is on today, there is no calendar service to ask, the
/// hours can't grow or shrink further, or aren't shown, the page draws no event past the one
/// picked, or no event is picked, its details show already, the editor is open on it, the person
/// may not do that with it, or it doesn't move so.
pub fn run<H: CalendarHost>(host: &mut H, command: Command, tx: &mut Tx) -> bool {
    let editing = host.calendar_half().editor.is_open();
    match command {
        Command::NewEvent => actions::new_event(host),
        Command::QuickEvent => quick_event::open(host),
        Command::Save => editor::save(host, tx),
        Command::Show(kind) => {
            let searching = host.calendar_half().is_searching();
            show(host, kind) || searching
        }
        Command::Today => {
            go_to_today(host, tx);
            true
        }
        Command::GoToDate => go_to::open(host, tx),
        Command::Previous => move_page(host, |browsing| {
            browsing.step(-1);
            true
        }),
        Command::Next => move_page(host, |browsing| {
            browsing.step(1);
            true
        }),
        Command::Refresh => host.refresh_services(),
        Command::ZoomIn => zoom(host, HourHeight::taller, tx),
        Command::ZoomOut => zoom(host, HourHeight::shorter, tx),
        Command::ActualZoom => zoom(host, |_| Some(HourHeight::ACTUAL_SIZE), tx),
        Command::NextEvent => pick_in_turn(host, 1, tx),
        Command::PreviousEvent => pick_in_turn(host, -1, tx),
        // While the editor is open, what would change the event picked behind it waits.
        Command::OpenEvent
        | Command::Accept
        | Command::Maybe
        | Command::Decline
        | Command::Nudge(_)
        | Command::Cut
        | Command::Paste
        | Command::Delete
            if editing =>
        {
            false
        }
        Command::OpenEvent => open_event(host, tx),
        Command::Edit => with_picked(host, |host, id| actions::edit(host, id)),
        Command::Duplicate => with_picked(host, |host, id| actions::duplicate(host, id)),
        Command::JoinCall => with_picked(host, |host, id| actions::join(host, id, tx)),
        Command::EmailGuests => with_picked(host, |host, id| actions::email_guests(host, id)),
        Command::Accept => with_picked(host, |host, id| actions::respond(host, id, Response::Accepted)),
        Command::Maybe => with_picked(host, |host, id| actions::respond(host, id, Response::Tentative)),
        Command::Decline => with_picked(host, |host, id| actions::respond(host, id, Response::Declined)),
        Command::Nudge(nudge) => {
            let (days, minutes) = nudge.by();
            with_picked(host, |host, id| actions::nudge(host, id, days, minutes))
        }
        Command::Copy => with_picked(host, |host, id| clipboard::copy(host, id)),
        Command::Cut => with_picked(host, |host, id| clipboard::cut(host, id)),
        Command::Paste => clipboard::paste(host),
        Command::Delete => with_picked(host, |host, id| actions::delete(host, id)),
        Command::Deselect => {
            let picked = host.calendar_half().picked().is_some();
            if picked {
                host.calendar_half_mut().browsing_mut().pick(None);
            }
            picked
        }
    }
}

/// Does `does` with the event picked, while one is.
fn with_picked<H: CalendarHost>(host: &mut H, does: impl FnOnce(&mut H, &EventId) -> bool) -> bool {
    match host.calendar_half().picked().cloned() {
        Some(id) => does(host, &id),
        None => false,
    }
}

/// Picks the event `steps` on from the one picked among those the page draws, scrolling it into
/// view: its details show if the other's did.
fn pick_in_turn<H: CalendarHost>(host: &mut H, steps: isize, tx: &mut Tx) -> bool {
    match next_pick(host, steps) {
        Some((id, key)) => {
            tx.scroll_into_view(key);
            host.calendar_half_mut().browsing_mut().pick_in_turn(id);
            true
        }
        None => false,
    }
}

/// The event `steps` on (back, when negative) from the one picked among those the page drew when
/// it was last drawn, and the key of where it drew it first: with none of them picked, the first,
/// or the last going back. None past either end, and while the page draws none: a search's finds
/// show in its place, or the year shows no day's events beside it.
fn next_pick<H: CalendarHost>(host: &H, steps: isize) -> Option<(EventId, String)> {
    let half = host.calendar_half();
    let browsing = half.browsing();
    let page = browsing.page();
    let shown = half.shown.borrow();
    let drawn = half.drawn(host.calendars(), host.calendar_choices().declined);
    let id = drawn.step_from(browsing.picked(), steps, shown.ids(page))?;
    Some((id.clone(), shown.place(page, id)?.key.clone()))
}

/// Shows the details of the event picked, while they don't show, scrolling the event into view
/// for them to hang from.
fn open_event<H: CalendarHost>(host: &mut H, tx: &mut Tx) -> bool {
    let half = host.calendar_half();
    let browsing = half.browsing();
    let Some(id) = half.picked().filter(|_| browsing.details().is_none()).cloned() else { return false };
    if let Some(place) = half.shown.borrow().place(browsing.page(), &id) {
        tx.scroll_into_view(place.key.clone());
    }
    host.calendar_half_mut().browsing_mut().open(id);
    true
}

/// Makes an hour of the day and the week as tall as `to` says from what it is, while they show.
fn zoom<H: CalendarHost>(host: &mut H, to: impl FnOnce(HourHeight) -> Option<HourHeight>, tx: &mut Tx) -> bool {
    if !host.calendar_half().shows_hours() {
        return false;
    }
    let height = host.calendar_choices().hour_height;
    match to(height).filter(|&next| next != height) {
        Some(to) => {
            time_grid::zoom(host, to, tx);
            true
        }
        None => false,
    }
}

/// What a step of `steps` pages on from `page` does, as the menu and the arrows' tooltips say:
/// "Next Week", "Previous Month"; the schedule steps by four weeks.
pub(crate) fn stepping(page: &Page, steps: i32) -> &'static str {
    let back = steps < 0;
    match page.kind() {
        Kind::Day if back => "Previous Day",
        Kind::Day => "Next Day",
        Kind::Week if back => "Previous Week",
        Kind::Week => "Next Week",
        Kind::Month if back => "Previous Month",
        Kind::Month => "Next Month",
        Kind::Year if back => "Previous Year",
        Kind::Year => "Next Year",
        Kind::Schedule if back => "Previous Four Weeks",
        Kind::Schedule => "Next Four Weeks",
    }
}

/// `key` with ⌘ on a Mac, Ctrl elsewhere.
const fn command(key: char) -> Chord {
    Chord::new(ChordKey::Char(key)).with(ChordMod::Primary)
}

const fn option(key: ChordKey) -> Chord {
    Chord::new(key).with(ChordMod::Alt)
}

const fn command_option(key: ChordKey) -> Chord {
    Chord::new(key).with(ChordMod::Primary).with(ChordMod::Alt)
}

const fn ctrl(key: ChordKey) -> Chord {
    Chord::new(key).with(ChordMod::Ctrl)
}

#[cfg(test)]
mod tests;
