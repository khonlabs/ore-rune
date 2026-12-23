//! The calendar: the half of the window beside the mail. Its pages ([`Page`]) are a day, a week, a
//! month, a year or a schedule of the days ahead ([`Kind`]); the person browses them ([`Browsing`])
//! and lays them out as they like ([`CalendarChoices`]).

#![forbid(unsafe_code)]

mod actions;
mod aside;
mod asking;
mod browsing;
mod busyness;
mod chips;
mod choices;
mod clipboard;
mod color_picker;
mod day;
mod details;
mod dragging;
mod drawn;
mod editor;
mod event_menu;
mod go_to;
mod header;
pub mod keys;
mod listing;
mod look;
mod month;
mod page;
mod quick_event;
mod schedule;
mod search;
mod settings;
mod shown;
pub mod sidebar;
mod time_grid;
mod values;
mod when;
mod year;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::busy::{BusyQuery, BusyTimes};
use ore_calendar::calendar::{Calendar, CalendarId};
use ore_calendar::event::EventId;
use ore_calendar::intent::{CalendarIntent, Change};
use ore_calendar::layout::days_of;
use ore_calendar::occurrence::Occurrence;
use ore_calendar::request::RequestId;
use ore_calendar::store::CalendarStore;
use ore_calendar::sync::Searched;
use ore_calendar::time::Window;
use ore_core::document::{Href, LinkCheck, Text};
use ore_core::sync::Status;
use ore_core::{Account, AccountId, Address, Prefill, ServerError};
use ore_ui::Scheme;
use rune::{Edge, El, Selector, Transition, Tx, col, row};

pub use browsing::{Aside, Browsing, Picked};
pub use choices::{CalendarChoice, CalendarChoices, HourHeight, WeekStart, WorkingHours};
pub use header::{heading, navigation, new_event_button, refresh_button};
pub use page::{Kind, Page, Weeks, month_and_year};
pub use settings::settings_page;

use drawn::Drawn;

/// What the calendar needs from the app.
pub trait CalendarHost: 'static {
    /// Every calendar and event of every account.
    fn calendars(&self) -> &CalendarStore;
    fn calendar_half(&self) -> &CalendarHalf;
    fn calendar_half_mut(&mut self) -> &mut CalendarHalf;
    fn calendar_choices(&self) -> &CalendarChoices;
    /// Makes `choice` of how the calendar looks, its pages laid out again by it, and keeps it.
    fn make_calendar_choice(&mut self, choice: CalendarChoice);
    /// Keeps the view the person chose, for the calendar to open in next time.
    fn keep_view(&mut self, kind: Kind);
    /// Every account, in the person's order: the sidebar lists each one's calendars under it.
    fn accounts(&self) -> &[Account];
    /// Where keeping `account`'s calendars in step with its calendar service stands; None when Ore
    /// doesn't keep them.
    fn calendar_status(&self, account: AccountId) -> Option<Status>;
    /// Why calendar `id`'s events couldn't be read the last time its account's were read whole,
    /// when they couldn't.
    fn unread_calendar(&self, id: CalendarId) -> Option<ServerError>;
    /// Makes the change the person asked for. False when it is refused, the person told why: the
    /// event it changes is gone, or they may no longer change it.
    fn change_calendars(&mut self, intent: CalendarIntent) -> bool;
    /// Asks its service again for the change `request`, which it refused.
    fn retry_change(&mut self, request: RequestId);
    /// Lets go of the change `request`, which its service refused: what the service has shows again.
    fn discard_change(&mut self, request: RequestId, tx: &mut Tx);
    /// Opens the way to sign `account` in again, whose calendar service waits for it: its
    /// password, or its service's page.
    fn reconnect(&mut self, account: AccountId);
    /// Whether there is a calendar service to ask what changed: an account Ore keeps the calendars
    /// of.
    fn can_refresh_services(&self) -> bool;
    /// Asks every account's calendar service what changed, now. False when there is none to ask.
    fn refresh_services(&mut self) -> bool;
    /// Asks each account's calendar service for the events its search finds for each of `words`
    /// ([`service_searches`](ore_calendar::search::service_searches)), older ones than Ore keeps
    /// among them: what they find joins the calendars.
    fn search_services(&mut self, words: &[String]);
    /// How asking for `words` stands at each account whose calendars Ore keeps in step, in the
    /// person's order: None where they weren't asked for since Ore opened, or other words were
    /// asked for since.
    fn services_searched(&self, words: &[String]) -> Vec<(AccountId, Option<Searched>)>;
    /// Opens `href`, a link in an event the person pressed: a mail address in a composer, anything
    /// else with the system.
    fn open_link(&mut self, href: &Href, tx: &mut Tx);
    /// Opens a composer for a new message filled in as `prefill` asks: one to an event's guests.
    fn write(&mut self, prefill: Prefill);
    /// A random number, for the ids of the events and video calls made here.
    fn random(&self) -> u128;
    /// Up to `limit` people `typed` could mean, as a guest is typed: those the person's events are
    /// with first, then those they exchange mail with; never the person themselves.
    fn people_matching(&self, typed: &str, limit: usize) -> Vec<Address>;
    /// Asks `account`'s calendar service to put the calendar it knows by `remote` on the account's
    /// list, and answers with [`calendar_added`] once it did or didn't.
    fn add_calendar(&mut self, account: AccountId, remote: String);
    /// Asks `account`'s calendar service when the people `query` names are busy, and answers with
    /// [`busy_found`] once it said or couldn't.
    fn find_busy(&mut self, account: AccountId, query: BusyQuery);
}

/// The calendar's own state: where the person is in it, and the clock it is drawn by.
pub struct CalendarHalf {
    browsing: Browsing,
    zone: TimeZone,
    /// The time, to the minute: events fade as they end, and the line across today moves, minute
    /// by minute.
    now: Timestamp,
    /// The page's events sorted out for drawing, kept until the calendars or the page change.
    drawn: Selector<Drawn>,
    /// The events on each day of the sidebar's month and of the year, kept until the calendars or
    /// the days change.
    busy: busyness::Busyness,
    /// What the window last showed of the pages.
    seen: Rc<Seen>,
    /// Whether the all-day lane of the day and week grids shows every lane, rather than folding
    /// those past the first few into counts.
    all_lanes: bool,
    /// The context menu open on a calendar in the sidebar.
    calendar_menu: Option<sidebar::CalendarMenu>,
    /// The sheet of a calendar's settings.
    calendar_settings: sidebar::calendar_settings::CalendarSettings,
    /// The sheet that adds a calendar by its ID.
    add_calendar: sidebar::add_calendar::AddCalendar,
    /// The context menu open on an event.
    event_menu: Option<event_menu::EventMenu>,
    /// What Settings › Calendar has open over it.
    settings: settings::SettingsMenus,
    /// The search field and what its words find, shown in place of the page.
    search: search::Search,
    /// Go to Date…'s month, under the page's title.
    go_to: go_to::GoToDate,
    /// Quick Event's field, under the toolbar's +.
    quick_event: quick_event::QuickEvent,
    /// The last press on a day of the year, for the next to make a double press with.
    day_press: Option<year::DayPress>,
    /// Whether the View menu is open, the views folded into it while the header is narrow.
    view_menu: bool,
    /// Where the page drew each event when it was last drawn ([`CalendarHalf::drew`]): the
    /// details hang from there, and the keyboard picks among those events.
    shown: RefCell<shown::Shown>,
    /// The notes of the event whose details show, read, kept until they change.
    notes: Selector<Text>,
    /// The event whose guests the person asked to see all of in its details, which list the first few
    /// of any other's.
    unfolded_guests: Option<EventId>,
    /// The link in an event's details waiting for the person's word, as something about it could
    /// mislead them.
    link_check: Option<LinkCheck>,
    /// What the calendar asks before it changes an event.
    asking: asking::Asking,
    /// The editor beside the page.
    editor: editor::Panel,
    /// What the person is dragging on the page.
    dragging: dragging::Dragging,
    /// The event Copy or Cut kept, to paste.
    clipboard: clipboard::Clipboard,
}

impl CalendarHalf {
    /// The calendar at `now` in `zone`, in `kind`, its weeks made as `weeks` says.
    pub fn new(kind: Kind, now: Timestamp, zone: TimeZone, weeks: Weeks) -> Self {
        let today = now.to_zoned(zone.clone()).date();
        Self {
            browsing: Browsing::new(kind, today, weeks),
            zone,
            now: to_the_minute(now),
            drawn: Selector::new(),
            busy: busyness::Busyness::default(),
            seen: Rc::default(),
            all_lanes: false,
            calendar_menu: None,
            calendar_settings: sidebar::calendar_settings::CalendarSettings::default(),
            add_calendar: sidebar::add_calendar::AddCalendar::default(),
            event_menu: None,
            settings: settings::SettingsMenus::default(),
            search: search::Search::default(),
            go_to: go_to::GoToDate::default(),
            quick_event: quick_event::QuickEvent::default(),
            day_press: None,
            view_menu: false,
            shown: RefCell::default(),
            notes: Selector::new(),
            unfolded_guests: None,
            link_check: None,
            asking: asking::Asking::Nothing,
            editor: editor::Panel::default(),
            dragging: dragging::Dragging::Still,
            clipboard: clipboard::Clipboard::default(),
        }
    }

    pub fn browsing(&self) -> &Browsing {
        &self.browsing
    }

    pub fn browsing_mut(&mut self) -> &mut Browsing {
        &mut self.browsing
    }

    /// The zone the calendar is read in: the person's.
    pub fn zone(&self) -> &TimeZone {
        &self.zone
    }

    pub fn now(&self) -> Timestamp {
        self.now
    }

    /// What the calendar reads to draw the page it shows, in the person's zone: that page and the
    /// ones either side of it, so a step finds its events read already.
    pub fn reading_window(&self) -> Window {
        self.browsing.page().reading_window(&self.zone)
    }

    /// When the clock alone next changes how the calendar is drawn: the start of the next minute.
    pub fn next_minute(&self) -> Timestamp {
        Timestamp::from_second(self.now.as_second() + 60).unwrap_or(self.now)
    }

    /// Follows the clock, `now`, in the person's zone, which may have changed as they travelled.
    /// - Returns: whether the calendar is drawn differently: another minute, day or zone.
    pub fn keep_time(&mut self, now: Timestamp, zone: TimeZone) -> bool {
        let now = to_the_minute(now);
        let moved = zone != self.zone;
        let changed = now != self.now || moved;
        let today = now.to_zoned(zone.clone()).date();
        if moved {
            self.editor.turn_clocks(&self.zone, &zone);
        }
        self.now = now;
        self.zone = zone;
        self.browsing.set_today(today) || changed
    }

    /// Whether the search field holds words, whose events show in place of the page.
    pub fn is_searching(&self) -> bool {
        self.search.is_on()
    }

    /// The event picked, for the keys and the menus to act on: none while what a search finds shows
    /// in the page's place, the event out of sight behind it.
    pub(crate) fn picked(&self) -> Option<&EventId> {
        self.browsing.picked().filter(|_| !self.is_searching())
    }

    /// Whether the hours of the day or the week show, not what a search finds in their place.
    pub(crate) fn shows_hours(&self) -> bool {
        self.browsing.kind().has_hours() && !self.is_searching()
    }

    /// Searches for `words`, as if typed in the search field.
    pub fn search_for(&mut self, words: &str) {
        self.search.search_for(words);
    }

    /// Puts the person in the search field, what it holds chosen, to type over it.
    pub fn focus_search(&mut self) {
        self.search.focus();
    }

    /// Opens Search Options, holding what the search field asks for, as the button beside it does.
    pub fn open_search_options(&mut self) -> bool {
        search::open_options(self)
    }

    /// Opens Go to Date…'s month on the day the page is made around, as the title, g and ⇧⌘T do, but
    /// leaves the keyboard where it is: for a look at it with no window to type in. False when it is
    /// open already.
    pub fn open_go_to_date(&mut self) -> bool {
        go_to::open_on_anchor(self).is_some()
    }

    /// Whether the calendar asks something over the window: a calendar's or an event's context
    /// menu, a calendar's settings, Add Calendar, Go to Date…'s month, Quick Event, the View menu, whether to
    /// open a link from an event's details, what a change to an event reaches, or whether to let
    /// go of the changes made in the editor. Nothing behind it moves by key or from the menu bar.
    pub fn is_asking(&self) -> bool {
        self.calendar_menu.is_some()
            || self.calendar_settings.is_open()
            || self.add_calendar.is_open()
            || self.event_menu.is_some()
            || self.go_to.is_open()
            || self.quick_event.is_open()
            || self.view_menu
            || self.link_check.is_some()
            || self.asking != asking::Asking::Nothing
            || self.editor.is_asking()
    }

    /// Whether the editor is open, beside the page or in its quick form.
    pub fn is_editing(&self) -> bool {
        self.editor.is_open()
    }

    /// Closes what Settings › Calendar has open, as Settings closes with it open: a menu, or the
    /// search over the world's zones.
    pub fn close_settings(&mut self) {
        self.settings.close();
    }

    /// Closes what the calendar laid over the window, as the person leaves it for the mail: the
    /// event picked stays picked, and the editor stays open, its changes kept.
    pub fn dismiss(&mut self) {
        self.calendar_menu = None;
        self.calendar_settings.close();
        self.add_calendar.close();
        self.event_menu = None;
        self.go_to.close();
        self.quick_event.close();
        self.view_menu = false;
        self.browsing.close_details();
        self.link_check = None;
        self.asking = asking::Asking::Nothing;
        self.editor.dismiss();
    }

    /// What the page draws where it would be, lifted: what a drag carries, where letting go would
    /// land it; else the new event the quick editor is open on.
    fn ghost(&self, drawn: &Drawn, store: &CalendarStore) -> Option<Occurrence> {
        self.dragging.ghost(drawn, store, &self.zone).or_else(|| {
            let event = self.editor.quick_event()?;
            Some(Occurrence::new(Arc::new(event.clone()), event.time.clone(), None))
        })
    }

    /// The page's events sorted out, as the store holds them now.
    fn drawn(&self, store: &CalendarStore, declined: bool) -> Rc<Drawn> {
        let page = self.browsing.page();
        let key = (store.revision(), page.first(), page.last(), page.days().len(), self.zone.iana_name(), declined);
        self.drawn.get_or_compute(key, || {
            let occurrences = store.occurrences(page.window(&self.zone), &self.zone);
            Drawn::new(&occurrences, page.days(), &self.zone, declined)
        })
    }
}

/// What the window last showed of the pages, as their layout and scrolling report it: the hour at
/// the top of the day and week grids, for the grid to open there again; how wide their days are,
/// for each event to show as much as its block has room for; how tall a week of the month is, for
/// each day to show as many of its events as fit; and how large the year is, for its months to
/// fill it.
#[derive(Debug, Default)]
struct Seen {
    /// None until the person scrolls the hours.
    top_hour: Cell<Option<f32>>,
    /// How far down the hours were last drawn, and how much of them showed, in points; none
    /// before then.
    scrolled: Cell<Option<[f32; 2]>>,
    /// The width of the grid's days together, in points; none before the grid is first laid out.
    days_width: Cell<Option<f32>>,
    /// Where the day and the week's all-day lane and hours were last laid out, in window points.
    all_day: Cell<Option<[f32; 4]>>,
    hours: Cell<Option<[f32; 4]>>,
    /// Where the month's first week was last laid out, in window points, the others alike under it;
    /// none before the month is first laid out.
    first_week: Cell<Option<[f32; 4]>>,
    /// How large the year's months are together, in points; none before the year is first laid
    /// out.
    year_size: Cell<Option<[f32; 2]>>,
}

impl Seen {
    /// Where the day and the week's two lanes were last laid out: none on `page` of another view, or
    /// before the hours are first laid out.
    fn lanes(&self, page: &Page) -> Option<dragging::Lanes> {
        let hours = self.hours.get().filter(|_| page.kind().has_hours())?;
        Some(dragging::Lanes { all_day: self.all_day.get(), hours })
    }

    /// Where the days of `page` were last laid out, to drag events across: none in the year and the
    /// schedule, which nothing is dragged across, or before they are first laid out.
    fn day_cells(&self, page: &Page) -> Option<dragging::DayCells> {
        let (row, across) = match page.kind() {
            Kind::Month => (self.first_week.get()?, 7),
            Kind::Day | Kind::Week => (self.hours.get()?, page.days().len()),
            Kind::Year | Kind::Schedule => return None,
        };
        Some(dragging::DayCells { row, across })
    }
}

/// Keeps `value`, which the page is drawn by, in `kept` as layout reports it: the page is drawn
/// again when it is another, and not while the page only scrolls.
/// - Returns: whether it was another.
fn keep<T: Copy + PartialEq>(kept: &Cell<Option<T>>, value: T, tx: &mut Tx) -> bool {
    let changed = kept.replace(Some(value)) != Some(value);
    if !changed {
        tx.live_only();
    }
    changed
}

/// `at`, its seconds dropped.
fn to_the_minute(at: Timestamp) -> Timestamp {
    Timestamp::from_second(at.as_second().div_euclid(60) * 60).unwrap_or(at)
}

/// What the calendar lays over the window: the context menu open on a calendar in its sidebar or on
/// an event, a calendar's settings, Add Calendar, the question whether to open a link from an
/// event's details, and what it asks before it changes an event.
pub fn overlays<H: CalendarHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    sidebar::overlay(host, scheme, layer);
    event_menu::overlay(host, scheme, layer);
    details::link_dialog(host, scheme, layer);
    asking::dialog(host, scheme, layer);
}

/// Shows occurrence `id` picked, its details open, on its day in the view that draws it, as a press
/// on it among what a search finds does: a search under way ends, and another view shown is kept.
/// Nothing changes once the occurrence is gone.
pub fn reveal_event<H: CalendarHost>(host: &mut H, id: EventId) {
    let Some(occurrence) = host.calendars().occurrence(&id) else { return };
    let (day, _) = days_of(&occurrence.time, host.calendar_half().zone());
    header::reveal(host, id, day);
}

/// Asks about deleting the picked event, as its Delete Event item does: which of a series' events,
/// and whether to tell its guests. False when nothing is picked, or the person may not delete it.
pub fn ask_to_delete<H: CalendarHost>(host: &mut H) -> bool {
    match host.calendar_half().picked().cloned() {
        Some(id) => actions::delete(host, &id),
        None => false,
    }
}

/// Opens the editor on a new event on the day in view, as New Event does. False when no calendar
/// takes new events.
pub fn new_event<H: CalendarHost>(host: &mut H) -> bool {
    actions::new_event(host)
}

/// Opens Quick Event's field holding `words`, as if the person had typed them there. False when
/// there is no calendar to add an event to.
pub fn type_quick_event<H: CalendarHost>(host: &mut H, words: &str) -> bool {
    quick_event::type_in(host, words)
}

/// Opens the picked event in the editor, as its Edit Event item does. False when nothing is picked,
/// or the person may not change it.
pub fn edit_picked<H: CalendarHost>(host: &mut H) -> bool {
    match host.calendar_half().picked().cloned() {
        Some(id) => actions::edit(host, &id),
        None => false,
    }
}

/// Types `typed` in the open editor's guests field, after what it holds, as the person would: the
/// people it could mean are suggested under it.
pub fn type_guests<H: CalendarHost>(host: &mut H, typed: &str) {
    editor::type_guests(host, typed);
}

/// Carries the picked event `days` days and `minutes` minutes on, as a drag would, and holds it
/// there: it stays faint where it was, its ghost where letting go would land it. False when nothing
/// is picked.
pub fn carry_picked<H: CalendarHost>(host: &mut H, days: i32, minutes: i32) -> bool {
    let Some(id) = host.calendar_half().browsing().picked().cloned() else { return false };
    let travel = dragging::Travel { days, minutes: minutes as f32, ..Default::default() };
    hold(host, dragging::Grip::Event(id), travel);
    true
}

/// Carries a copy of the picked event `days` days and `minutes` minutes on, as dragging it with ⌥
/// held would, and holds it there: the event stays where it was, the copy's ghost where letting go
/// would add it. False when nothing is picked.
pub fn carry_copy_of_picked<H: CalendarHost>(host: &mut H, days: i32, minutes: i32) -> bool {
    let Some(id) = host.calendar_half().browsing().picked().cloned() else { return false };
    let travel = dragging::Travel { days, minutes: minutes as f32, ..Default::default() };
    hold(host, dragging::Grip::Copy(id), travel);
    true
}

/// Carries the picked event's end `minutes` on, as dragging its bottom edge would, and holds it
/// there. False when nothing is picked.
pub fn stretch_picked<H: CalendarHost>(host: &mut H, minutes: i32) -> bool {
    let Some(id) = host.calendar_half().browsing().picked().cloned() else { return false };
    let travel = dragging::Travel { minutes: minutes as f32, ..Default::default() };
    hold(host, dragging::Grip::Edge(id, dragging::Edge::End), travel);
    true
}

/// Carries the picked event's start `minutes` on, as dragging its top edge would, and holds it
/// there. False when nothing is picked.
pub fn start_picked<H: CalendarHost>(host: &mut H, minutes: i32) -> bool {
    let Some(id) = host.calendar_half().browsing().picked().cloned() else { return false };
    let travel = dragging::Travel { minutes: minutes as f32, ..Default::default() };
    hold(host, dragging::Grip::Edge(id, dragging::Edge::Start), travel);
    true
}

/// Draws a new event across `day`'s hours from minute `from` to minute `to`, as a drag would, and
/// holds it there.
pub fn draw_across<H: CalendarHost>(host: &mut H, day: Date, from: i32, to: i32) {
    let travel = dragging::Travel { minutes: (to - from) as f32, ..Default::default() };
    hold(host, dragging::Grip::Empty(dragging::Spot::Hour { day, minute: from }), travel);
}

/// Draws a new event of whole days from `from` to `to`, as a drag across the days of the month or
/// the all-day lane would, and holds it there.
pub fn draw_days<H: CalendarHost>(host: &mut H, from: Date, to: Date) {
    let days = from.until(to).map_or(0, |span| span.get_days());
    let travel = dragging::Travel { days, ..Default::default() };
    hold(host, dragging::Grip::Empty(dragging::Spot::Day(from)), travel);
}

/// Places a new event in the quick editor at minute `minute` of `day`'s hours, as a press on that
/// empty hour does. False when no calendar takes new events.
pub fn place_at<H: CalendarHost>(host: &mut H, day: Date, minute: i32) -> bool {
    let start = ore_calendar::moving::quarter_start(day, minute, host.calendar_half().zone());
    actions::quick_event_from(host, start)
}

/// Presses `grip` and carries it `travel`, not letting go.
fn hold<H: CalendarHost>(host: &mut H, grip: dragging::Grip, travel: dragging::Travel) {
    dragging::act(host, dragging::Event::press(grip));
    dragging::act(host, dragging::Event::Travel(travel));
}

/// Opens the sheet that builds a repeat of the person's own over the editor, as the Repeat menu's
/// Custom… does. False when the editor is closed, or the event's repeat isn't the person's to
/// change.
pub fn custom_repeat<H: CalendarHost>(host: &mut H) -> bool {
    editor::custom_repeat::open(host)
}

/// Opens Find a Time over the editor on the event's first day, as the button under its guests
/// does. False when the editor is closed, or its event has no guests, or the person may not change
/// its time.
pub fn find_time<H: CalendarHost>(host: &mut H) -> bool {
    editor::find_time::open(host)
}

/// Takes in what `account`'s calendar service came to on asking when the people `query` names are
/// busy ([`CalendarHost::find_busy`]): Find a Time shows their day, unless it moved on to another.
pub fn busy_found<H: CalendarHost>(
    host: &mut H,
    account: AccountId,
    query: BusyQuery,
    result: Result<BusyTimes, ServerError>,
) {
    editor::find_time::answer(host, account, query, result);
}

/// Opens the settings of calendar `id` in their sheet, as its row's Calendar Settings… does.
pub fn calendar_settings<H: CalendarHost>(host: &mut H, id: CalendarId) {
    sidebar::calendar_settings::open(host, id);
}

/// Asks whether to take the calendar whose settings are open off its account's list, as their
/// Remove Calendar… does.
pub fn ask_to_remove_calendar<H: CalendarHost>(host: &mut H) {
    sidebar::calendar_settings::ask_to_remove(host);
}

/// Opens Add Calendar on the first account whose calendars Ore keeps in step, as the sidebar's
/// button does. False when there is none.
pub fn add_calendar<H: CalendarHost>(host: &mut H) -> bool {
    sidebar::add_calendar::open(host)
}

/// Types `typed` in Add Calendar's ID field where its caret is, as the person would.
pub fn type_calendar_id<H: CalendarHost>(host: &mut H, typed: &str) {
    sidebar::add_calendar::type_id(host, typed);
}

/// Asks for the calendar whose ID Add Calendar holds, as its Add does.
pub fn add_typed_calendar<H: CalendarHost>(host: &mut H) {
    sidebar::add_calendar::act(host, sidebar::add_calendar::Event::Add);
}

/// Takes in what `account`'s calendar service came to on adding the calendar it knows by `remote`
/// ([`CalendarHost::add_calendar`]): Add Calendar closes once it is added, or says why it isn't.
pub fn calendar_added<H: CalendarHost>(
    host: &mut H,
    account: AccountId,
    remote: String,
    result: Result<CalendarId, ServerError>,
) {
    sidebar::add_calendar::answer(host, account, remote, result);
}

/// Puts away what the calendar holds of what has gone, as the calendars, their events, the
/// accounts or the person's choices change: a calendar's menu and settings once it is no longer
/// listed, Add Calendar for an account no longer here, the question about an event that is gone, and
/// the event picked, its details and its menu, once no page or search would draw it: it is gone, its
/// calendar's events are hidden, or it is an invitation declined while the person hides those.
/// Nothing then waits on a menu that can't show, and no key reaches an event out of sight. The host
/// calls it after every change to the calendars, and to its choices.
pub fn follow<H: CalendarHost>(host: &mut H) {
    sidebar::follow(host);
    event_menu::follow(host);
    asking::follow(host);
    if host.calendar_half().browsing.picked().is_some_and(|id| !shows(host, id)) {
        host.calendar_half_mut().browsing.pick(None);
    }
}

/// Follows `change`, just made: the event it was made to stays in hand though it goes by another id
/// since, and what went out of sight with it is put away ([`follow`]).
pub fn follow_change<H: CalendarHost>(host: &mut H, change: &Change) {
    if let Some((before, now)) = &change.renamed {
        host.calendar_half_mut().browsing.rename(before, now.as_ref());
    }
    follow(host);
}

/// Follows `change` taken back, as [`follow_change`] did it made.
pub fn follow_undo<H: CalendarHost>(host: &mut H, change: &Change) {
    if let Some((before, Some(now))) = &change.renamed {
        host.calendar_half_mut().browsing.rename(now, Some(before));
    }
    follow(host);
}

/// Whether event `id` is in the calendar, on a calendar whose events show, and one the person
/// shows: one a page or a search may draw.
fn shows<H: CalendarHost>(host: &H, id: &EventId) -> bool {
    let store = host.calendars();
    store.calendar(id.calendar).is_some_and(Calendar::is_shown)
        && store.occurrence(id).is_some_and(|occurrence| drawn::is_event(&occurrence, host.calendar_choices().declined))
}

/// The calendar's page, as the view the person chose draws it, with the details of the event whose
/// details show hanging from it into `layer`; while the search field holds words, the events they
/// find instead. Beside it, the editor while it is open, else the day listed beside the month or
/// the year.
pub fn view<H: CalendarHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let half = host.calendar_half();
    let searching = half.is_searching();
    half.shown.borrow_mut().redraw((!searching).then(|| half.browsing.page()));
    let (page, aside) = if searching {
        (search::view(host, scheme), None)
    } else {
        let drawn = half.drawn(host.calendars(), host.calendar_choices().declined);
        let page = match half.browsing.kind() {
            Kind::Day | Kind::Week => time_grid::view(host, &drawn, scheme),
            Kind::Month => month::view(host, &drawn, scheme),
            Kind::Year => year::view(host, scheme),
            Kind::Schedule => schedule::view(host, &drawn, scheme),
        };
        // The editor takes the place of the day listed beside the month or the year.
        let aside = if half.editor.is_beside() { None } else { aside::view(host, &drawn, scheme) };
        details::popover(host, &drawn, scheme, layer);
        (page, aside)
    };
    // The page stays where it is among the elements, whether anything is beside it or not; what is
    // comes and goes past the page's edge, which moves with it.
    let beside = editor::view(host, scheme, layer).or(aside);
    let beside = beside.map(|beside| beside.transition(Transition::move_edge(Edge::Trailing)));
    row().w_full().h_full().child(col().grow(1.0).min_w(0.0).h_full().child(page)).children(beside)
}

#[cfg(test)]
mod tests;
