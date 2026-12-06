//! The calendar's part of the toolbar: the button that adds an event, what the page shows, which
//! opens Go to Date…, the arrows and Today to move through the pages, and the views to choose from.

use jiff::civil::Date;
use ore_calendar::describe::long_date;
use ore_calendar::event::EventId;
use ore_ui::{Scheme, icons, space};
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, SegmentedControl};

use crate::keys::{NEW_EVENT, stepping};
use crate::{Browsing, CalendarHost, Kind, actions, go_to};

/// The key of the button that opens a new event: the editor hands the keyboard back to it as it
/// closes.
pub(crate) const NEW_EVENT_BUTTON: &str = "calendar-new-event";

/// The button that opens a new event in the editor, where the mail's toolbar has the one that
/// writes a new message; its tooltip names its key, the single one while `single_keys` are on. Off
/// while there is no calendar to add an event to.
pub fn new_event_button<H: CalendarHost>(host: &H, scheme: &Scheme, single_keys: bool) -> El {
    let mut button = IconButton::new(&icons::ADD)
        .variant(IconButtonVariant::GhostMuted)
        .label("New Event")
        .help("New Event")
        .disabled(host.calendars().default_calendar().is_none())
        .on_press(|host: &mut H| {
            actions::new_event(host);
        });
    if let Some(hint) = NEW_EVENT.hint(single_keys) {
        button = button.shortcut(hint);
    }
    button.build(&scheme.kit).key(NEW_EVENT_BUTTON)
}

/// What the page shows, as its title says ("December 2026", "Nov – Dec 2026"), and what more there
/// is to say of it under that ("Week 50", "Wednesday · Today"). Pressing it opens Go to Date…, the
/// month hanging under it laid in `layer`.
pub fn heading<H: CalendarHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let k = &scheme.kit;
    let browsing = host.calendar_half().browsing();
    let page = browsing.page();
    let mut lines = col()
        .key("calendar-heading")
        .min_w(0.0)
        .shrink()
        .px(space::SM)
        .radius(k.radius.sm)
        .role("button")
        .label(format!("{}, Go to Date", page.title()))
        .help(long_date(browsing.anchor()))
        .focusable(true)
        .on_press_tx(|host: &mut H, tx: &mut Tx| {
            go_to::open(host, tx);
        })
        .child(text(page.title()).key("calendar-title").font(k.ty.ui_medium).color(k.c.text_base).truncate());
    if let Some(subtitle) = page.subtitle(browsing.today()) {
        lines = lines.child(text(subtitle).key("calendar-subtitle").font(k.ty.small).color(k.c.text_muted).truncate());
    }
    go_to::popover(host, k.interactive(lines), scheme, layer)
}

/// ‹ Today › to move through the pages, and the views side by side.
pub fn navigation<H: CalendarHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let browsing = host.calendar_half().browsing();
    let previous = IconButton::new(&icons::PREVIOUS)
        .variant(IconButtonVariant::GhostMuted)
        .label("Previous")
        .help(stepping(browsing.kind(), -1))
        .on_press(|host: &mut H| move_page(host, |browsing| browsing.step(-1)))
        .build(k)
        .key("calendar-previous");
    let today = Button::new("Today")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .help("Go to Today")
        .disabled(browsing.is_on_today())
        .on_press(|host: &mut H| move_page(host, Browsing::go_to_today))
        .build(k)
        .key("calendar-today");
    let next = IconButton::new(&icons::NEXT)
        .variant(IconButtonVariant::GhostMuted)
        .label("Next")
        .help(stepping(browsing.kind(), 1))
        .on_press(|host: &mut H| move_page(host, |browsing| browsing.step(1)))
        .build(k)
        .key("calendar-next");
    let titles: Vec<&str> = Kind::ALL.iter().map(|kind| kind.title()).collect();
    let shown = Kind::ALL.iter().position(|kind| *kind == browsing.kind());
    let views = SegmentedControl::new(&titles, shown)
        .label("View")
        .as_tabs()
        .fit()
        .on_pick(|host: &mut H, i, _: &mut Tx| {
            if let Some(&kind) = Kind::ALL.get(i) {
                show(host, kind);
            }
        })
        .build(k)
        .key("calendar-views");
    row()
        .key("calendar-navigation")
        .gap(space::SM)
        .center_y()
        .child(row().gap(space::XS).center_y().child(previous).child(today).child(next))
        .child(views)
}

/// Moves the page as `go` says, ending a search: the page it moves to is what the person
/// asked to see.
pub(crate) fn move_page<H: CalendarHost, R>(host: &mut H, go: impl FnOnce(&mut Browsing) -> R) -> R {
    let half = host.calendar_half_mut();
    half.search.end();
    go(half.browsing_mut())
}

/// Shows `kind`, kept for the next time the calendar opens. False when it shows already.
pub(crate) fn show<H: CalendarHost>(host: &mut H, kind: Kind) -> bool {
    let shown = move_page(host, |browsing| browsing.show(kind));
    if shown {
        host.keep_view(kind);
    }
    shown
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
