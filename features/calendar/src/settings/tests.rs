use jiff::civil::Weekday;
use ore_calendar::time::zone_named;
use ore_ui::{Contrast, PaneStyle};
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, col};

use super::*;
use crate::Kind;
use crate::tests::{Host, click, host, settle, shown, shows};

/// The page alone, as Settings shows it.
fn view(host: &Host, _: &mut Cx<Host>) -> El {
    let k = &host.theme.scheme(host.dark, Contrast::Standard, PaneStyle::Separate).kit;
    let mut layer = Vec::new();
    let page = settings_page(host, k, &mut layer);
    rune_kit::root(col().w_full().h_full().padding(space::LG).child(page), layer)
}

fn opened() -> Runtime<Host> {
    let mut rt = Runtime::new(host(Kind::Week), view, (640.0, 720.0), Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

fn press(rt: &mut Runtime<Host>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

/// Picks option `id` of open menu `menu`, scrolling its list to it as the person would.
fn pick(rt: &mut Runtime<Host>, menu: Menu, id: &str) {
    let option = format!("{}-option-{id}", menu.key());
    let rect = |rt: &Runtime<Host>, key: &str| {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect)
    };
    let list = rect(rt, &format!("{}-content", menu.key())).expect("the menu is open");
    let [x, top, w, h] = list;
    for _ in 0..24 {
        let [_, y, _, height] = rect(rt, &option).unwrap_or_else(|| panic!("{option} is listed"));
        if y >= top && y + height <= top + h {
            break;
        }
        rt.wheel(x + w / 2.0, top + h / 2.0, if y < top { 30.0 } else { -30.0 });
        settle(rt);
    }
    click(rt, &option);
}

fn open_menu(rt: &Runtime<Host>) -> Option<Menu> {
    rt.state.half.settings.menu
}

#[test]
fn the_page_groups_the_layout_the_second_zone_and_the_events_each_as_chosen() {
    let rt = opened();
    for words in ["Layout", "Time Zones", "Events", "Week starts on", "Show weekends", "Show week numbers"] {
        assert!(shows(&rt, words), "{words}");
    }
    for words in ["Working hours", "Second time zone", "Show declined events"] {
        assert!(shows(&rt, words), "{words}");
    }
    for chosen in ["Automatic", "08:00", "18:00", "None"] {
        assert!(shows(&rt, chosen), "{chosen}, as chosen to begin with");
    }
}

#[test]
fn switches_turn_the_weekends_the_week_numbers_and_declined_events_off_and_on() {
    let mut rt = opened();
    click(&mut rt, "calendar-show-weekends");
    assert!(!rt.state.choices.weekends);
    assert_eq!(rt.state.half.browsing().page().days().len(), 5, "the week laid out again, Monday to Friday");
    click(&mut rt, "calendar-show-weekends");
    assert!(rt.state.choices.weekends);
    assert_eq!(rt.state.half.browsing().page().days().len(), 7);

    click(&mut rt, "calendar-show-week-numbers");
    assert!(rt.state.choices.week_numbers);
    click(&mut rt, "calendar-show-declined-events");
    assert!(!rt.state.choices.declined);
}

#[test]
fn the_week_starts_on_the_day_picked_from_its_menu() {
    let mut rt = opened();
    let automatic = "The first day of each week in the week, month and year views: Monday, as your region has it.";
    assert!(shows(&rt, automatic), "the day it comes to is said");
    click(&mut rt, "calendar-week-start-trigger");
    assert_eq!(open_menu(&rt), Some(Menu::WeekStart));
    assert!(shown(&rt, "calendar-week-start-option-saturday"), "every day weeks can start on");

    click(&mut rt, "calendar-week-start-option-sunday");
    assert_eq!(rt.state.choices.week_start, WeekStart::Sunday);
    assert_eq!(open_menu(&rt), None, "closed by the choice");
    assert!(!shown(&rt, "calendar-week-start-content"));
    assert_eq!(rt.state.half.browsing().page().first().weekday(), Weekday::Sunday);
    assert!(shows(&rt, "Sunday") && !shows(&rt, automatic));
}

#[test]
fn the_working_day_ends_after_it_starts() {
    let mut rt = opened();
    click(&mut rt, "calendar-day-starts-trigger");
    assert!(shown(&rt, "calendar-day-starts-option-0") && shown(&rt, "calendar-day-starts-option-23"));
    assert!(!shown(&rt, "calendar-day-starts-option-24"), "a day starts by 23:00");
    pick(&mut rt, Menu::DayStarts, "20");
    assert_eq!(rt.state.choices.working_hours, WorkingHours::new(20, 21), "its end moved after its start");

    click(&mut rt, "calendar-day-ends-trigger");
    assert!(!shown(&rt, "calendar-day-ends-option-20"), "only the hours after the start");
    pick(&mut rt, Menu::DayEnds, "24");
    assert_eq!(rt.state.choices.working_hours, WorkingHours::new(20, 24));
    assert!(shows(&rt, "20:00") && shows(&rt, "24:00"));
}

#[test]
fn escape_closes_a_menu_without_choosing() {
    let mut rt = opened();
    click(&mut rt, "calendar-day-ends-trigger");
    assert_eq!(open_menu(&rt), Some(Menu::DayEnds));
    press(&mut rt, Key::Escape);
    assert_eq!(open_menu(&rt), None);
    assert_eq!(rt.state.choices.working_hours, WorkingHours::DEFAULT);

    click(&mut rt, "calendar-day-ends-trigger");
    click(&mut rt, "calendar-day-ends-trigger");
    assert_eq!(open_menu(&rt), None, "its control closes it again");
}

#[test]
fn a_menu_left_open_closes_with_settings() {
    let mut rt = opened();
    click(&mut rt, "calendar-week-start-trigger");
    assert_eq!(open_menu(&rt), Some(Menu::WeekStart));
    rt.update(|host, _| host.half.close_settings());
    assert_eq!(open_menu(&rt), None, "not open again as Settings opens again");
}

#[test]
fn the_second_zone_is_a_city_found_by_its_name_or_none() {
    let mut rt = opened();
    click(&mut rt, "calendar-second-zone-trigger");
    assert!(rt.state.half.settings.zones.is_open());
    press(&mut rt, Key::Text("bangkok".to_owned()));
    assert!(shows(&rt, "Bangkok") && !shows(&rt, "London"), "the cities by that name");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.choices.second_zone.as_deref(), Some("Asia/Bangkok"));
    assert!(!rt.state.half.settings.zones.is_open(), "closed by the choice");
    assert!(shows(&rt, "Bangkok"), "the city chosen, shown on its control");

    let once = "The zone you’re in now, so the day and week views show its hours once.";
    assert!(!shows(&rt, once));
    rt.update(|host, _| {
        let now = host.half.now();
        host.half.keep_time(now, zone_named("Asia/Bangkok").unwrap());
    });
    settle(&mut rt);
    assert!(shows(&rt, once), "the person travelled there");

    click(&mut rt, "calendar-second-zone-trigger");
    press(&mut rt, Key::Home);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.choices.second_zone, None, "none, first of all");
    assert!(shows(&rt, "None"));
}

#[test]
fn the_zones_searched_are_none_then_each_city_beside_its_region() {
    let none = &ZONES[0];
    assert_eq!((none.id.as_str(), none.label.as_str()), (NO_ZONE, "None"));
    let buenos_aires = ZONES.iter().find(|zone| zone.id == "America/Argentina/Buenos_Aires").unwrap();
    assert_eq!((buenos_aires.label.as_str(), buenos_aires.detail.as_str()), ("Buenos Aires", "America › Argentina"));
    assert_eq!(ZONES.len(), world_zones().len() + 1);
}
