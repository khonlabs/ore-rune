//! The menu bar, where the system has one: a Mac's. It follows the half that shows, so a key that
//! means one thing in each (⌘N, ⌘+, ⇧⌘N) has one item to run. Ore's own menu: Check for Updates…,
//! or Restart to Update once a newer Ore is downloaded, where the copy keeps itself current, then
//! Settings…; File: New Message, or New Event, New Message and Save Event while the calendar shows,
//! and New Tab, then Attach Files… and Discard Draft, Close Tab, or Close Window where it is the
//! last, and Print All… while the mail shows; Edit: Search and Go to Field after the system's own
//! items; View: the halves, the calendar's views while it shows, the sidebar, the assistant beside
//! the mail, then the size of what messages say or how tall the calendar's hours are, and the ways
//! from tab to tab. Where the window works without tabs, nothing offers to open one or go to one. While the mail shows, Mailbox: Get All New Mail; Message: Send and Write with
//! AI…, answering the open message, filing and marking the chosen messages, and opening up, closing
//! or summing up the conversation. While the calendar shows, Calendar: Go to Today, Go to Date…, the pages either side and Refresh Calendars; Event:
//! Open Event, Edit Event, Duplicate Event, Join Video Call and Email Guests…, then Accept, Maybe
//! and Decline, then moving it a quarter hour or a day, then Delete Event, for the event picked;
//! Message: Send and Write with AI… alone, for the composers docked over either half. The Window
//! menu is the system's.
//!
//! Every item comes from the tables of keys (the window's [`keys`], the reader's, the calendar's and
//! the composer's), a few with no key of their own: it shows its key, reads as what it would do now
//! ("Unflag" once all are flagged, "Next Week") and is on only while it would do anything.
//! While something asks over the window, or Settings is open, only the sidebar's is on, as only its
//! key works then.
//!
//! The window sees an item's key before the item does (`MenuItem::keys_first`): a field typing
//! it, the composer it is pressed in, then [`keys::on_key`]. The item runs on what none takes, as
//! ⌘R does while the search field has the keyboard, and whenever it is picked.

use ore_feature_calendar::keys::{self as calendar, Command as Calendar};
use ore_feature_composer as composer;
use ore_feature_reader as reader;
use ore_ui::keys::Offer;
use rune::{AppHandle, MenuError, MenuItem, Tx};

use super::keys::{self, Action};
use crate::App;
use crate::app::Half;

/// What an item runs: one of the window's actions, the reader's, the calendar's or the composer's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Does {
    Window(Action),
    Reader(reader::Act),
    Calendar(Calendar),
    Composer(composer::Command),
}

/// A line of a menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    Item(Offer<Does>),
    /// Items under a title of their own, beside it.
    Submenu(&'static str, Vec<Offer<Does>>),
    Separator,
}

/// One of the bar's menus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Menu {
    /// The name the system knows it by ("File"): `None` for Ore's own menu, where the entries
    /// follow About Ore.
    pub name: Option<&'static str>,
    /// The system's item the entries follow, by its action ("selectAll:"); without one they close
    /// the menu.
    pub after: Option<&'static str>,
    pub entries: Vec<Entry>,
}

/// The bar as it stands for `s`, menu by menu in the order a Mac lays them out.
pub(crate) fn bar(s: &App) -> Vec<Menu> {
    let free = !keys::asking(s);
    let window = |action| entry(keys::offer(s, action), Does::Window, free);
    let composing = composer::offers(s);
    let composer = |command: composer::Command| {
        let offer = composing.iter().find(|offer| offer.command == command);
        offer.map(|&offer| entry(keys::composing(s, offer), Does::Composer, free))
    };
    let fields = composing
        .iter()
        .filter(|offer| matches!(offer.command, composer::Command::GoTo(_)))
        .map(|&offer| gated(offer, Does::Composer, free))
        .collect();
    let calendaring = calendar::offers(s);
    let calendar = |of: fn(Calendar) -> bool| {
        let offers = calendaring.iter().filter(|offer| of(offer.command));
        offers.map(|&offer| entry(offer, Does::Calendar, free)).collect::<Vec<_>>()
    };

    let tabs = |actions: &[Action]| -> Vec<Entry> {
        if s.has_tabs() { actions.iter().map(|&action| window(action)).collect() } else { Vec::new() }
    };
    let mut file = match s.half() {
        Half::Mail => [vec![window(Action::NewMessage)], tabs(&[Action::NewTab])].concat(),
        Half::Calendar => {
            let mut file = calendar(|command| matches!(command, Calendar::NewEvent | Calendar::QuickEvent));
            file.push(window(Action::NewMessage));
            file.extend(tabs(&[Action::NewTab]));
            file.push(Entry::Separator);
            file.extend(calendar(|command| command == Calendar::Save));
            file
        }
    };
    file.push(Entry::Separator);
    file.extend([composer::Command::Attach, composer::Command::Discard].into_iter().filter_map(composer));
    file.extend([Entry::Separator, window(Action::Close)]);
    let mut view = vec![window(Action::ShowMail), window(Action::ShowCalendar), Entry::Separator];
    let mut message: Vec<Entry> =
        [composer::Command::Send, composer::Command::Assist].into_iter().filter_map(composer).collect();
    let (sizes, browsing) = match s.half() {
        Half::Mail => {
            let seen = free && s.shows_mail();
            for section in reader::offers(s) {
                // Print lives in File, as in every Mac app.
                let (print, section): (Vec<_>, Vec<_>) =
                    section.into_iter().partition(|offer| offer.command == reader::Act::Print);
                message.push(Entry::Separator);
                message.extend(section.into_iter().map(|offer| entry(offer, Does::Reader, seen)));
                if !print.is_empty() {
                    file.push(Entry::Separator);
                    file.extend(print.into_iter().map(|offer| entry(offer, Does::Reader, seen)));
                }
            }
            let sizes = vec![window(Action::BiggerText), window(Action::SmallerText), window(Action::ActualSize)];
            (sizes, vec![Menu { name: Some("Mailbox"), after: None, entries: vec![window(Action::GetMail)] }])
        }
        Half::Calendar => {
            view.extend(calendar(|command| matches!(command, Calendar::Show(_))));
            view.push(Entry::Separator);
            let mut pages = calendar(|command| matches!(command, Calendar::Today | Calendar::GoToDate));
            pages.push(Entry::Separator);
            pages.extend(calendar(|command| matches!(command, Calendar::Previous | Calendar::Next)));
            pages.push(Entry::Separator);
            pages.extend(calendar(|command| command == Calendar::Refresh));
            let sizes =
                calendar(|command| matches!(command, Calendar::ZoomIn | Calendar::ZoomOut | Calendar::ActualZoom));
            let mut event = calendar(|command| {
                matches!(
                    command,
                    Calendar::OpenEvent
                        | Calendar::Edit
                        | Calendar::Duplicate
                        | Calendar::JoinCall
                        | Calendar::EmailGuests
                )
            });
            event.push(Entry::Separator);
            event.extend(calendar(|command| matches!(command, Calendar::Copy | Calendar::Cut | Calendar::Paste)));
            event.push(Entry::Separator);
            event.extend(calendar(|command| matches!(command, Calendar::Accept | Calendar::Maybe | Calendar::Decline)));
            event.push(Entry::Separator);
            event.extend(calendar(|command| matches!(command, Calendar::Nudge(_))));
            event.push(Entry::Separator);
            event.extend(calendar(|command| command == Calendar::Delete));
            let menus = vec![
                Menu { name: Some("Calendar"), after: None, entries: pages },
                Menu { name: Some("Event"), after: None, entries: event },
            ];
            (sizes, menus)
        }
    };
    // The sidebar shows and hides whatever else is going on, as its key does.
    view.push(entry(keys::offer(s, Action::Sidebar), Does::Window, true));
    if s.half() == Half::Mail {
        view.push(window(Action::Assistant));
    }
    view.push(Entry::Separator);
    view.extend(sizes);
    let stepping = tabs(&[Action::NextTab, Action::PreviousTab]);
    if !stepping.is_empty() {
        view.push(Entry::Separator);
        view.extend(stepping);
    }
    // Right after About Ore, where a Mac app keeps its updates.
    let mut ore = Vec::new();
    if s.updates_offer().is_some() {
        ore.push(window(Action::Updates));
    }
    ore.extend([Entry::Separator, window(Action::Settings)]);
    let mut menus = vec![
        Menu { name: None, after: None, entries: ore },
        Menu { name: Some("File"), after: None, entries: file },
        Menu {
            name: Some("Edit"),
            after: Some("selectAll:"),
            entries: vec![Entry::Separator, window(Action::Search), Entry::Submenu("Go to Field", fields)],
        },
        Menu { name: Some("View"), after: None, entries: view },
    ];
    menus.extend(browsing);
    menus.push(Menu { name: Some("Message"), after: None, entries: message });
    menus
}

/// Runs what an item picked from the bar does. False when it does nothing.
pub(crate) fn run(s: &mut App, does: Does, tx: &mut Tx) -> bool {
    match does {
        Does::Window(action) => keys::run(s, action, tx),
        Does::Reader(act) => reader::act(s, act, tx),
        Does::Calendar(command) => calendar::run(s, command, tx),
        Does::Composer(command) => composer::run(s, command, tx),
    }
}

/// `offer` as an item running `does`, on only while the window is `free`.
fn entry<C>(offer: Offer<C>, does: fn(C) -> Does, free: bool) -> Entry {
    Entry::Item(gated(offer, does, free))
}

fn gated<C>(offer: Offer<C>, does: fn(C) -> Does, free: bool) -> Offer<Does> {
    Offer { command: does(offer.command), title: offer.title, keys: offer.keys, enabled: offer.enabled && free }
}

/// The bar Ore shows through the system, and the handle it shows it through.
#[derive(Default)]
pub(crate) struct MenuBar {
    /// `None` where Ore shows no menu bar: on Windows, without the system's, and in tests.
    handle: Option<AppHandle<App>>,
    /// What shows, to show the bar again only when it changes.
    shown: Option<Vec<Menu>>,
}

impl MenuBar {
    /// Shows the bar through `handle` from the next [`MenuBar::show`] on.
    pub(crate) fn attach(&mut self, handle: AppHandle<App>) {
        self.handle = Some(handle);
        self.shown = None;
    }

    /// Shows `menus`, unless they are what shows already.
    pub(crate) fn show(&mut self, menus: Vec<Menu>) {
        let Some(handle) = &self.handle else { return };
        if self.shown.as_ref() == Some(&menus) {
            return;
        }
        match handle.set_menu(native(&menus)) {
            Ok(()) => self.shown = Some(menus),
            // The system has no menu bar: Linux's.
            Err(MenuError::Unsupported) => self.handle = None,
            // The window isn't up yet: the next poll shows it.
            Err(MenuError::NotRunning) => {}
            Err(err) => {
                // A bar built wrong, which the tests keep from shipping: a release keeps the bar
                // it had rather than try again every frame.
                if cfg!(debug_assertions) {
                    panic!("the menu bar: {err}");
                }
                self.shown = Some(menus);
            }
        }
    }
}

/// `menus` as the system's items.
fn native(menus: &[Menu]) -> Vec<MenuItem<App>> {
    let mut items = Vec::new();
    for menu in menus {
        for entry in &menu.entries {
            let mut item = match entry {
                Entry::Item(offer) => native_item(offer),
                Entry::Submenu(title, offers) => MenuItem::submenu(*title, offers.iter().map(native_item)),
                Entry::Separator => MenuItem::separator(),
            };
            if let Some(name) = menu.name {
                item = item.menu(name);
            }
            if let Some(anchor) = menu.after {
                item = item.after(anchor);
            }
            items.push(item);
        }
    }
    items
}

/// The item for `offer`, known by what it runs, whatever it reads.
fn native_item(offer: &Offer<Does>) -> MenuItem<App> {
    let does = offer.command;
    let item = MenuItem::with_action(offer.title, move |s: &mut App, tx: &mut Tx| {
        run(s, does, tx);
    })
    .id(id(does))
    .enabled(offer.enabled)
    .keys_first();
    match offer.keys.menu_key() {
        Some(key) => item.key_equivalent(key),
        None => item,
    }
}

/// The id of the item running `does`, one of its own: a headless script picks the item by it.
fn id(does: Does) -> String {
    format!("{does:?}")
}

#[cfg(test)]
mod tests;
