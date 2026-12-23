use std::collections::BTreeMap;

use ore_calendar::calendar::{AccessRole, Calendar, CalendarId, Palette, Swatch};
use ore_calendar::event::{Reminder, ReminderMethod};
use ore_calendar::store::CalendarList;
use rune::{Key, KeyEvent, Mods, PointerPress, Runtime};

use super::*;
use crate::Kind;
use crate::sidebar::{CalendarMenu, calendar_key};
use crate::tests::{ACCOUNT, HOLIDAYS, Host, OWN, TEAM, click, element, host, settle, shown, shows, window};

fn key(name: &str) -> String {
    format!("{KEY}-{name}")
}

fn press(rt: &mut Runtime<Host>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

/// The window, the account's palette offering calendars colours 1, 2 and 10.
fn colorful() -> Runtime<Host> {
    let mut host = host(Kind::Week);
    let swatch = |background: &str| Swatch { background: background.to_owned(), foreground: "#1d1d1d".to_owned() };
    let calendars: BTreeMap<String, Swatch> =
        [("1", "#ac725e"), ("2", "#7bd148"), ("10", "#16a765")].map(|(id, hex)| (id.to_owned(), swatch(hex))).into();
    let palette = host.store.account(ACCOUNT).map(|account| account.palette.clone()).unwrap_or_default();
    host.store.set_palette(ACCOUNT, Palette { calendars, ..palette });
    window(host)
}

/// Opens the settings of calendar `id` from its row's context menu.
fn open_settings(rt: &mut Runtime<Host>, id: CalendarId) {
    rt.update(|host, _| {
        host.half.calendar_menu = Some(CalendarMenu { calendar: id, at: PointerPress { x: 120.0, y: 300.0 } })
    });
    settle(rt);
    click(rt, "calendar-menu-settings");
}

fn calendar(rt: &Runtime<Host>, id: CalendarId) -> Calendar {
    rt.state.store.calendar(id).expect("the calendar is there").clone()
}

/// The palette's colour the open sheet has picked for its calendar, if it is one of the palette's.
fn picked(rt: &Runtime<Host>) -> Option<String> {
    let edit = rt.state.half.calendar_settings.edit().expect("the settings are open");
    let calendar = calendar(rt, edit.calendar());
    let palette = rt.state.store.account(calendar.account).map(|account| account.palette.clone()).unwrap_or_default();
    edit.color(&calendar, &palette).map(str::to_owned)
}

fn popups(calendar: &Calendar) -> Vec<u32> {
    calendar
        .default_reminders
        .iter()
        .filter(|reminder| reminder.method == ReminderMethod::Popup)
        .map(|reminder| reminder.minutes)
        .collect()
}

#[test]
fn the_menu_opens_a_calendars_settings_as_they_are() {
    let mut rt = colorful();
    open_settings(&mut rt, TEAM);
    assert_eq!(rt.state.half.calendar_menu, None, "the menu closes");
    assert_eq!(rt.state.half.calendar_settings.calendar(), Some(TEAM));
    assert!(rt.state.half.is_asking(), "the calendar's keys wait while it is open");
    assert_eq!(element(&rt, &key("dialog")).label.as_deref(), Some("Team"), "titled with the calendar's own name");
    assert_eq!(rt.state.half.calendar_settings.name.text, "Team");
    assert_eq!(picked(&rt).as_deref(), Some("2"), "its colour, whatever its letters’ case");
    assert!(shown(&rt, &key("color-1")) && !shown(&rt, &key("color-own")));
    assert!(shown(&rt, &key("add-alert")), "a calendar to write to sets its notifications");
    assert!(shown(&rt, &key("remove")), "someone else's calendar comes off the list");
}

#[test]
fn save_renames_recolours_and_sets_the_notifications_and_closes() {
    let mut rt = colorful();
    open_settings(&mut rt, TEAM);
    click(&mut rt, &key("name"));
    press(&mut rt, Key::Text(" (work)".to_owned()));
    click(&mut rt, &key("color-10"));
    assert_eq!(picked(&rt).as_deref(), Some("10"));
    click(&mut rt, &key("add-alert"));
    click(&mut rt, &key("alert-0-trigger"));
    click(&mut rt, &key("alert-0-option-30"));
    assert!(!shown(&rt, &key("alert-0-option-30")) && shown(&rt, &key("dialog")), "the menu closes, the sheet stays");
    assert_eq!(calendar(&rt, TEAM).summary_override, None, "nothing changes before Save");

    click(&mut rt, &key("save"));
    assert!(!rt.state.half.calendar_settings.is_open() && !shown(&rt, &key("dialog")));
    let team = calendar(&rt, TEAM);
    assert_eq!(team.title(), "Team (work)");
    assert_eq!(team.background.as_deref(), Some("#16a765"));
    assert_eq!(popups(&team), [30]);
}

#[test]
fn return_in_the_name_saves_and_a_blank_name_gives_the_calendar_its_own_back() {
    let mut rt = colorful();
    open_settings(&mut rt, TEAM);
    click(&mut rt, &key("name"));
    press(&mut rt, Key::Text(" (work)".to_owned()));
    press(&mut rt, Key::Enter);
    assert!(!rt.state.half.calendar_settings.is_open());
    assert_eq!(calendar(&rt, TEAM).title(), "Team (work)");

    open_settings(&mut rt, TEAM);
    assert_eq!(rt.state.half.calendar_settings.name.text, "Team (work)");
    rt.update(|host, _| {
        host.half.calendar_settings.name.replace_text("");
        change(host, |open| open.edit.set_name(""));
    });
    click(&mut rt, &key("save"));
    let team = calendar(&rt, TEAM);
    assert_eq!((team.title(), team.summary_override.as_deref()), ("Team", None));
}

#[test]
fn cancel_and_escape_leave_the_calendar_as_it_was() {
    let mut rt = colorful();
    let before = calendar(&rt, TEAM);
    open_settings(&mut rt, TEAM);
    click(&mut rt, &key("color-10"));
    click(&mut rt, &key("cancel"));
    assert!(!rt.state.half.calendar_settings.is_open());
    assert_eq!(calendar(&rt, TEAM), before);

    open_settings(&mut rt, TEAM);
    assert_eq!(picked(&rt).as_deref(), Some("2"), "opened afresh");
    click(&mut rt, &key("color-10"));
    press(&mut rt, Key::Escape);
    assert!(!rt.state.half.calendar_settings.is_open() && !shown(&rt, &key("dialog")));
    assert_eq!(calendar(&rt, TEAM), before);
}

#[test]
fn escape_closes_a_notifications_menu_before_the_sheet() {
    let mut rt = colorful();
    open_settings(&mut rt, TEAM);
    click(&mut rt, &key("add-alert"));
    click(&mut rt, &key("alert-0-trigger"));
    assert!(shown(&rt, &key("alert-0-option-30")));
    press(&mut rt, Key::Escape);
    assert!(!shown(&rt, &key("alert-0-option-30")), "the menu closes");
    assert!(rt.state.half.calendar_settings.is_open(), "the sheet stays");
}

#[test]
fn notifications_come_and_go_up_to_as_many_as_a_calendar_keeps() {
    let mut rt = colorful();
    open_settings(&mut rt, TEAM);
    for _ in 0..Reminders::MOST {
        click(&mut rt, &key("add-alert"));
    }
    assert!(!shown(&rt, &key("add-alert")), "no more than a calendar keeps");
    assert!(shown(&rt, &key("alert-4-trigger")));
    click(&mut rt, &key("remove-alert-0"));
    assert!(!shown(&rt, &key("alert-4-trigger")) && shown(&rt, &key("add-alert")));
    click(&mut rt, &key("save"));
    assert_eq!(popups(&calendar(&rt, TEAM)).len(), Reminders::MOST - 1);
}

#[test]
fn a_colour_of_its_own_leads_the_palettes_to_go_back_to() {
    let mut host = host(Kind::Week);
    let swatch = Swatch { background: "#ac725e".to_owned(), foreground: "#1d1d1d".to_owned() };
    host.store
        .set_palette(ACCOUNT, Palette { calendars: BTreeMap::from([("1".to_owned(), swatch)]), ..Palette::default() });
    let mut rt = window(host);
    open_settings(&mut rt, TEAM);
    assert_eq!(picked(&rt), None, "Team's #7bd148 isn't in the palette");
    assert!(shown(&rt, &key("color-own")));
    click(&mut rt, &key("color-1"));
    assert_eq!(picked(&rt).as_deref(), Some("1"));
    assert!(shown(&rt, &key("color-own")), "its own stays, to go back to");
    click(&mut rt, &key("color-own"));
    assert_eq!(picked(&rt), None);
    click(&mut rt, &key("save"));
    assert_eq!(calendar(&rt, TEAM).background.as_deref(), Some("#7bd148"), "it keeps its own");
}

#[test]
fn picking_a_colour_moves_none_and_each_says_its_name() {
    let mut rt = colorful();
    open_settings(&mut rt, TEAM);
    let dots = ["color-1", "color-2", "color-10"].map(key);
    let before = dots.clone().map(|dot| element(&rt, &dot).rect);
    click(&mut rt, &key("color-10"));
    assert_eq!(picked(&rt).as_deref(), Some("10"));
    assert_eq!(dots.map(|dot| element(&rt, &dot).rect), before, "the ring fills room every dot keeps");
    let target = element(&rt, &key("color-10"));
    assert!(target.rect[2] >= 24.0 && target.rect[3] >= 24.0, "as big a target as a small control");
    assert_eq!(target.help.as_deref(), Some("Avocado"), "its name on hover");
}

#[test]
fn a_palette_of_many_colours_wraps_within_the_sheet() {
    let mut host = host(Kind::Week);
    let swatch = Swatch { background: "#ac725e".to_owned(), foreground: "#1d1d1d".to_owned() };
    let calendars = (1..=24).map(|id| (id.to_string(), swatch.clone())).collect();
    host.store.set_palette(ACCOUNT, Palette { calendars, ..Palette::default() });
    let mut rt = window(host);
    open_settings(&mut rt, TEAM);
    let row = element(&rt, &key("colors")).rect;
    let (first, last) = (element(&rt, &key("color-1")).rect, element(&rt, &key("color-24")).rect);
    assert!(last[1] > first[1], "onto another line");
    for id in 1..=24 {
        let dot = element(&rt, &key(&format!("color-{id}"))).rect;
        assert!(dot[0] + dot[2] <= row[0] + row[2] + 0.5, "color {id} within the sheet");
    }
}

#[test]
fn a_palette_of_no_colours_offers_none() {
    let mut rt = window(host(Kind::Week));
    open_settings(&mut rt, TEAM);
    assert!(shown(&rt, &key("dialog")) && !shown(&rt, &key("colors")));
}

#[test]
fn the_accounts_own_calendar_offers_no_removal() {
    let mut rt = colorful();
    open_settings(&mut rt, OWN);
    assert!(shown(&rt, &key("dialog")) && !shown(&rt, &key("remove")));
}

#[test]
fn removing_a_calendar_asks_first_and_cancel_keeps_it() {
    let mut rt = colorful();
    open_settings(&mut rt, HOLIDAYS);
    click(&mut rt, &key("remove"));
    assert!(shows(&rt, "Remove “Holidays in Thailand”?"));
    click(&mut rt, &key("remove-cancel"));
    assert!(!shown(&rt, &key("removal-dialog")), "back to the sheet");
    assert!(shown(&rt, &key("dialog")));

    click(&mut rt, &key("remove"));
    press(&mut rt, Key::Escape);
    assert!(!shown(&rt, &key("removal-dialog")) && shown(&rt, &key("dialog")), "Escape steps back to the sheet too");

    click(&mut rt, &key("remove"));
    click(&mut rt, &key("remove-confirm"));
    assert!(!rt.state.half.calendar_settings.is_open() && !shown(&rt, &key("dialog")));
    assert!(rt.state.store.calendar(HOLIDAYS).is_none(), "off the list at once");
    assert!(!shown(&rt, &calendar_key(HOLIDAYS)));
}

#[test]
fn a_calendar_called_by_its_address_keeps_its_name_within_its_dialogs() {
    let address = format!("https://calendar.example/{}/basic.ics", "0123456789".repeat(8));
    let mut host = host(Kind::Week);
    let named =
        Calendar { access: AccessRole::Reader, ..Calendar::new(CalendarId(0), ACCOUNT, "by-address", &address) };
    let list = CalendarList { calendars: vec![named], removed: Vec::new(), complete: false, token: None };
    host.store.apply_calendar_list(ACCOUNT, list);
    let id = host.store.calendar_named(ACCOUNT, "by-address").unwrap().id;
    let mut rt = window(host);
    open_settings(&mut rt, id);
    click(&mut rt, &key("remove"));
    for dialog in ["dialog", "removal-dialog"] {
        let path = element(&rt, &key(dialog)).path;
        let header = format!("{path}/header");
        let elements = rt.elements();
        let title = elements.iter().find(|element| element.path.starts_with(&header) && element.text.is_some());
        let title = title.expect("a title");
        let line = title.rect[3] / 24.0;
        assert!(line >= 3.0, "{dialog}: on {line} lines");
    }
}

#[test]
fn a_calendar_gone_while_its_settings_are_open_takes_them_with_it() {
    let mut rt = colorful();
    open_settings(&mut rt, HOLIDAYS);
    rt.update(|host, _| assert!(host.change_calendars(CalendarIntent::RemoveCalendar { calendar: HOLIDAYS })));
    settle(&mut rt);
    assert!(!shown(&rt, &key("dialog")), "nothing left to set");
    rt.update(|host, _| crate::follow(host));
    assert!(!rt.state.half.calendar_settings.is_open() && !rt.state.half.is_asking(), "the keys move again");
}

#[test]
fn an_account_gone_takes_the_settings_of_its_calendars_with_it() {
    let mut rt = colorful();
    open_settings(&mut rt, TEAM);
    rt.update(|host, _| crate::follow(host));
    assert!(rt.state.half.calendar_settings.is_open(), "the calendar and its account are here");
    rt.update(|host, _| {
        host.accounts.clear();
        crate::follow(host);
    });
    settle(&mut rt);
    assert!(!rt.state.half.calendar_settings.is_open() && !shown(&rt, &key("dialog")));
}

#[test]
fn leaving_the_calendar_puts_the_settings_away() {
    let mut rt = colorful();
    open_settings(&mut rt, TEAM);
    rt.update(|host, _| host.half.dismiss());
    settle(&mut rt);
    assert!(!rt.state.half.calendar_settings.is_open() && !shown(&rt, &key("dialog")));
}

#[test]
fn a_calendar_of_busy_times_alone_has_no_notifications_to_set() {
    let mut host = host(Kind::Week);
    let busy = Calendar {
        access: AccessRole::FreeBusyReader,
        default_reminders: vec![Reminder::popup(10)],
        ..host.store.calendar(HOLIDAYS).unwrap().clone()
    };
    host.store.apply_calendar_list(
        ACCOUNT,
        CalendarList { calendars: vec![busy], removed: Vec::new(), complete: false, token: None },
    );
    let mut rt = window(host);
    open_settings(&mut rt, HOLIDAYS);
    assert!(shown(&rt, &key("dialog")) && !shown(&rt, &key("add-alert")) && !shows(&rt, "Notifications"));
}

#[test]
fn a_long_description_scrolls_with_the_settings_and_leaves_the_buttons_in_the_window() {
    let mut rt = colorful();
    rt.set_viewport((720.0, 480.0), 1.0);
    let said = "Deadlines and days off, kept by the team. ".repeat(60);
    let team = Calendar { details: Some(said.clone()), ..calendar(&rt, TEAM) };
    let list = CalendarList { calendars: vec![team], removed: Vec::new(), complete: false, token: None };
    rt.update(|host, _| host.store.apply_calendar_list(ACCOUNT, list));
    settle(&mut rt);
    open_settings(&mut rt, TEAM);
    for part in ["name", "remove", "cancel", "save"] {
        let [_, y, _, h] = element(&rt, &key(part)).rect;
        assert!(y >= 0.0 && y + h <= 480.0, "{part}: {h} tall from {y}");
    }
    assert_eq!(element(&rt, &key("description")).text.as_deref(), Some(said.trim()));
}
