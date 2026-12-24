use std::collections::BTreeMap;

use ore_calendar::store::EventPage;
use rune::Runtime;

use crate::Kind;
use crate::tests::{Host, TEAM, host, meeting, settle, window};

/// The pages of lines: the schedule, and what a search finds.
const PAGES: [(Kind, &str); 2] = [(Kind::Schedule, ""), (Kind::Week, "talk")];

/// The calendar showing `kind`'s page, or what `words` find, of ten talks a day from 10 to 30
/// December, some of them with a place: far more than a window shows.
fn long_page((kind, words): (Kind, &str)) -> Runtime<Host> {
    let mut full = host(kind);
    let talk = |(day, hour): (i32, i32)| {
        let at = |minute: i32| format!("2026-12-{day}T{hour:02}:{minute:02}:00Z");
        let mut talk = meeting(TEAM, &format!("Talk {day} at {hour}"), &at(0), &at(30));
        if (day + hour) % 3 == 0 {
            talk.location = "Hall".to_owned();
        }
        talk
    };
    let events = (10..=30).flat_map(|day| (8..18).map(move |hour| (day, hour))).map(talk).collect();
    full.store.apply_events(EventPage { calendar: TEAM, events, removed: Vec::new(), listing: None });
    let mut rt = window(full);
    rt.update(|host, _| host.half.search_for(words));
    settle(&mut rt);
    rt
}

/// Turns the wheel over the page, `by` points down it.
fn scroll(rt: &mut Runtime<Host>, by: f32) {
    rt.wheel(600.0, 400.0, -by);
    rt.frame(1.0 / 60.0);
}

/// The top of each talk's line that shows.
fn tops(rt: &Runtime<Host>) -> BTreeMap<String, f32> {
    let shows = |key: &str, top: f32| key.contains("Talk") && (0.0..700.0).contains(&top);
    rt.elements()
        .into_iter()
        .filter_map(|element| Some((element.key?, element.rect[1])))
        .filter(|(key, top)| shows(key, *top))
        .collect()
}

#[test]
fn a_page_scrolled_far_in_one_go_stops_where_small_steps_take_it() {
    for page in PAGES {
        let [at_once, in_steps] = [1, 40].map(|steps| {
            let mut rt = long_page(page);
            for _ in 0..steps {
                scroll(&mut rt, 3_000.0 / steps as f32);
            }
            settle(&mut rt);
            tops(&rt)
        });
        assert!(!at_once.is_empty(), "{page:?}");
        assert_eq!(at_once, in_steps, "{page:?}");
    }
}

#[test]
fn the_lines_go_by_just_as_far_as_the_page_is_scrolled_up_past_those_not_built_yet() {
    for page in PAGES {
        let mut rt = long_page(page);
        scroll(&mut rt, 100_000.0);
        settle(&mut rt);
        let mut before = tops(&rt);
        for step in 0..100 {
            scroll(&mut rt, -30.0);
            let after = tops(&rt);
            let gone_by = after.iter().filter_map(|(line, top)| Some((line, top - before.get(line)?)));
            for (line, by) in gone_by {
                assert!((by - 30.0).abs() < 0.5, "{page:?}, step {step}: {line} went by {by}");
            }
            before = after;
        }
    }
}
