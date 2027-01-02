//! The calendar's part of the window's bars: the buttons that add an event and refresh the calendars,
//! what the page shows, which opens Go to Date…, the arrows and Today to move through the pages,
//! and the views to choose from: tabs while the title has room beside them to read whole, else one
//! menu.

use jiff::civil::Date;
use ore_calendar::describe::long_date;
use ore_calendar::event::EventId;
use ore_calendar::layout::days_of;
use ore_calendar::time::EventTime;
use ore_core::sync::Status;
use ore_ui::{Scheme, icons, space, widgets};
use rune::{El, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Menu, MenuItem, SegmentedControl};

use crate::keys::{Command, QUICK_EVENT, REFRESH, stepping};
use crate::{Aside, Browsing, CalendarHost, Kind, go_to, month, quick_event, schedule, time_grid, year};

/// The key of the button that opens a new event: the editor hands the keyboard back to it as it
/// closes.
pub(crate) const NEW_EVENT_BUTTON: &str = "calendar-new-event";
/// The key of the button that refreshes the calendars.
pub(crate) const REFRESH_BUTTON: &str = "calendar-refresh";
/// The keys of the bar over the page, of its heading, of the arrows with Today between them, and of
/// the views, as tabs or as the menu they fold into.
const TOOLBAR: &str = "calendar-toolbar";
const HEADING: &str = "calendar-heading";
const MOVING: &str = "calendar-moving";
const VIEWS: &str = "calendar-views";
/// Between each of the bar's parts and the next.
const GAP: f32 = space::SM;
/// Between the heading's lines and its edges.
const HEADING_INSET: f32 = space::SM;
/// How far short of what the title needs the room for it may fall, as layout rounds, and still
/// read whole.
const ROUNDING: f32 = 0.5;
/// How large the chevron of the View menu's button is drawn.
const CHEVRON: f32 = 12.0;

/// The bar over the calendar: what the page shows, which opens Go to Date…, and the + that adds an
/// event in a sentence; then, at its other end, the way to the pages around it and the views. What
/// they open hangs in `layer`.
pub fn toolbar<H: CalendarHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let k = &scheme.kit;
    let browsing = host.calendar_half().browsing();
    row()
        .key(TOOLBAR)
        .w_full()
        .min_w(0.0)
        .gap(GAP)
        .center_y()
        .child(heading(host, scheme, layer))
        .child(new_event_button(host, scheme, layer))
        .child(el().grow(1.0))
        .child(moving::<H>(browsing, k).key(MOVING))
        .child(views(host, scheme, layer))
}

/// The + that adds an event in a sentence, as Apple Calendar's does: Quick Event's field hangs
/// under it, laid in `layer` ([`quick_event`]). It stands beside the page's title; its tooltip
/// names its key. Off while there is no calendar to add an event to.
pub(crate) fn new_event_button<H: CalendarHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let title = Command::QuickEvent.title();
    let mut button = widgets::quiet_button(&icons::ADD, title)
        .disabled(host.calendars().default_calendar().is_none())
        .on_press(|host: &mut H| {
            quick_event::open(host);
        });
    if let Some(hint) = host.keyboard().hint(&QUICK_EVENT) {
        button = button.shortcut(hint);
    }
    quick_event::popover(host, button.build(&scheme.kit).key(NEW_EVENT_BUTTON), scheme, layer)
}

/// The button that asks every account's calendar service what changed, now: Refresh Calendars,
/// where the top bar has Get Mail while the mail shows. Its glyph turns into a loader while
/// calendars are read long enough to notice, Ore's own reads every few minutes too. Off while there
/// is no calendar service to ask.
pub fn refresh_button<H: CalendarHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let title = Command::Refresh.title();
    let mut button = widgets::working_button(k, &icons::REFRESH, reading(host))
        .label(title)
        .help(title)
        .disabled(!host.can_refresh_services())
        .on_press(|host: &mut H| {
            host.refresh_services();
        });
    if let Some(hint) = host.keyboard().hint(&REFRESH) {
        button = button.shortcut(hint);
    }
    button.build(k).key(REFRESH_BUTTON)
}

/// Whether any account's calendars are being read whole now.
fn reading<H: CalendarHost>(host: &H) -> bool {
    host.accounts().iter().any(|account| matches!(host.calendar_status(account.id), Some(Status::Checking)))
}

/// What the page shows, as its title says ("December 2026", "Nov – Dec 2026"), and what more there
/// is to say of it under that ("Week 50", "Wednesday · Today"). Pressing it opens Go to Date…, the
/// month hanging under it laid in `layer`. It is what gives way when the toolbar is short of room,
/// the title cut short, once the views have folded into their menu ([`views`]).
fn heading<H: CalendarHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let k = &scheme.kit;
    let browsing = host.calendar_half().browsing();
    let (title, subtitle) = heading_lines(browsing);
    let mut lines = col()
        .key(HEADING)
        .min_w(0.0)
        .shrink()
        .px(HEADING_INSET)
        .radius(k.radius.sm)
        .role("button")
        .label(format!("{title}, Go to Date"))
        .help(long_date(browsing.anchor()))
        .focusable(true)
        .on_press(|host: &mut H, tx: &mut Tx| {
            go_to::open(host, tx);
        })
        .child(text(title).key("calendar-title").font(title_font(k)).color(k.c.text_base).truncate());
    if let Some(subtitle) = subtitle {
        lines = lines.child(text(subtitle).key("calendar-subtitle").font(k.ty.small).color(k.c.text_muted).truncate());
    }
    // The month's anchor stands in the toolbar for the heading, so it gives way as the heading does.
    go_to::popover(host, k.interactive(lines), scheme, layer).shrink().min_w(0.0)
}

/// The heading's lines: the page's title, and what more there is to say of it.
fn heading_lines(browsing: &Browsing) -> (String, Option<String>) {
    let page = browsing.page();
    (page.title(), page.subtitle(browsing.today()))
}

/// How the heading sets the page's title.
fn title_font(k: &Kit) -> TextStyle {
    k.ty.ui_medium
}

/// How wide the heading stands with its lines whole.
fn heading_width(k: &Kit, browsing: &Browsing) -> f32 {
    let measured = |line: &str, font: TextStyle| rune::text::measure(line, &[], font, None).0;
    let (title, subtitle) = heading_lines(browsing);
    let title = measured(&title, title_font(k));
    let widest = subtitle.map_or(title, |subtitle| title.max(measured(&subtitle, k.ty.small)));
    widest + 2.0 * HEADING_INSET
}

/// The views: tabs, each as wide as its name, while the title has room beside them to read whole;
/// else, and while it is open, one menu naming the view that shows, as in a narrow window. The open
/// menu is laid in `layer`.
fn views<H: CalendarHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let k = &scheme.kit;
    let browsing = host.calendar_half().browsing();
    let titles = Kind::ALL.map(Kind::title);
    let tabs = widgets::segments_width(k, &titles);
    // The menu stays while it is open, however the window grows: never gone from under the
    // person, and always there to close.
    let folded = host.calendar_half().view_menu;
    match Views::fitting(shared_room(), heading_width(k, browsing), tabs) {
        _ if folded => view_menu(host, k, layer),
        Views::Tabs => view_tabs::<H>(browsing, &titles, tabs, k),
        Views::Menu => view_menu(host, k, layer),
    }
}

/// How the views stand in the header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Views {
    /// Side by side, each as wide as its name.
    Tabs,
    /// Folded into one menu.
    Menu,
}

impl Views {
    /// Tabs while the title reads whole beside them: `room` is what the title and the views share
    /// ([`shared_room`]), `title` what the title needs to read whole and `tabs` how wide the tabs
    /// stand. Tabs until the toolbar is first laid out.
    fn fitting(room: Option<f32>, title: f32, tabs: f32) -> Views {
        match room {
            Some(room) if room - tabs < title - ROUNDING => Views::Menu,
            _ => Views::Tabs,
        }
    }
}

/// What the title and the views have together: the toolbar, but for the buttons in it and the gaps
/// between its parts. Told by what stays as wide from page to page, never by the title itself: a
/// view that read how wide that stands would be built and laid out twice each time another title
/// shows. None before the toolbar is first laid out.
fn shared_room() -> Option<f32> {
    // All asked for before any is used: the first layout gives only the widths asked for before it, and
    // the views must stand as they will from the first frame on.
    let widths = [TOOLBAR, NEW_EVENT_BUTTON, MOVING].map(|key| rune::memo::layout_with(key, |rect| rect[2]));
    let [toolbar, new_event, moving] = widths;
    Some(toolbar? - new_event? - moving? - 4.0 * GAP)
}

/// ‹ Today › to move through the pages, each as tall as their track: the quiet one the views beside
/// them stand on, so the two read as one row.
fn moving<H: CalendarHost>(browsing: &Browsing, k: &Kit) -> El {
    let arrow = |glyph, label, step: i32| {
        widgets::quiet_button(glyph, stepping(browsing.page(), step))
            .control_size(ControlSize::Large)
            .label(label)
            .on_press(move |host: &mut H, tx: &mut Tx| turn_page(host, |browsing| browsing.step(step), tx))
            .build(k)
    };
    let today = Button::new("Today")
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Large)
        .help("Go to Today")
        .on_press(go_to_today::<H>)
        .build(k)
        .key("calendar-today");
    widgets::track(
        k,
        [
            arrow(&icons::PREVIOUS, "Previous", -1).key("calendar-previous"),
            today,
            arrow(&icons::NEXT, "Next", 1).key("calendar-next"),
        ],
    )
}

/// The views as tabs named `titles`, each as wide as its name: `width` together.
fn view_tabs<H: CalendarHost>(browsing: &Browsing, titles: &[&str], width: f32, k: &Kit) -> El {
    let shown = Kind::ALL.iter().position(|kind| *kind == browsing.kind());
    SegmentedControl::new(titles, shown)
        .label("View")
        .as_tabs()
        .width(Some(width))
        .on_pick(|host: &mut H, i, _: &mut Tx| {
            if let Some(&kind) = Kind::ALL.get(i) {
                show(host, kind);
            }
        })
        .build(k)
        .key(VIEWS)
}

/// The views folded into one menu on the tabs' track, its button naming the view that shows.
fn view_menu<H: CalendarHost>(host: &H, k: &Kit, layer: &mut Vec<El>) -> El {
    let half = host.calendar_half();
    let shown = half.browsing().kind();
    let button = Button::new(shown.title())
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Large)
        .trailing(icon(&icons::DROP_DOWN, CHEVRON).color(k.c.icon_muted))
        .help("View")
        .on_press(|host: &mut H| host.calendar_half_mut().view_menu = true)
        .build(k)
        .key("calendar-view-button");
    let menu = Menu::new("calendar-view")
        .label("View")
        .trigger(button)
        .open(half.view_menu)
        .on_close(|host: &mut H| host.calendar_half_mut().view_menu = false);
    let menu = Kind::ALL.into_iter().fold(menu, |menu, kind| {
        let item = MenuItem::new(kind.title()).key(format!("calendar-view-{}", kind.name())).checked(kind == shown);
        menu.item(item.on_select(move |host: &mut H| {
            host.calendar_half_mut().view_menu = false;
            show(host, kind);
        }))
    });
    widgets::track(k, [menu.build(k, layer)]).key(VIEWS)
}

/// Moves the page as `go` says, ending a search: the page it moves to is what the person
/// asked to see. The quick editor closes, as the new event it hangs from may move out of sight.
pub(crate) fn move_page<H: CalendarHost, R>(host: &mut H, go: impl FnOnce(&mut Browsing) -> R) -> R {
    let half = host.calendar_half_mut();
    half.search.end();
    half.editor.close_quick();
    go(half.browsing_mut())
}

/// Moves the page as `go` says, as [`move_page`] does, in the view shown: the month and the year,
/// whose pages lie one after another, glide to it.
pub(crate) fn turn_page<H: CalendarHost>(host: &mut H, go: impl FnOnce(&mut Browsing), tx: &mut Tx) {
    let searching = host.calendar_half().is_searching();
    move_page(host, go);
    match host.calendar_half().browsing().kind() {
        // In place of what a search found, they open there.
        _ if searching => {}
        Kind::Month => month::glide(host, tx),
        Kind::Year => year::glide(host, tx),
        Kind::Day | Kind::Week | Kind::Schedule => {}
    }
}

/// Follows the person scrolling the month or the year ([`Browsing::scroll_to`]). An event picked, or
/// one being placed in the quick editor, that is scrolled out of sight is let go of, as one is with
/// the page it is on: no key reaches what isn't seen. One carried goes on with the pointer.
/// - Returns: whether the window shows anything else for it than the same rows elsewhere: another
///   month or year is the page's, or an event is in hand, which goes by the days in sight.
pub(crate) fn scroll_page<H: CalendarHost>(host: &mut H, top: Date, middle: Date) -> bool {
    let half = host.calendar_half_mut();
    let browsing = half.browsing_mut();
    let named = |browsing: &Browsing| [browsing.anchor(), browsing.month()];
    let (before, was_named) = (browsing.page().first(), named(browsing));
    browsing.scroll_to(top, middle);
    let in_hand = browsing.picked().is_some() || half.editor.quick_event().is_some() || half.dragging.is_carrying();
    let shows_else = in_hand || named(half.browsing()) != was_named;
    if half.browsing().kind() != Kind::Month {
        return shows_else;
    }
    let on = before.until(half.browsing().page().first()).map_or(0, |span| span.get_days());
    half.dragging.scrolled(on);
    let (half, store) = (host.calendar_half(), host.calendars());
    let page = half.browsing().page();
    let listed = match half.browsing().aside() {
        Aside::Day(day) => Some(*day),
        Aside::Nothing => None,
    };
    let in_sight = |time: &EventTime| {
        let (first, last) = days_of(time, half.zone());
        (first <= page.last() && last >= page.first()) || listed.is_some_and(|day| (first..=last).contains(&day))
    };
    let picked = half.browsing().picked().and_then(|id| store.occurrence(id));
    let loses_pick = picked.is_some_and(|picked| !in_sight(&picked.time));
    let loses_placed = half.editor.quick_event().is_some_and(|event| !in_sight(&event.time));
    let half = host.calendar_half_mut();
    if loses_pick {
        half.browsing_mut().pick(None);
    }
    if loses_placed {
        half.editor.close_quick();
    }
    shows_else
}

/// Goes to `day` in the view shown, and brings it into sight where the page is scrolled away from
/// it.
pub(crate) fn show_day<H: CalendarHost>(host: &mut H, day: Date, tx: &mut Tx) {
    turn_page(host, |browsing| browsing.go_to(day), tx);
    let page = host.calendar_half().browsing().page();
    if page.kind() == Kind::Schedule {
        schedule::show_first_day(page, tx);
    }
}

/// Goes to today, and among the hours of the day and the week to the time it is now.
pub(crate) fn go_to_today<H: CalendarHost>(host: &mut H, tx: &mut Tx) {
    let half = host.calendar_half();
    if half.is_searching() {
        // The hours open again under the search as it ends: near now, wherever they were left.
        half.seen.top_hour.set(None);
    }
    let today = half.browsing().today();
    show_day(host, today, tx);
    time_grid::show_now(tx);
}

/// Shows `kind`, kept for the next time the calendar opens. False when it shows already.
pub(crate) fn show<H: CalendarHost>(host: &mut H, kind: Kind) -> bool {
    let shown = move_page(host, |browsing| browsing.show(kind));
    if shown {
        host.keep_view(kind);
    }
    shown
}

/// Shows `day` in `kind`, kept as [`show`] keeps it.
pub(crate) fn show_on<H: CalendarHost>(host: &mut H, kind: Kind, day: Date) {
    show(host, kind);
    host.calendar_half_mut().browsing_mut().go_to(day);
}

/// Shows event `id` on `day`, picked, in the view that draws it ([`Browsing::reveal`]), kept for
/// the next time the calendar opens when it is another.
///
/// [`Browsing::reveal`]: crate::Browsing::reveal
pub(crate) fn reveal<H: CalendarHost>(host: &mut H, id: EventId, day: Date) {
    let (before, after) = move_page(host, |browsing| {
        let before = browsing.kind();
        browsing.reveal(id, day);
        (before, browsing.kind())
    });
    if after != before {
        host.keep_view(after);
    }
}

#[cfg(test)]
mod tests;
