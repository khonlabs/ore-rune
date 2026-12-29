//! The menu bar, where the system has one: a Mac's. It follows the half that shows, so a key that
//! means one thing in each (⌘N, ⌘+, ⌘R) has one item to run. Ore's own menu: Check for Updates…,
//! or Restart to Update once a newer Ore is downloaded, where the copy keeps itself current, then
//! Settings…; File: New Message, or New Event, New Message and Save Event while the calendar shows,
//! and New Tab, then Attach Files… and Discard Draft, Close Tab, or Close Window where there are no
//! tabs, and Print All… while the mail shows; Edit: Search and Go to Field after the system's own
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
//! ⇧⌘R does while the search field has the keyboard, and whenever it is picked.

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

impl Menu {
    /// The menu the system knows by `name`, `entries` closing it.
    fn new(name: &'static str, entries: Vec<Entry>) -> Self {
        Self { name: Some(name), after: None, entries }
    }
}

/// The bar as it stands for `s`, menu by menu in the order a Mac lays them out.
pub(crate) fn bar(s: &App) -> Vec<Menu> {
    let offered = Offered::by(s);
    let mut menus = vec![ore(&offered), file(&offered), edit(&offered), view(&offered)];
    match s.half() {
        Half::Mail => menus.push(Menu::new("Mailbox", vec![offered.window(Action::GetMail)])),
        Half::Calendar => menus.extend([calendar(&offered), event(&offered)]),
    }
    menus.push(message(&offered));
    menus
}

/// Ore's own menu: its updates right after About Ore, where a Mac app keeps them, then Settings.
fn ore(offered: &Offered<'_>) -> Menu {
    let updates = offered.app.updates_offer().map(|_| offered.window(Action::Updates));
    let entries = separated(&[updates.into_iter().collect(), vec![offered.window(Action::Settings)]]);
    Menu { name: None, after: None, entries }
}

fn file(offered: &Offered<'_>) -> Menu {
    let mut new = offered.calendar(|command| matches!(command, Calendar::NewEvent | Calendar::QuickEvent));
    new.push(offered.window(Action::NewMessage));
    new.extend(offered.tabs(&[Action::NewTab]));
    let mut groups = vec![new];
    if offered.app.half() == Half::Calendar {
        groups.push(offered.calendar(|command| command == Calendar::Save));
    }
    groups.push(offered.composer(&[composer::Command::Attach, composer::Command::Discard]));
    groups.push(vec![offered.window(Action::Close)]);
    // Print lives here, as in every Mac app.
    let print: Vec<Entry> =
        offered.reading.iter().flat_map(|section| offered.reader(section, |act| act == reader::Act::Print)).collect();
    if !print.is_empty() {
        groups.push(print);
    }
    Menu::new("File", separated(&groups))
}

fn edit(offered: &Offered<'_>) -> Menu {
    let entries =
        vec![Entry::Separator, offered.window(Action::Search), Entry::Submenu("Go to Field", offered.fields())];
    Menu { name: Some("Edit"), after: Some("selectAll:"), entries }
}

fn view(offered: &Offered<'_>) -> Menu {
    let halves = vec![offered.window(Action::ShowMail), offered.window(Action::ShowCalendar)];
    // The sidebar shows and hides whatever else is going on, as its key does.
    let sidebar = entry(keys::offer(offered.app, Action::Sidebar), Does::Window, true);
    let mut groups = match offered.app.half() {
        Half::Mail => {
            let sizes = [Action::BiggerText, Action::SmallerText, Action::ActualSize];
            vec![
                halves,
                vec![sidebar, offered.window(Action::Assistant)],
                sizes.map(|action| offered.window(action)).to_vec(),
            ]
        }
        Half::Calendar => vec![
            halves,
            offered.calendar(|command| matches!(command, Calendar::Show(_))),
            vec![sidebar],
            offered.calendar(|command| matches!(command, Calendar::ZoomIn | Calendar::ZoomOut | Calendar::ActualZoom)),
        ],
    };
    let stepping = offered.tabs(&[Action::NextTab, Action::PreviousTab]);
    if !stepping.is_empty() {
        groups.push(stepping);
    }
    Menu::new("View", separated(&groups))
}

fn calendar(offered: &Offered<'_>) -> Menu {
    let groups = [
        offered.calendar(|command| matches!(command, Calendar::Today | Calendar::GoToDate)),
        offered.calendar(|command| matches!(command, Calendar::Previous | Calendar::Next)),
        offered.calendar(|command| command == Calendar::Refresh),
    ];
    Menu::new("Calendar", separated(&groups))
}

fn event(offered: &Offered<'_>) -> Menu {
    let groups = [
        offered.calendar(|command| {
            matches!(
                command,
                Calendar::OpenEvent | Calendar::Edit | Calendar::Duplicate | Calendar::JoinCall | Calendar::EmailGuests
            )
        }),
        offered.calendar(|command| matches!(command, Calendar::Copy | Calendar::Cut | Calendar::Paste)),
        offered.calendar(|command| matches!(command, Calendar::Accept | Calendar::Maybe | Calendar::Decline)),
        offered.calendar(|command| matches!(command, Calendar::Nudge(_))),
        offered.calendar(|command| command == Calendar::Delete),
    ];
    Menu::new("Event", separated(&groups))
}

fn message(offered: &Offered<'_>) -> Menu {
    let mut groups = vec![offered.composer(&[composer::Command::Send, composer::Command::Assist])];
    groups.extend(offered.reading.iter().map(|section| offered.reader(section, |act| act != reader::Act::Print)));
    Menu::new("Message", separated(&groups))
}

/// `groups` one under another, a line between them.
fn separated(groups: &[Vec<Entry>]) -> Vec<Entry> {
    groups.join(&Entry::Separator)
}

/// What the menus draw their items from: what can be done now, by whose it is.
struct Offered<'a> {
    app: &'a App,
    /// Whether nothing asks over the window, so its items are on.
    free: bool,
    composing: Vec<Offer<composer::Command>>,
    /// The reader's, section by section: none while the calendar shows.
    reading: Vec<Vec<Offer<reader::Act>>>,
    /// The calendar's: none while the mail shows.
    calendaring: Vec<Offer<Calendar>>,
}

impl<'a> Offered<'a> {
    fn by(app: &'a App) -> Self {
        let (reading, calendaring) = match app.half() {
            Half::Mail => (reader::offers(app).into(), Vec::new()),
            Half::Calendar => (Vec::new(), calendar::offers(app)),
        };
        Self { app, free: !keys::asking(app), composing: composer::offers(app), reading, calendaring }
    }

    fn window(&self, action: Action) -> Entry {
        entry(keys::offer(self.app, action), Does::Window, self.free)
    }

    /// The items for `actions` on tabs: none where the window works without them.
    fn tabs(&self, actions: &[Action]) -> Vec<Entry> {
        if !self.app.has_tabs() {
            return Vec::new();
        }
        actions.iter().map(|&action| self.window(action)).collect()
    }

    /// The items for those of `commands` the composer in front offers.
    fn composer(&self, commands: &[composer::Command]) -> Vec<Entry> {
        let offers =
            commands.iter().filter_map(|command| self.composing.iter().find(|offer| offer.command == *command));
        offers.map(|&offer| entry(keys::composing(self.app, offer), Does::Composer, self.free)).collect()
    }

    /// The composer's fields to go to.
    fn fields(&self) -> Vec<Offer<Does>> {
        let fields = self.composing.iter().filter(|offer| matches!(offer.command, composer::Command::GoTo(_)));
        fields.map(|&offer| gated(offer, Does::Composer, self.free)).collect()
    }

    /// The items for those of the reader's `section` that `of` picks.
    fn reader(&self, section: &[Offer<reader::Act>], of: fn(reader::Act) -> bool) -> Vec<Entry> {
        let seen = self.free && self.app.shows_mail();
        section.iter().filter(|offer| of(offer.command)).map(|&offer| entry(offer, Does::Reader, seen)).collect()
    }

    /// The items for those of the calendar's that `of` picks.
    fn calendar(&self, of: fn(Calendar) -> bool) -> Vec<Entry> {
        let offers = self.calendaring.iter().filter(|offer| of(offer.command));
        offers.map(|&offer| entry(offer, Does::Calendar, self.free)).collect()
    }
}

/// Has the system's menu bar offer what the window does as it stands: nothing is made of it where
/// there is no such bar.
pub(crate) fn follow(s: &mut App) {
    if s.menu_bar.handle.is_some() {
        let menus = bar(s);
        s.menu_bar.show(menus);
    }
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
    /// Shows the bar through `handle` from the next [`follow`] on.
    pub(crate) fn attach(&mut self, handle: AppHandle<App>) {
        self.handle = Some(handle);
        self.shown = None;
    }

    /// Shows `menus`, unless they are what shows already.
    fn show(&mut self, menus: Vec<Menu>) {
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
