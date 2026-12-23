use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_calendar::time::{EventTime, Window};
use rune::{Key, Runtime};

use super::*;
use crate::editor::tests::{draft, press, type_into};
use crate::tests::{Host, OWN, at, click, host, settle, shown, shows, window};
use crate::{Kind, place_at};

/// Thursday 10 December 2026, a day of the week the page shows with no timed events.
fn thursday() -> jiff::civil::Date {
    date(2026, 12, 10)
}

/// Places a new event at 13:00 on Thursday, as a press on that empty hour does.
fn placed(kind: Kind) -> Runtime<Host> {
    let mut rt = window(host(kind));
    rt.update(|host, _| assert!(place_at(host, thursday(), 13 * 60 + 5)));
    settle(&mut rt);
    rt
}

/// Every event's title on Thursday.
fn on_thursday(rt: &Runtime<Host>) -> Vec<String> {
    let window = Window::days(thursday(), thursday(), &TimeZone::UTC);
    rt.state.store.occurrences(window, &TimeZone::UTC).iter().map(|occurrence| occurrence.event.title.clone()).collect()
}

#[test]
fn a_new_event_placed_on_the_page_opens_in_the_quick_editor_hanging_from_where_it_will_be() {
    let rt = placed(Kind::Week);
    assert!(shown(&rt, QUICK), "the quick editor");
    assert!(!shown(&rt, KEY), "not the editor beside the page");
    assert!(shown(&rt, &format!("lifted-{}", thursday())), "the new event drawn where it will be");
    assert!(shows(&rt, "Thursday 10 December · 13:00 – 14:00"), "when it is");
    assert!(shows(&rt, "nok@ore.example"), "the calendar it goes on");
    let new = draft(&rt).unwrap();
    assert_eq!(new.event().calendar, OWN);
    assert_eq!(new.event().time, EventTime::timed(at("2026-12-10T13:00:00Z"), at("2026-12-10T14:00:00Z"), Some("UTC")));
}

#[test]
fn return_in_its_title_adds_the_event_at_once() {
    let mut rt = placed(Kind::Week);
    press(&mut rt, Key::Text("Lunch with Mika".to_owned()));
    assert!(shows(&rt, "Lunch with Mika"), "the event on the page takes its title as it is typed");
    press(&mut rt, Key::Enter);
    assert!(!shown(&rt, QUICK));
    assert!(on_thursday(&rt).contains(&"Lunch with Mika".to_owned()));
}

#[test]
fn more_options_carries_the_event_on_beside_the_page_title_and_all() {
    let mut rt = placed(Kind::Week);
    type_into(&mut rt, "title", "Planning");
    click(&mut rt, &format!("{QUICK}-more"));
    assert!(!shown(&rt, QUICK));
    assert!(shown(&rt, KEY), "the editor beside the page");
    assert_eq!(draft(&rt).unwrap().event().title, "Planning");
    assert!(rt.state.half.editor.is_beside());
}

#[test]
fn escape_or_moving_the_page_lets_the_new_event_go_asking_nothing() {
    let mut rt = placed(Kind::Week);
    type_into(&mut rt, "title", "Gym");
    press(&mut rt, Key::Escape);
    assert!(!rt.state.half.editor.is_open(), "a title alone is let go, unasked");
    assert!(!on_thursday(&rt).contains(&"Gym".to_owned()));

    let mut rt = placed(Kind::Week);
    rt.update(|host, _| {
        crate::header::move_page(host, |browsing| browsing.step(1));
    });
    settle(&mut rt);
    assert!(!rt.state.half.editor.is_open(), "it would hang from nothing");
}

#[test]
fn a_whole_day_placed_in_the_month_opens_in_the_quick_editor_too() {
    let mut rt = window(host(Kind::Month));
    rt.update(|host, _| assert!(crate::actions::quick_event_at(host, EventTime::day(thursday()))));
    settle(&mut rt);
    assert!(shown(&rt, QUICK));
    assert!(shows(&rt, "Thursday 10 December"));
    type_into(&mut rt, "title", "Holiday");
    click(&mut rt, &format!("{QUICK}-save"));
    assert!(on_thursday(&rt).contains(&"Holiday".to_owned()));
}
