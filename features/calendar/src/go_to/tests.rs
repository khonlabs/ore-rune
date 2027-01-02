use jiff::civil::date;
use ore_ui::{Contrast, PaneStyle};
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, col};

use super::*;
use crate::tests::{Host, click, host, settle, shown, today};
use crate::{Kind, toolbar};

/// The bar over the calendar's page, its title among it, and the month it lays over them.
fn view(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(host.dark, Contrast::Standard, PaneStyle::Separate);
    let mut layer = Vec::new();
    let toolbar = toolbar(host, scheme, &mut layer);
    let page = crate::view(host, scheme, &mut layer);
    rune_kit::root(col().w_full().h_full().child(toolbar).child(page), layer)
}

fn window(host: Host) -> Runtime<Host> {
    let mut rt = Runtime::new(host, view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

fn cell(day: jiff::civil::Date) -> String {
    format!("{PICKER}-day-{}", day.strftime("%Y-%m-%d"))
}

fn is_open(rt: &Runtime<Host>) -> bool {
    rt.state.half.go_to.is_open()
}

#[test]
fn the_title_opens_the_month_on_the_pages_day_and_a_pick_goes_there() {
    let mut rt = window(host(Kind::Week));
    assert!(!shown(&rt, PICKER));
    click(&mut rt, "calendar-heading");
    assert!(is_open(&rt) && shown(&rt, PICKER));
    let focused = rt.elements().into_iter().find(|element| element.focused).and_then(|element| element.key);
    assert_eq!(focused, Some(cell(today())), "the day the page is made around takes the keyboard");

    click(&mut rt, &cell(date(2026, 12, 24)));
    assert!(!is_open(&rt) && !shown(&rt, PICKER));
    let browsing = rt.state.half.browsing();
    assert_eq!((browsing.kind(), browsing.anchor()), (Kind::Week, date(2026, 12, 24)), "in the same view");
}

#[test]
fn the_arrows_and_return_pick_a_day_and_escape_closes_it() {
    let mut rt = window(host(Kind::Day));
    rt.update(|host, tx| {
        open(host, tx);
    });
    settle(&mut rt);
    for key in [Key::Down, Key::Right, Key::Enter] {
        rt.key(KeyEvent { key, mods: Mods::default() });
        settle(&mut rt);
    }
    assert_eq!(rt.state.half.browsing().anchor(), date(2026, 12, 17), "a week and a day on");
    assert!(!is_open(&rt));

    rt.update(|host, tx| {
        open(host, tx);
    });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(!is_open(&rt));
    assert_eq!(rt.state.half.browsing().anchor(), date(2026, 12, 17), "nowhere");
}

#[test]
fn the_month_starts_its_weeks_on_the_calendars_first_day() {
    let mut rt = window(host(Kind::Month));
    rt.update(|host, tx| {
        open(host, tx);
    });
    settle(&mut rt);
    let first = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(&format!("{PICKER}-wd-0")));
    assert_eq!(first.and_then(|element| element.label).as_deref(), Some("Monday"));
}

#[test]
fn it_opens_once_and_closes_as_the_person_leaves_for_the_mail() {
    let mut rt = window(host(Kind::Week));
    let mut opened = (false, false);
    rt.update(|host, tx| opened = (open(host, tx), open(host, tx)));
    assert_eq!(opened, (true, false), "open already");
    rt.update(|host, _| host.half.dismiss());
    settle(&mut rt);
    assert!(!is_open(&rt) && !shown(&rt, PICKER));
}
