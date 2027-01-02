use jiff::civil::date;
use ore_calendar::calendar::CalendarId;
use ore_calendar::event::{Conference, EntryKind, EntryPoint, Event, EventId};
use ore_calendar::store::EventPage;

use super::*;
use crate::tests::{Host, OWN, TEAM, all_day, at, click, element, host, meeting, settle, shown, shows, texts, window};

fn event(calendar: CalendarId, remote: &str) -> EventId {
    EventId { calendar, event: remote.into(), instance: None }
}

fn listed(id: &EventId, day: Date) -> String {
    format!("schedule-{}", when::event_key_on(id, day))
}

/// A Google Meet call with a page to join it on.
fn call() -> Conference {
    let video = EntryPoint {
        kind: EntryKind::Video,
        uri: "https://meet.google.com/abc-defg-hij".to_owned(),
        label: None,
        code: None,
    };
    Conference { entry_points: vec![video], ..Conference::new_google_meet("call") }
}

/// The schedule from today, with `events` besides the host's own.
fn with(events: Vec<Event>) -> Host {
    let mut with = host(Kind::Schedule);
    with.store.apply_events(EventPage { calendar: TEAM, events, removed: Vec::new(), listing: None });
    with
}

#[test]
fn the_days_with_events_are_listed_in_order_under_their_months() {
    let rt = window(host(Kind::Schedule));
    let lines = [
        "schedule-month-2026-12-01",
        "schedule-day-2026-12-09",
        "schedule-day-2026-12-10",
        "schedule-day-2026-12-11",
        "schedule-day-2026-12-12",
        "schedule-month-2027-01-01",
        "schedule-day-2027-01-01",
        "schedule-foot",
    ];
    let tops: Vec<f32> = lines.iter().map(|line| element(&rt, line).rect[1]).collect();
    assert!(tops.is_sorted_by(|above, below| above < below), "{tops:?}");
    assert!(!shown(&rt, "schedule-day-2026-12-13"));
    for words in ["January 2027", "10", "Thu", "1", "Fri"] {
        assert!(shows(&rt, words), "{words}: {:?}", texts(&rt));
    }
}

#[test]
fn a_day_stands_beside_its_events_and_stays_beside_them_as_they_scroll_by() {
    let mut rt = window(full());
    let heading = "schedule-day-2026-12-10-heading";
    let first = listed(&event(TEAM, "Offsite"), date(2026, 12, 10));
    let middle = |[_, top, _, height]: [f32; 4]| top + height / 2.0;
    let (day, talk) = (element(&rt, heading).rect, element(&rt, &first).rect);
    assert!((middle(day) - middle(talk)).abs() <= 0.5, "on the first event's line: {day:?} {talk:?}");
    assert!(day[0] + day[2] <= talk[0], "beside it: {day:?} {talk:?}");

    // To the middle of the day's events.
    let list = list_key(rt.state.half.browsing().page());
    let day_top = element(&rt, &day_key(date(2026, 12, 10))).rect[1] - element(&rt, &list).rect[1];
    rt.update(|_, tx| tx.scroll_to_y(list.clone(), day_top + 160.0));
    settle(&mut rt);
    let (month, day) = (element(&rt, "schedule-month-2026-12-01").rect, element(&rt, heading).rect);
    assert_eq!(month[1], element(&rt, &list).rect[1], "the month stays at the top");
    assert!(day[1] >= month[1] + month[3] && day[1] < month[1] + month[3] + 20.0, "under it: {day:?} {month:?}");
}

#[test]
fn a_day_is_as_tall_as_it_is_said_to_be() {
    let talk = Event {
        location: "Hall".to_owned(),
        conference: Some(Box::new(call())),
        ..meeting(TEAM, "Talk", "2026-12-09T09:00:00Z", "2026-12-09T09:30:00Z")
    };
    let rt = window(with(vec![talk, meeting(TEAM, "Later", "2026-12-09T18:00:00Z", "2026-12-09T18:30:00Z")]));
    let k = &rt.state.theme.scheme(false, ore_ui::Contrast::Standard, ore_ui::PaneStyle::Separate).kit;
    let half = &rt.state.half;
    let drawn = half.drawn(&rt.state.store, true);
    for (place, &day) in half.browsing().page().days().iter().enumerate() {
        let events: Vec<Occurrence> = drawn.of_day(place).cloned().collect();
        if events.is_empty() {
            continue;
        }
        let started = (day == half.browsing().today()).then(|| started(&events, half.now(), half.zone())).flatten();
        let said = Day { date: day, events, started }.height(k);
        assert_eq!(element(&rt, &day_key(day)).rect[3], said, "{day}");
    }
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
fn today_is_listed_whether_it_has_events_or_not() {
    let mut rt = window(host(Kind::Schedule));
    let heading = "schedule-day-2026-12-09-heading";
    assert_eq!(element(&rt, heading).label.as_deref(), Some("Wed 9 Dec, today"));
    assert!(shows(&rt, "Declined") && !shows(&rt, "No events"), "{:?}", texts(&rt));
    rt.update(|host, _| host.choices.declined = false);
    settle(&mut rt);
    assert!(shown(&rt, heading) && shows(&rt, "No events"), "today's only event is declined, and hidden");
}

#[test]
fn a_line_across_today_tells_what_has_started_from_what_is_to_come() {
    // It is 10:30.
    let talk = |hour: i32| {
        let at = |minute: i32| format!("2026-12-09T{hour:02}:{minute:02}:00Z");
        meeting(TEAM, &format!("Talk at {hour}"), &at(0), &at(45))
    };
    let mut rt = window(with(vec![talk(9), talk(10), talk(11)]));
    let top =
        |rt: &rune::Runtime<Host>, name: &str| element(rt, &listed(&event(TEAM, name), date(2026, 12, 9))).rect[1];
    let now = element(&rt, "now").rect[1];
    assert!(top(&rt, "Talk at 10") < now && now < top(&rt, "Talk at 11"), "after the talk under way");
    rt.update(|host, _| {
        host.half.keep_time(at("2026-12-09T11:00:00Z"), TimeZone::UTC);
    });
    settle(&mut rt);
    assert!(top(&rt, "Talk at 11") < element(&rt, "now").rect[1], "it goes on as the day does");
}

#[test]
fn no_line_stands_among_events_that_take_the_whole_day() {
    let mut whole = with(vec![all_day(TEAM, "Away", date(2026, 12, 9), date(2026, 12, 9))]);
    whole.choices.declined = false;
    let rt = window(whole);
    assert!(shows(&rt, "Away") && !shown(&rt, "now"));
}

#[test]
fn an_event_over_whole_days_says_which_of_them_each_is() {
    let rt = window(host(Kind::Schedule));
    assert!(shows(&rt, "Day 1 of 2") && shows(&rt, "Day 2 of 2"), "{:?}", texts(&rt));
}

#[test]
fn a_secondary_press_opens_an_events_menu() {
    let mut rt = window(host(Kind::Schedule));
    let late = event(OWN, "Late call");
    let (x, y) = rt.find(&listed(&late, date(2026, 12, 11))).expect("it is listed");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.half.browsing().picked(), Some(&late));
    assert!(shown(&rt, "calendar-event-menu-edit"));
}

#[test]
fn an_events_call_is_joined_from_its_line_without_opening_it() {
    let meeting = meeting(TEAM, "Call", "2026-12-09T18:00:00Z", "2026-12-09T18:30:00Z");
    let mut rt = window(with(vec![Event { conference: Some(Box::new(call())), ..meeting }]));
    click(&mut rt, "join");
    assert_eq!(rt.state.opened, Vec::from_iter(call().video_link()));
    assert_eq!(rt.state.half.browsing().picked(), None);
}

#[test]
fn the_foot_goes_on_to_the_next_page() {
    let mut rt = window(host(Kind::Schedule));
    click(&mut rt, "schedule-next");
    assert_eq!(rt.state.half.browsing().page().first(), date(2027, 1, 6));
    assert!(shown(&rt, "schedule-empty"));
    click(&mut rt, "schedule-next");
    assert_eq!(rt.state.half.browsing().page().first(), date(2027, 2, 3), "a page without events goes on too");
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
fn an_events_details_lie_beside_the_days_where_the_page_has_room_for_them() {
    let mut rt = window(host(Kind::Schedule));
    let line = listed(&event(OWN, "Late call"), date(2026, 12, 11));
    click(&mut rt, &line);
    let (event, details) = (element(&rt, &line).rect, element(&rt, "calendar-details").rect);
    assert!(details[1] >= event[1] + event[3], "under it: {details:?} {event:?}");

    rt.set_viewport((1600.0, 800.0), 1.0);
    settle(&mut rt);
    let (event, details) = (element(&rt, &line).rect, element(&rt, "calendar-details").rect);
    assert!(details[0] >= event[0] + event[2], "beside it: {details:?} {event:?}");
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
