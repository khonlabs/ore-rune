//! The calendar's keys, and what the menu bar offers of it ([`Command`]): the views (d, w, m, y
//! and a, Google Calendar's, or ⌘1 to ⌘5, Apple Calendar's), Today (t, ⌘T), Go to Date… (g, ⇧⌘T),
//! the pages either side (j and k, or ⌥⌘→ and ⌥⌘← on a Mac and Ctrl+PgDn and Ctrl+PgUp elsewhere,
//! where ⌃⌥ with an arrow changes workspace), Refresh Calendars (⇧⌘N, the mail's Get All New Mail),
//! how tall an hour of the day and the week is (⌘+ or ⌘=, ⌘- and ⌘0, the chords of the mail's
//! text size), and the event picked: Open Event (e, ⌘O) shows its details again, Escape lets go of
//! it. One table: the window runs presses through it while the calendar shows, Settings lists it
//! and the menu bar offers it.

use ore_ui::keys::{Keys, Offer, Press, Shortcut, ShortcutGroup, mac_or};
use rune::{Chord, ChordKey, ChordMod, Tx};

use crate::header::{move_page, show};
use crate::{Browsing, CalendarChoice, CalendarHost, HourHeight, Kind, go_to};

/// What the calendar does from a key or from the menu bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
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
    /// Shows the details of the event picked.
    OpenEvent,
    /// Lets go of the event picked.
    Deselect,
}

/// The views, in the order the header and the View menu offer them.
const VIEWS: [(Command, Keys); 5] = [
    (Command::Show(Kind::Day), Keys::single('d').or(&[command('1')])),
    (Command::Show(Kind::Week), Keys::single('w').or(&[command('2')])),
    (Command::Show(Kind::Month), Keys::single('m').or(&[command('3')])),
    (Command::Show(Kind::Year), Keys::single('y').or(&[command('4')])),
    (Command::Show(Kind::Schedule), Keys::single('a').or(&[command('5')])),
];

/// Moving through the pages, in the order the Calendar menu offers it.
const PAGES: [(Command, Keys); 4] = [
    (Command::Today, Keys::single('t').or(&[command('t')])),
    (Command::GoToDate, Keys::single('g').or(&[command('t').with(ChordMod::Shift)])),
    (Command::Previous, Keys::single('k').or(mac_or(&[command_option(ChordKey::Left)], &[ctrl(ChordKey::PageUp)]))),
    (Command::Next, Keys::single('j').or(mac_or(&[command_option(ChordKey::Right)], &[ctrl(ChordKey::PageDown)]))),
];

/// Asking the calendar services.
const SERVICES: [(Command, Keys); 1] = [(Command::Refresh, Keys::chords(&[command('n').with(ChordMod::Shift)]))];

/// How tall an hour is, in the order the View menu offers it. ⌘+ is ⌘⇧= on a US keyboard, so ⌘=
/// zooms in too.
const ZOOM: [(Command, Keys); 3] = [
    (Command::ZoomIn, Keys::chords(&[command('+'), command('=')])),
    (Command::ZoomOut, Keys::chords(&[command('-')])),
    (Command::ActualZoom, Keys::chords(&[command('0')])),
];

/// The event picked, in the order the Event menu offers it. Escape lets go of it once its details
/// are closed: they hear it first, wherever the keyboard is.
const EVENTS: [(Command, Keys); 2] = [
    (Command::OpenEvent, Keys::single('e').or(&[command('o')])),
    (Command::Deselect, Keys::chords(&[Chord::new(ChordKey::Escape)])),
];

impl Command {
    /// What it does, as Settings lists it.
    fn title(self) -> &'static str {
        match self {
            Self::Show(kind) => kind.title(),
            Self::Today => "Go to Today",
            Self::GoToDate => "Go to Date…",
            Self::Previous => "Previous",
            Self::Next => "Next",
            Self::Refresh => "Refresh Calendars",
            Self::ZoomIn => "Zoom In",
            Self::ZoomOut => "Zoom Out",
            Self::ActualZoom => "Actual Size",
            Self::OpenEvent => "Open Event",
            Self::Deselect => "Deselect Event",
        }
    }
}

/// Every key of the calendar's, table by table.
fn tables() -> impl Iterator<Item = &'static (Command, Keys)> {
    VIEWS.iter().chain(&PAGES).chain(&SERVICES).chain(&ZOOM).chain(&EVENTS)
}

/// The command `press` asks for, if any. While the calendar shows, a key it has is its alone,
/// whether or not the command would do anything: ⌘+ zooms, and never grows the hidden mail's text.
pub fn command_for(press: Press<'_>, tx: &Tx) -> Option<Command> {
    tables().find(|(_, keys)| keys.matches(press, tx)).map(|&(command, _)| command)
}

/// The calendar's keys, as Settings lists them.
pub fn shortcuts() -> ShortcutGroup {
    let shortcuts = tables().map(|&(command, keys)| Shortcut { does: command.title(), keys }).collect();
    ShortcutGroup { title: "Calendar", shortcuts }
}

/// Every command as the menu bar offers it now, in the table's order: what it reads ("Next Week")
/// and whether it would do anything.
pub fn offers<H: CalendarHost>(host: &H) -> Vec<Offer<Command>> {
    let half = host.calendar_half();
    let browsing = half.browsing();
    let height = host.calendar_choices().hour_height;
    let hours = matches!(browsing.kind(), Kind::Day | Kind::Week);
    let offer = |&(command, keys): &(Command, Keys)| {
        let (title, enabled) = match command {
            Command::Show(kind) => (command.title(), kind != browsing.kind()),
            Command::Today => (command.title(), !browsing.is_on_today() || half.is_searching()),
            Command::GoToDate => (command.title(), !half.go_to.is_open()),
            Command::Previous => (stepping(browsing.kind(), -1), true),
            Command::Next => (stepping(browsing.kind(), 1), true),
            Command::Refresh => (command.title(), host.can_refresh_services()),
            Command::ZoomIn => (command.title(), hours && height.taller().is_some()),
            Command::ZoomOut => (command.title(), hours && height.shorter().is_some()),
            Command::ActualZoom => (command.title(), hours && !height.is_actual_size()),
            Command::OpenEvent => (command.title(), browsing.picked().is_some() && browsing.details().is_none()),
            Command::Deselect => (command.title(), browsing.picked().is_some()),
        };
        Offer { command, title, keys, enabled }
    };
    tables().map(offer).collect()
}

/// Does `command`. False when it does nothing: the view shows already, the page is on today, there
/// is no calendar service to ask, the hours can't grow or shrink further, or aren't shown, or no
/// event is picked, or its details show already.
pub fn run<H: CalendarHost>(host: &mut H, command: Command, tx: &mut Tx) -> bool {
    match command {
        Command::Show(kind) => show(host, kind),
        Command::Today => {
            let half = host.calendar_half();
            let moves = !half.browsing().is_on_today() || half.is_searching();
            move_page(host, |browsing| browsing.go_to_today());
            moves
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
        Command::ZoomIn => zoom(host, HourHeight::taller),
        Command::ZoomOut => zoom(host, HourHeight::shorter),
        Command::ActualZoom => zoom(host, |_| Some(HourHeight::ACTUAL_SIZE)),
        Command::OpenEvent => open_event(host.calendar_half_mut().browsing_mut()),
        Command::Deselect => {
            let browsing = host.calendar_half_mut().browsing_mut();
            let picked = browsing.picked().is_some();
            browsing.pick(None);
            picked
        }
    }
}

/// Shows the details of the event picked, while they don't show.
fn open_event(browsing: &mut Browsing) -> bool {
    match browsing.picked().filter(|_| browsing.details().is_none()).cloned() {
        Some(id) => {
            browsing.open(id);
            true
        }
        None => false,
    }
}

/// Makes an hour of the day and the week as tall as `to` says from what it is, while they show.
fn zoom<H: CalendarHost>(host: &mut H, to: impl FnOnce(HourHeight) -> Option<HourHeight>) -> bool {
    if !matches!(host.calendar_half().browsing().kind(), Kind::Day | Kind::Week) {
        return false;
    }
    let height = host.calendar_choices().hour_height;
    match to(height).filter(|&next| next != height) {
        Some(to) => {
            host.make_calendar_choice(CalendarChoice::HourHeight(to));
            true
        }
        None => false,
    }
}

/// What a step of `steps` pages does in `kind`, as the menu and the arrows' tooltips say: "Next
/// Week", "Previous Month"; the schedule steps by four weeks.
pub(crate) fn stepping(kind: Kind, steps: i32) -> &'static str {
    let back = steps < 0;
    match kind {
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

const fn command_option(key: ChordKey) -> Chord {
    Chord::new(key).with(ChordMod::Primary).with(ChordMod::Alt)
}

const fn ctrl(key: ChordKey) -> Chord {
    Chord::new(key).with(ChordMod::Ctrl)
}

#[cfg(test)]
mod tests;
