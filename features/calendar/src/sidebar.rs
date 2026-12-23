//! The calendar's sidebar: the search field and a month to pick days from, then each account's calendars under its
//! address, a box in a calendar's colour showing or hiding its events, then the calendars hidden
//! from the list, then the accounts whose calendars wait for the person to sign in again. Showing
//! and hiding go to the calendars' services as any change does ([`CalendarHost::change_calendars`]),
//! the same on the web and every device.

pub mod add_calendar;
pub mod calendar_settings;
mod mini_month;
mod status;

use ore_calendar::calendar::{Calendar, CalendarId};
use ore_calendar::change::CalendarListChange;
use ore_calendar::intent::CalendarIntent;
use ore_core::Account;
use ore_core::sync::Status;
use ore_ui::{Scheme, icons, space};
use rune::{El, PointerPress, Tx, col, el, icon, row};
use rune_kit::shell::{Sidebar, SidebarRow, SidebarSection};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, MenuItem};

use crate::look::calendar_tint;
use crate::{CalendarHost, search};

/// The side of a calendar's box, and how round its corners are.
const BOX: f32 = 14.0;
const BOX_RADIUS: f32 = 3.0;
/// How thick the box's outline is while its calendar's events are hidden.
const BOX_LINE: f32 = 1.5;
/// How light a calendar's colour is, as its luminance, for its box to be ticked in black: white
/// stands out 3:1 from any darker one.
const PALE: f32 = 0.3;

/// The context menu open on a calendar's row, where the person pressed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalendarMenu {
    calendar: CalendarId,
    at: PointerPress,
}

/// The sidebar, `footer` at its foot; what hangs from its head, as Search Options does, is laid in
/// `layer`.
pub fn view<H: CalendarHost>(host: &H, scheme: &Scheme, footer: El, layer: &mut Vec<El>) -> El {
    let k = &scheme.kit;
    let calendars = host.calendars().calendars();
    let head =
        col().w_full().gap(space::SM).child(search::field(host, scheme, layer)).child(mini_month::view(host, scheme));
    let mut sidebar = Sidebar::new().label("Calendars").header(head);
    let mut waiting = Vec::new();
    for account in host.accounts() {
        let status = host.calendar_status(account.id);
        let listed: Vec<&Calendar> =
            calendars.iter().copied().filter(|calendar| calendar.account == account.id && !calendar.hidden).collect();
        if !listed.is_empty() {
            sidebar = sidebar.section(account_section(host, account, status.as_ref(), &listed, k));
        } else if status.as_ref().is_some_and(|status| status.waits_for_sign_in().is_some()) {
            waiting.push(account);
        }
    }
    let hidden: Vec<&Calendar> = calendars.iter().copied().filter(|calendar| calendar.hidden).collect();
    if !hidden.is_empty() {
        sidebar = sidebar.section(hidden_section::<H>(&hidden, k));
    }
    if !waiting.is_empty() {
        sidebar = sidebar.section(waiting_section::<H>(&waiting, k));
    }
    sidebar.footer(footer).build(k)
}

/// The key of calendar `id`'s row.
pub fn calendar_key(id: CalendarId) -> String {
    format!("calendar-{}", id.0)
}

/// `account`'s calendars under its address, beside a mark of where keeping them in step stands.
fn account_section<H: CalendarHost>(
    host: &H,
    account: &Account,
    status: Option<&Status>,
    calendars: &[&Calendar],
    k: &Kit,
) -> SidebarSection {
    let rows = calendars.iter().map(|calendar| calendar_row(host, calendar, k));
    let mut section =
        SidebarSection::new(account.email.clone()).key(format!("calendar-account-{}", account.id.0)).rows(rows);
    let zone = host.calendar_half().zone();
    if let Some(mark) = status.and_then(|status| status::mark::<H>(account.id, status, zone, k)) {
        section = section.action(mark);
    }
    section
}

/// A calendar: a box in its colour, ticked while its events show, that shows or hides them; its
/// name; a lock when the person can only read it, and a warning when it couldn't be read last time.
/// Its context menu shows it alone, shows every calendar, opens its settings, or hides it from the
/// list.
fn calendar_row<H: CalendarHost>(host: &H, calendar: &Calendar, k: &Kit) -> El {
    let c = &k.c;
    let id = calendar.id;
    let mut row =
        SidebarRow::new(calendar.title()).avatar(check_box(calendar_tint(calendar, k.dark), calendar.selected, k));
    if !calendar.is_writable() {
        row = row.trailing(
            icon(&icons::LOCK, 12.0)
                .color(c.icon_faint)
                .help("Read only")
                .key(format!("{}-read-only", calendar_key(id))),
        );
    }
    if let Some(why) = host.unread_calendar(id) {
        let why = format!("Couldn’t be read: {why}");
        row = row.trailing(icon(&icons::WARNING, 12.0).color(c.warning.icon).label(why.clone()).help(why));
    }
    let shown = row
        .selected(false)
        .on_select(move |host: &mut H, _: &mut Tx| {
            if let Some(calendar) = host.calendars().calendar(id) {
                let change = CalendarListChange::Selected(!calendar.selected);
                host.change_calendars(CalendarIntent::ChangeCalendar { calendar: id, change });
            }
        })
        .build(k)
        .key(calendar_key(id))
        .checked(calendar.selected)
        .help(calendar.details.clone().unwrap_or_else(|| calendar.title().to_owned()))
        .on_secondary_press(move |host: &mut H, at: PointerPress, _: &mut Tx| {
            host.calendar_half_mut().calendar_menu = Some(CalendarMenu { calendar: id, at });
        });
    let at = host.calendar_half().calendar_menu.filter(|menu| menu.calendar == id).map(|menu| menu.at);
    menu::<H>(calendar, at, shown).build_trigger(k)
}

/// The context menu open on a calendar, the sheet of a calendar's settings, and Add Calendar, over
/// the window.
pub(crate) fn overlay<H: CalendarHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    calendar_settings::overlay(host, &scheme.kit, layer);
    add_calendar::overlay(host, &scheme.kit, layer);
    let Some(open) = host.calendar_half().calendar_menu else { return };
    let Some(calendar) = host.calendars().calendar(open.calendar) else { return };
    menu::<H>(calendar, Some(open.at), el()).build_overlay(&scheme.kit, layer);
}

/// A rounded box in `tint`: filled and ticked while its calendar's events show, outlined while they
/// don't.
fn check_box(tint: rune::Color, ticked: bool, k: &Kit) -> El {
    let shape = el().size(BOX, BOX).radius(BOX_RADIUS).center();
    if ticked {
        shape.fill(tint).child(icon(&icons::CHECK, 10.0).color(tick(tint, k)))
    } else {
        shape.border(BOX_LINE, tint)
    }
}

/// The ink of the tick in a box of `tint`.
fn tick(tint: rune::Color, k: &Kit) -> rune::Color {
    if tint.luminance() > PALE { k.c.black } else { k.c.white }
}

/// The context menu of `calendar`'s row, on `trigger`: open where the person pressed when `at` is
/// some, closed otherwise.
fn menu<H: CalendarHost>(calendar: &Calendar, at: Option<PointerPress>, trigger: El) -> rune_kit::Menu {
    let id = calendar.id;
    let mut menu = rune_kit::context_menu(format!("{}-menu", calendar_key(id)), trigger, at)
        .label("Calendar")
        .item(MenuItem::new("Show Only This Calendar").key("calendar-menu-only").on_select(move |host: &mut H| {
            close_menu(host);
            show_only(host, id);
        }))
        .item(MenuItem::new("Show All Calendars").key("calendar-menu-all").on_select(|host: &mut H| {
            close_menu(host);
            show_all(host);
        }));
    menu = menu.separator().item(MenuItem::new("Calendar Settings…").key("calendar-menu-settings").on_select(
        move |host: &mut H| {
            close_menu(host);
            calendar_settings::open(host, id);
        },
    ));
    // An account's own calendar stays in its list.
    if !calendar.primary {
        menu = menu.item(MenuItem::new("Hide from List").key("calendar-menu-hide").on_select(move |host: &mut H| {
            close_menu(host);
            let change = CalendarListChange::Hidden(true);
            host.change_calendars(CalendarIntent::ChangeCalendar { calendar: id, change });
        }));
    }
    menu.on_close(close_menu::<H>)
}

/// Puts away what the sidebar asks about that has gone ([`crate::follow`]): a calendar's menu or
/// settings once it is no longer listed, and Add Calendar for an account no longer here.
pub(crate) fn follow<H: CalendarHost>(host: &mut H) {
    calendar_settings::follow(host);
    add_calendar::follow(host);
    if host.calendar_half().calendar_menu.is_some_and(|menu| !is_listed(host, menu.calendar)) {
        close_menu(host);
    }
}

/// Whether calendar `id` is on one of the accounts' lists.
pub(crate) fn is_listed<H: CalendarHost>(host: &H, id: CalendarId) -> bool {
    host.calendars()
        .calendar(id)
        .is_some_and(|calendar| host.accounts().iter().any(|account| account.id == calendar.account))
}

fn close_menu<H: CalendarHost>(host: &mut H) {
    host.calendar_half_mut().calendar_menu = None;
}

/// Shows calendar `id`'s events alone among the calendars in the list.
fn show_only<H: CalendarHost>(host: &mut H, id: CalendarId) {
    let changes: Vec<(CalendarId, bool)> = host
        .calendars()
        .calendars()
        .into_iter()
        .filter(|calendar| !calendar.hidden && calendar.selected != (calendar.id == id))
        .map(|calendar| (calendar.id, calendar.id == id))
        .collect();
    for (calendar, shows) in changes {
        host.change_calendars(CalendarIntent::ChangeCalendar { calendar, change: CalendarListChange::Selected(shows) });
    }
}

/// Shows the events of every calendar in the list.
fn show_all<H: CalendarHost>(host: &mut H) {
    let hidden: Vec<CalendarId> = host
        .calendars()
        .calendars()
        .into_iter()
        .filter(|calendar| !calendar.hidden && !calendar.selected)
        .map(|calendar| calendar.id)
        .collect();
    for calendar in hidden {
        host.change_calendars(CalendarIntent::ChangeCalendar { calendar, change: CalendarListChange::Selected(true) });
    }
}

/// The calendars hidden from the list, each to put back in it, its events shown.
fn hidden_section<H: CalendarHost>(calendars: &[&Calendar], k: &Kit) -> SidebarSection {
    let rows = calendars.iter().map(|calendar| {
        let id = calendar.id;
        let title = calendar.title();
        let show = Button::new("Show")
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Small)
            .help("Show in the list, with its events")
            .on_press(move |host: &mut H| {
                let change = CalendarListChange::Hidden(false);
                host.change_calendars(CalendarIntent::ChangeCalendar { calendar: id, change });
            })
            .build(k)
            .key(format!("{}-show", calendar_key(id)))
            .label(format!("Show {title}"));
        SidebarRow::new(title).selected(false).trailing(show).build(k).key(calendar_key(id))
    });
    SidebarSection::new("Hidden").key("calendars-hidden").rows(rows)
}

/// The accounts whose calendars wait for the person to sign in again, as those signed in before
/// Ore asked to read calendars do, each with the way to.
fn waiting_section<H: CalendarHost>(accounts: &[&Account], k: &Kit) -> SidebarSection {
    let rows = accounts.iter().map(|account| {
        let id = account.id;
        let sign_in = Button::new("Reconnect")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .help("Reconnect to let Ore read this account’s calendars")
            .on_press(move |host: &mut H| host.reconnect(id))
            .build(k)
            .key(format!("calendar-account-{}-sign-in", id.0));
        let address = rune::text(account.email.clone()).font(k.ty.ui).color(k.c.text_base).truncate().shrink();
        row()
            .key(format!("calendar-account-{}-waiting", id.0))
            .w_full()
            .gap(space::SM)
            .pl(space::SM)
            .center_y()
            .child(address)
            .child(el().grow(1.0))
            .child(sign_in)
    });
    SidebarSection::new("Not Connected").key("calendars-not-connected").rows(rows)
}

#[cfg(test)]
mod tests;
