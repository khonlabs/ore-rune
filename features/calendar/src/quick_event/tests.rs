use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_calendar::occurrence::Occurrence;
use ore_calendar::time::{EventTime, Window};
use ore_ui::{Contrast, PaneStyle};
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, row};

use super::*;
use crate::header::{NEW_EVENT_BUTTON, new_event_button};
use crate::keys::{Command, run};
use crate::tests::{Host, OWN, at, click, element, host, settle, shown, shows, today};
use crate::when::event_key_on;

/// The toolbar's + over the page, and what the calendar lays over them.
fn view(host: &Host, cx: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(host.dark, Contrast::of(cx), PaneStyle::Separate);
    let mut layer = Vec::new();
    let plus = new_event_button(host, scheme, &mut layer);
    let page = col().grow(1.0).w_full().min_h(0.0).child(crate::view(host, scheme, &mut layer));
    crate::overlays(host, scheme, &mut layer);
    rune_kit::root(col().w_full().h_full().child(row().child(plus)).child(page), layer)
}

fn window(host: Host) -> Runtime<Host> {
    let mut rt = Runtime::new(host, view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

fn press(rt: &mut Runtime<Host>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

/// Presses the + and types `words` in the field it opens.
fn typed(kind: Kind, words: &str) -> Runtime<Host> {
    let mut rt = window(host(kind));
    click(&mut rt, NEW_EVENT_BUTTON);
    assert!(shown(&rt, FIELD), "the field under the +");
    click(&mut rt, FIELD);
    press(&mut rt, Key::Text(words.to_owned()));
    rt
}

/// The events titled `title`.
fn titled(rt: &Runtime<Host>, title: &str) -> Vec<Occurrence> {
    let window = Window::days(date(2026, 12, 1), date(2027, 1, 31), &TimeZone::UTC);
    let occurrences = rt.state.store.occurrences(window, &TimeZone::UTC);
    occurrences.into_iter().filter(|occurrence| occurrence.event.title == title).collect()
}

#[test]
fn what_is_typed_reads_as_a_title_and_a_time_as_it_is_typed() {
    let rt = typed(Kind::Week, "Lunch with Mika Thursday 12:30-1:30pm");
    assert!(shows(&rt, "Lunch with Mika"));
    assert!(shows(&rt, "Thursday 10 December · 12:30 – 13:30"));
    assert!(titled(&rt, "Lunch with Mika").is_empty(), "nothing added before Return");
}

#[test]
fn return_adds_the_event_and_shows_its_details_where_the_page_has_it() {
    let mut rt = typed(Kind::Week, "Lunch with Mika Thursday 12:30-1:30pm");
    press(&mut rt, Key::Enter);
    assert!(!shown(&rt, FIELD), "the field closes");
    let added = titled(&rt, "Lunch with Mika");
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].event.calendar, OWN);
    assert_eq!(added[0].time, EventTime::timed(at("2026-12-10T12:30:00Z"), at("2026-12-10T13:30:00Z"), Some("UTC")));
    let browsing = rt.state.half.browsing();
    assert_eq!(browsing.kind(), Kind::Week, "the page stays");
    assert_eq!(browsing.details(), Some(&added[0].id()));
}

#[test]
fn an_event_at_an_hour_out_of_sight_comes_whole_into_sight_its_details_clear_of_the_notice_of_it() {
    for kind in [Kind::Day, Kind::Week] {
        let mut rt = typed(kind, "Dinner today 20:00");
        press(&mut rt, Key::Enter);
        let added = titled(&rt, "Dinner")[0].id();
        let [_, top, _, tall] = element(&rt, "hours").rect;
        let [_, y, _, height] = element(&rt, &event_key_on(&added, today())).rect;
        assert!(y >= top && y + height <= top + tall, "{kind:?}: {y} {height} in {top} {tall}");
        let [_, y, _, height] = element(&rt, crate::details::KEY).rect;
        assert!(y + height <= rt.viewport().1 - crate::details::FOOT, "{kind:?}: {y} {height}");
    }
}

#[test]
fn an_event_off_the_page_shows_on_its_day() {
    let mut rt = typed(Kind::Week, "Dentist Dec 21 at 9am");
    press(&mut rt, Key::Enter);
    let added = titled(&rt, "Dentist");
    assert_eq!(added.len(), 1);
    let browsing = rt.state.half.browsing();
    assert!(browsing.page().contains(date(2026, 12, 21)));
    assert_eq!(browsing.details(), Some(&added[0].id()));
}

#[test]
fn a_day_alone_adds_a_whole_day_and_thai_reads_too() {
    let mut rt = typed(Kind::Month, "Strategy day Friday");
    press(&mut rt, Key::Enter);
    assert_eq!(titled(&rt, "Strategy day")[0].time, EventTime::day(date(2026, 12, 11)));

    let mut rt = typed(Kind::Week, "ประชุมทีม พรุ่งนี้ บ่าย 2");
    assert!(shows(&rt, "ประชุมทีม"));
    press(&mut rt, Key::Enter);
    let added = titled(&rt, "ประชุมทีม");
    assert_eq!(added[0].time.window(&TimeZone::UTC).start, at("2026-12-10T14:00:00Z"));
}

#[test]
fn what_repeats_says_so_and_is_added_as_a_series() {
    let mut rt = typed(Kind::Week, "Retro every Friday 9-9:15am until Dec 25");
    assert!(shows(&rt, "Friday 11 December · 09:00 – 09:15 · Weekly on Friday, until 25 December 2026"));
    press(&mut rt, Key::Enter);
    let starts: Vec<_> = titled(&rt, "Retro").iter().map(|added| added.time.window(&TimeZone::UTC).start).collect();
    let fridays = ["2026-12-11T09:00:00Z", "2026-12-18T09:00:00Z", "2026-12-25T09:00:00Z"].map(at);
    assert_eq!(starts, fridays);
}

#[test]
fn one_that_repeats_shows_the_details_of_its_first() {
    for (words, title) in [("Retro every Friday 9am", "Retro"), ("Bins every Friday", "Bins")] {
        for kind in [Kind::Week, Kind::Month, Kind::Schedule] {
            let mut rt = typed(kind, words);
            press(&mut rt, Key::Enter);
            let first = titled(&rt, title)[0].id();
            assert_eq!(rt.state.half.browsing().details(), Some(&first), "{kind:?}: {words}");
            assert!(shown(&rt, crate::details::KEY), "{kind:?}: {words}");
        }
    }
}

#[test]
fn return_in_the_empty_field_adds_nothing_and_escape_lets_it_go() {
    let mut rt = typed(Kind::Week, "");
    press(&mut rt, Key::Enter);
    assert!(shown(&rt, FIELD), "still open");
    press(&mut rt, Key::Text("Gym".to_owned()));
    press(&mut rt, Key::Escape);
    assert!(!shown(&rt, FIELD));
    assert!(titled(&rt, "Gym").is_empty());
    assert!(!rt.state.half.quick_event.is_open());
}

#[test]
fn quick_event_opens_from_its_key_while_there_is_a_calendar_to_add_to() {
    let mut rt = window(host(Kind::Week));
    let mut opened = false;
    rt.update(|host, tx| opened = run(host, Command::QuickEvent, tx));
    settle(&mut rt);
    assert!(opened);
    assert!(shown(&rt, FIELD));

    let mut alone = host(Kind::Week);
    alone.store = ore_calendar::store::CalendarStore::default();
    let mut rt = window(alone);
    let mut opened = true;
    rt.update(|host, tx| opened = run(host, Command::QuickEvent, tx));
    assert!(!opened, "no calendar to add an event to");
}
