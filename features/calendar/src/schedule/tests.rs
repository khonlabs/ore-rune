use jiff::civil::date;
use ore_calendar::calendar::CalendarId;
use ore_calendar::event::EventId;
use ore_calendar::store::EventPage;

use super::*;
use crate::tests::{Host, OWN, TEAM, all_day, click, element, host, meeting, settle, shown, shows, texts, window};

fn event(calendar: CalendarId, remote: &str) -> EventId {
    EventId { calendar, event: remote.to_owned(), instance: None }
}

fn listed(id: &EventId, day: Date) -> String {
    format!("schedule-{}", when::event_key_on(id, day))
}

#[test]
fn only_the_days_with_events_are_listed_in_order() {
    let rt = window(host(Kind::Schedule));
    let days = [date(2026, 12, 9), date(2026, 12, 10), date(2026, 12, 11), date(2026, 12, 12), date(2027, 1, 1)];
    let tops: Vec<f32> = days.iter().map(|day| element(&rt, &format!("schedule-day-{day}")).rect[1]).collect();
    assert!(tops.is_sorted_by(|above, below| above < below), "{tops:?}");
    assert!(!shown(&rt, "schedule-day-2026-12-13"));
    assert!(shows(&rt, "Thu 10 Dec") && shows(&rt, "Fri 1 Jan"), "{:?}", texts(&rt));
}

#[test]
fn an_event_over_two_days_is_listed_under_each() {
    let rt = window(host(Kind::Schedule));
    let late = event(OWN, "Late call");
    assert!(shown(&rt, &listed(&late, date(2026, 12, 11))) && shown(&rt, &listed(&late, date(2026, 12, 12))));
    assert!(shows(&rt, "From 23:00") && shows(&rt, "Until 01:00"), "{:?}", texts(&rt));
    let offsite = element(&rt, &listed(&event(TEAM, "Offsite"), date(2026, 12, 11))).rect;
    assert!(offsite[1] < element(&rt, &listed(&late, date(2026, 12, 11))).rect[1], "all day first");
}

#[test]
fn today_is_headed_as_today_while_it_has_events() {
    let mut rt = window(host(Kind::Schedule));
    assert!(shows(&rt, "Today") && shows(&rt, "Declined"), "{:?}", texts(&rt));
    rt.update(|host, _| host.choices.declined = false);
    settle(&mut rt);
    assert!(!shown(&rt, "schedule-day-2026-12-09"), "today's only event is declined, and hidden");
    assert!(!shows(&rt, "Today"));
}

#[test]
fn a_press_picks_an_event_and_a_heading_shows_its_day() {
    let mut rt = window(host(Kind::Schedule));
    let late = event(OWN, "Late call");
    click(&mut rt, &listed(&late, date(2026, 12, 12)));
    let browsing = rt.state.half.browsing();
    assert_eq!((browsing.kind(), browsing.picked()), (Kind::Schedule, Some(&late)));

    click(&mut rt, "schedule-day-2026-12-10-heading");
    let browsing = rt.state.half.browsing();
    assert_eq!((browsing.kind(), browsing.anchor()), (Kind::Day, date(2026, 12, 10)));
    assert_eq!(rt.state.kept, [Kind::Day]);
}

#[test]
fn a_page_without_events_says_so() {
    let mut rt = window(host(Kind::Schedule));
    rt.update(|host, _| host.half.browsing_mut().step(1));
    settle(&mut rt);
    assert!(shows(&rt, "Nothing Scheduled"));
    assert!(shows(&rt, "No events until 2 February 2027."), "{:?}", texts(&rt));
}

#[test]
fn each_page_opens_at_its_top() {
    let mut busy = host(Kind::Schedule);
    // A meeting every day of the page, more than the window shows at once.
    let events = (13..=28)
        .map(|day| {
            meeting(
                TEAM,
                &format!("Meeting {day}"),
                &format!("2026-12-{day}T09:00:00Z"),
                &format!("2026-12-{day}T10:00:00Z"),
            )
        })
        .collect();
    busy.store.apply_events(EventPage { calendar: TEAM, events, removed: Vec::new(), listing: None });
    busy.half.browsing_mut().go_to(date(2026, 12, 1));
    let mut rt = window(busy);
    let first = "schedule-day-2026-12-08";
    let top = element(&rt, first).rect[1];
    let list = element(&rt, "schedule-from-2026-12-01").rect;
    let (x, y) = (list[0] + list[2] / 2.0, list[1] + list[3] / 2.0);
    rt.wheel(x, y, -400.0);
    settle(&mut rt);
    assert!(element(&rt, first).rect[1] < top, "scrolled");

    rt.update(|host, _| host.half.browsing_mut().step(1));
    settle(&mut rt);
    rt.update(|host, _| host.half.browsing_mut().step(-1));
    settle(&mut rt);
    assert_eq!(element(&rt, first).rect[1], top);
}

#[test]
fn today_goes_back_to_the_top_of_the_schedule_it_starts() {
    let mut busy = host(Kind::Schedule);
    let away = |day| all_day(TEAM, &format!("Away {day}"), date(2026, 12, day), date(2026, 12, day));
    let events = (10..=30).map(away).collect();
    busy.store.apply_events(EventPage { calendar: TEAM, events, removed: Vec::new(), listing: None });
    let mut rt = window(busy);
    let first = |rt: &rune::Runtime<Host>| element(rt, "schedule-day-2026-12-09").rect[1];
    let top = first(&rt);
    rt.update(|host, tx| tx.scroll_to_y(list_key(host.half.browsing().page()), 400.0));
    settle(&mut rt);
    assert!(first(&rt) < top);
    rt.update(crate::header::go_to_today);
    settle(&mut rt);
    assert_eq!(first(&rt), top);
}

/// A page of ten talks a day, from 10 to 30 December: far more than a window shows.
fn full() -> Host {
    let mut full = host(Kind::Schedule);
    let talk = |(day, hour): (i32, i32)| {
        let at = |minute: i32| format!("2026-12-{day}T{hour:02}:{minute:02}:00Z");
        meeting(TEAM, &format!("Talk {day} at {hour}"), &at(0), &at(30))
    };
    let events = (10..=30).flat_map(|day| (8..18).map(move |hour| (day, hour))).map(talk).collect();
    full.store.apply_events(EventPage { calendar: TEAM, events, removed: Vec::new(), listing: None });
    full
}

#[test]
fn only_the_lines_near_what_shows_are_built() {
    let mut rt = window(full());
    let built = |rt: &rune::Runtime<Host>| {
        let is_line = |key: &str| key.starts_with("schedule-") && key.contains("Talk");
        rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(is_line)).count()
    };
    assert!((1..150).contains(&built(&rt)), "{} of 210", built(&rt));
    rt.update(|host, tx| tx.scroll_to_y(list_key(host.half.browsing().page()), 100_000.0));
    settle(&mut rt);
    assert!(shown(&rt, &listed(&event(TEAM, "Talk 30 at 17"), date(2026, 12, 30))));
    assert!((1..150).contains(&built(&rt)), "{} of 210", built(&rt));
}

#[test]
fn an_event_far_down_comes_into_view_as_its_details_open() {
    let mut rt = window(full());
    let last = event(TEAM, "Talk 30 at 17");
    let line = listed(&last, date(2026, 12, 30));
    assert!(!shown(&rt, &line), "far below what shows");
    rt.update(|host, _| host.half.browsing_mut().open(last.clone()));
    settle(&mut rt);
    let list = element(&rt, "schedule-from-2026-12-09").rect;
    let at = element(&rt, &line).rect;
    assert!(at[1] >= list[1] && at[1] + at[3] <= list[1] + list[3], "{at:?} in {list:?}");
    assert!(shown(&rt, "calendar-details"), "{:?}", texts(&rt));
}

#[test]
fn the_mark_of_an_events_kind_stands_beside_its_title() {
    let birthday = ore_calendar::event::Event {
        kind: ore_calendar::event::Kind::Birthday,
        ..all_day(OWN, "Ploy’s birthday", date(2026, 12, 10), date(2026, 12, 10))
    };
    let mut marked = host(Kind::Schedule);
    marked.store.apply_events(EventPage { calendar: OWN, events: vec![birthday], removed: Vec::new(), listing: None });
    let rt = window(marked);
    let elements = rt.elements();
    let title = elements.iter().find(|e| e.text.as_deref() == Some("Ploy’s birthday")).expect("it is listed").rect;
    let mark = elements.iter().map(|e| e.rect).find(|&[x, y, w, h]| {
        w == 10.0 && h == 10.0 && x < title[0] && x > title[0] - 20.0 && y < title[1] + title[3] && y + h > title[1]
    });
    let [_, y, _, h] = mark.expect("its mark is before its title");
    assert!((y + h / 2.0 - title[1] - title[3] / 2.0).abs() <= 1.0, "{mark:?} {title:?}");
}
