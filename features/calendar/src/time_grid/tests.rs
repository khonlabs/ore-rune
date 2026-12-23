use jiff::civil::date;
use ore_calendar::calendar::CalendarId;
use ore_calendar::event::{Event, EventId};
use ore_calendar::store::EventPage;

use super::*;
use ore_calendar::time::EventTime;

use crate::tests::{
    Host, OWN, TEAM, all_day, carry, click, element, host, let_go, meeting, settle, shown, shows, texts, time_of,
    window,
};

fn event(calendar: CalendarId, remote: &str) -> EventId {
    EventId { calendar, event: remote.to_owned(), instance: None }
}

#[test]
fn the_week_heads_a_column_for_each_day_and_says_where_the_person_works() {
    let rt = window(host(Kind::Week));
    for day in 7..=13 {
        assert!(shown(&rt, &format!("day-{}", date(2026, 12, day))), "{day}");
    }
    assert!(shows(&rt, "Bangkok HQ"), "Monday at the office");
    assert!(!shows(&rt, "works-2026-12-07"), "not drawn as an event");
    assert_eq!(element(&rt, "day-2026-12-09").label.as_deref(), Some("Wed 9 Dec, today"));
    assert_eq!(element(&rt, "day-2026-12-07").label.as_deref(), Some("Mon 7 Dec, Bangkok HQ"));
}

#[test]
fn where_the_person_works_is_cut_short_in_a_narrow_day_and_stays_in_it() {
    let mut rt = window(host(Kind::Week));
    rt.set_viewport((640.0, 800.0), 1.0);
    settle(&mut rt);
    let [x, _, w, _] = element(&rt, "day-2026-12-07").rect;
    let office = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Bangkok HQ")).expect("Monday's office");
    let [left, _, width, _] = office.rect;
    assert!(left >= x && left + width <= x + w + 0.5, "{:?} within Monday's {:?}", office.rect, [x, w]);
}

#[test]
fn timed_events_sit_in_the_hours_and_all_day_ones_in_the_lane_above() {
    let rt = window(host(Kind::Week));
    let standup = element(&rt, &when::event_key_on(&event(OWN, "Standup"), date(2026, 12, 8)));
    let offsite = element(&rt, &when::event_key_on(&event(TEAM, "Offsite"), date(2026, 12, 10)));
    let lane = element(&rt, "all-day");
    assert!(offsite.rect[1] >= lane.rect[1] && offsite.rect[1] < lane.rect[1] + lane.rect[3], "in the lane");
    let tuesday = element(&rt, "day-2026-12-08").rect;
    assert!(standup.rect[0] >= tuesday[0] && standup.rect[0] < tuesday[0] + tuesday[2], "under Tuesday");
    let said = "Standup, Tue 8 Dec, 09:00 – 09:15, nok@ore.example";
    assert_eq!(standup.label.as_deref(), Some(said), "what the page says by its place and its colour");
    let late = event(OWN, "Late call");
    let (friday, saturday) =
        (when::event_key_on(&late, date(2026, 12, 11)), when::event_key_on(&late, date(2026, 12, 12)));
    assert!(shown(&rt, &friday) && shown(&rt, &saturday), "past midnight, on both days, keyed by each");
}

#[test]
fn a_bar_says_when_it_starts_but_for_whole_days_as_all_day_out_of_office_is_kept() {
    let mut host = host(Kind::Week);
    let away = meeting(OWN, "Away", "2026-12-09T00:00:00Z", "2026-12-10T00:00:00Z");
    let trip = meeting(OWN, "Trip", "2026-12-10T13:00:00Z", "2026-12-12T01:00:00Z");
    host.store.apply_events(EventPage { calendar: OWN, events: vec![away, trip], removed: Vec::new(), listing: None });
    let mut rt = window(host);
    let key = |name: &str, day| when::event_key_on(&event(OWN, name), date(2026, 12, day));
    let starts = |rt: &rune::Runtime<Host>, key: &str| {
        let bar = element(rt, key).path;
        rt.elements()
            .into_iter()
            .filter(|e| e.path.starts_with(&bar))
            .filter_map(|e| e.text)
            .skip(1)
            .collect::<Vec<_>>()
    };
    assert_eq!(starts(&rt, &key("Trip", 10)), ["13:00"]);
    assert_eq!(starts(&rt, &key("Away", 9)), Vec::<String>::new());
    click(&mut rt, &key("Away", 9));
    assert!(shows(&rt, "Wednesday 9 December"), "{:?}", texts(&rt));
}

#[test]
fn where_the_system_asks_for_more_contrast_events_keep_their_strength_and_are_outlined() {
    let mut rt = window(host(Kind::Week));
    let key = when::event_key_on(&event(OWN, "Standup"), date(2026, 12, 8));
    let past = element(&rt, &key);
    let faded = past.fill;
    assert_eq!(past.opacity, 1.0, "Tuesday's standup is over: its colour steps back, not its words");
    assert!(past.border_color.is_none(), "on the calendar, it has its edge but no outline");

    rt.set_system_increased_contrast(true);
    settle(&mut rt);
    let past = element(&rt, &key);
    assert_ne!(past.fill, faded, "fading would cost the contrast asked for");
    assert!(past.border_color.is_some(), "its shape stands out from the grid");
}

#[test]
fn now_runs_across_today_while_today_is_on_the_page() {
    let mut rt = window(host(Kind::Week));
    assert!(shown(&rt, "now"));
    rt.update(|host, _| host.half.browsing_mut().step(1));
    settle(&mut rt);
    assert!(!shown(&rt, "now"));
}

#[test]
fn the_days_are_headed_within_their_columns_however_narrow() {
    let mut rt = window(host(Kind::Week));
    for (width, weekday) in [(1280.0, "Wed"), (720.0, "W"), (600.0, "W")] {
        rt.set_viewport((width, 600.0), 1.0);
        settle(&mut rt);
        let header = element(&rt, "day-2026-12-09");
        let within = format!("{}/", header.path);
        let words: Vec<_> = rt.elements().into_iter().filter(|e| e.path.starts_with(&within)).collect();
        assert!(words.iter().any(|e| e.text.as_deref() == Some(weekday)), "{width}: {words:?}");
        let [left, _, wide, _] = header.rect;
        for [x, _, w, _] in words.iter().map(|e| e.rect) {
            assert!(x >= left - 0.5 && x + w <= left + wide + 0.5, "{width}: {x} {w} past {left} {wide}");
        }
    }
}

#[test]
fn a_press_on_a_day_shows_it_alone_and_keeps_the_view() {
    let mut rt = window(host(Kind::Week));
    click(&mut rt, "day-2026-12-11");
    let browsing = rt.state.half.browsing();
    assert_eq!((browsing.kind(), browsing.anchor()), (Kind::Day, date(2026, 12, 11)));
    assert_eq!(rt.state.kept, [Kind::Day]);
    assert!(shown(&rt, "day-2026-12-11"));
    assert!(!shown(&rt, "day-2026-12-10"));
}

#[test]
fn a_press_on_an_event_picks_it_and_opens_its_details() {
    let mut rt = window(host(Kind::Week));
    let offsite = event(TEAM, "Offsite");
    click(&mut rt, &when::event_key_on(&offsite, date(2026, 12, 10)));
    assert_eq!(rt.state.half.browsing().details(), Some(&offsite));
    let standup = event(OWN, "Standup");
    click(&mut rt, &when::event_key_on(&standup, date(2026, 12, 8)));
    assert_eq!(rt.state.half.browsing().details(), Some(&standup));
    click(&mut rt, "hours-2026-12-10");
    assert_eq!(rt.state.half.browsing().picked(), None, "an empty hour lets go of it");
}

#[test]
fn a_declined_event_is_an_empty_outline_until_it_is_picked() {
    let mut rt = window(host(Kind::Week));
    let id = event(OWN, "Design review");
    let key = when::event_key_on(&id, date(2026, 12, 9));
    let review = element(&rt, &key);
    assert!(review.fill.a == 0.0 && review.border_color.is_some(), "nothing on the page but its outline");

    rt.update(|host: &mut crate::tests::Host, _| host.calendar_half_mut().browsing_mut().pick(Some(id)));
    settle(&mut rt);
    assert_eq!(element(&rt, &key).fill.a, 1.0, "picked, it has its ground");
}

#[test]
fn declined_invitations_show_only_while_the_person_keeps_them() {
    let review = when::event_key_on(&event(OWN, "Design review"), date(2026, 12, 9));
    let rt = window(host(Kind::Week));
    assert!(shown(&rt, &review));
    let mut hiding = host(Kind::Week);
    hiding.choices.declined = false;
    let rt = window(hiding);
    assert!(!shown(&rt, &review));
}

#[test]
fn all_day_lanes_past_three_fold_into_counts_until_opened() {
    let mut crowded = host(Kind::Week);
    let thursday = date(2026, 12, 10);
    let events = (1..=4).map(|n| all_day(TEAM, &format!("Away {n}"), thursday, thursday)).collect();
    crowded.store.apply_events(EventPage { calendar: TEAM, events, removed: Vec::new(), listing: None });
    let mut rt = window(crowded);
    assert!(shown(&rt, "more-2026-12-10"));
    assert!(shows(&rt, "+3"), "two lanes open, the rest counted: {:?}", texts(&rt));
    assert!(!shown(&rt, "more-2026-12-09"), "nothing folded away on Wednesday");

    click(&mut rt, "more-2026-12-10");
    assert!(rt.state.half.all_lanes);
    assert!(!shown(&rt, "more-2026-12-10"));
    click(&mut rt, "all-day-lanes");
    assert!(!rt.state.half.all_lanes, "folded away again");
}

#[test]
fn many_all_day_lanes_opened_scroll_and_leave_the_hours_most_of_the_page() {
    let mut crowded = host(Kind::Week);
    let thursday = date(2026, 12, 10);
    let events = (1..=40).map(|n| all_day(TEAM, &format!("Away {n}"), thursday, thursday)).collect();
    crowded.store.apply_events(EventPage { calendar: TEAM, events, removed: Vec::new(), listing: None });
    crowded.half.all_lanes = true;
    let mut rt = window(crowded);
    let (lane, hours) = (element(&rt, "all-day").rect, element(&rt, "hours").rect);
    assert!(hours[3] > 2.0 * lane[3], "{lane:?} {hours:?}");

    let last = |rt: &rune::Runtime<Host>| {
        let bars =
            (1..=40).map(|n| element(rt, &when::event_key_on(&event(TEAM, &format!("Away {n}")), thursday)).rect);
        bars.fold(0.0, |low: f32, bar| low.max(bar[1] + bar[3]))
    };
    assert!(last(&rt) > lane[1] + lane[3], "the last is further down");
    rt.wheel(lane[0] + 20.0, lane[1] + 20.0, -40.0 * LANE);
    settle(&mut rt);
    assert_eq!(element(&rt, "all-day").rect, lane, "the lane stays where it is, its bars scrolled");
    assert!(last(&rt) <= lane[1] + lane[3], "{} {lane:?}", last(&rt));
}

#[test]
fn a_second_zone_runs_its_own_hours_beside_the_grids() {
    let mut beside = host(Kind::Week);
    beside.choices.second_zone = Some("Asia/Bangkok".to_owned());
    let rt = window(beside);
    assert!(shows(&rt, "+07") && shows(&rt, "UTC"), "each ruler named: {:?}", texts(&rt));

    let mut same = host(Kind::Week);
    same.choices.second_zone = Some("UTC".to_owned());
    let rt = window(same);
    assert!(!shows(&rt, "UTC"), "the grid's own zone needs no second ruler");
}

#[test]
fn a_day_shows_as_many_bars_as_it_has_room_for_beside_a_crowded_one() {
    let mut crowded = host(Kind::Week);
    let [wednesday, thursday] = [date(2026, 12, 9), date(2026, 12, 10)];
    let away = (1..=2).map(|n| all_day(TEAM, &format!("Away {n}"), wednesday, thursday));
    let events = away.chain([all_day(TEAM, "Visit", thursday, thursday)]).collect();
    crowded.store.apply_events(EventPage { calendar: TEAM, events, removed: Vec::new(), listing: None });
    let rt = window(crowded);
    assert!(shows(&rt, "+2"), "two of Thursday's four, the rest counted: {:?}", texts(&rt));
    assert!(!shown(&rt, "more-2026-12-11"));
    let offsite = |day| when::event_key_on(&event(TEAM, "Offsite"), day);
    assert!(!shown(&rt, &offsite(thursday)));
    assert!(shown(&rt, &offsite(date(2026, 12, 11))), "Friday has room for it, on from Thursday");
}

#[test]
fn a_bar_of_the_all_day_lane_moves_across_the_week_and_not_across_a_day_alone() {
    let mut rt = window(host(Kind::Week));
    let offsite = event(TEAM, "Offsite");
    let [x, y, _, h] = element(&rt, &when::event_key_on(&offsite, date(2026, 12, 10))).rect;
    let at_offsite = (x + 12.0, y + h / 2.0);
    let by = [element(&rt, "hours-2026-12-08").rect[2], 0.0];
    carry(&mut rt, at_offsite, by);
    assert!(shown(&rt, "lifted-all-day"));
    let_go(&mut rt, at_offsite, by);
    assert_eq!(time_of(&rt, &offsite), EventTime::AllDay { start: date(2026, 12, 11), end: date(2026, 12, 13) });

    let mut day = host(Kind::Day);
    day.half.browsing_mut().go_to(date(2026, 12, 11));
    let mut rt = window(day);
    let [x, y, w, h] = element(&rt, &when::event_key_on(&offsite, date(2026, 12, 11))).rect;
    let at_offsite = (x + 12.0, y + h / 2.0);
    carry(&mut rt, at_offsite, [w, 0.0]);
    assert!(!shown(&rt, "lifted-all-day"), "a day alone has no other day to move it to");
    let_go(&mut rt, at_offsite, [w, 0.0]);
    assert_eq!(time_of(&rt, &offsite), EventTime::AllDay { start: date(2026, 12, 10), end: date(2026, 12, 12) });
}

#[test]
fn a_drag_across_the_lanes_empty_days_draws_a_new_event_of_whole_days_and_a_press_places_one() {
    let mut rt = window(host(Kind::Week));
    let [x, y, w, h] = element(&rt, "all-day").rect;
    let day = w / 7.0;
    // Low in the lane, under the Offsite bar of Thursday and Friday.
    let tuesday = (x + 1.5 * day, y + h - 2.0);
    let by = [2.0 * day, 0.0];
    carry(&mut rt, tuesday, by);
    assert!(shown(&rt, "lifted-all-day"), "the days drawn so far");
    let_go(&mut rt, tuesday, by);
    let editor = &rt.state.half.editor;
    assert!(editor.is_quick(), "named where it was drawn");
    let drawn = EventTime::AllDay { start: date(2026, 12, 8), end: date(2026, 12, 11) };
    assert_eq!(editor.editor().unwrap().draft().event().time, drawn);

    let mut rt = window(host(Kind::Week));
    rt.pointer_move(tuesday.0, tuesday.1);
    rt.pointer_down(tuesday.0, tuesday.1);
    rt.pointer_up(tuesday.0, tuesday.1);
    settle(&mut rt);
    let editor = &rt.state.half.editor;
    assert_eq!(
        editor.editor().map(|editor| editor.draft().event().time.clone()),
        Some(EventTime::day(date(2026, 12, 8)))
    );
}

#[test]
fn the_lane_shows_to_draw_in_with_no_events_of_whole_days_on_the_page() {
    let mut rt = window(host(Kind::Week));
    rt.update(|host, _| host.half.browsing_mut().step(2));
    settle(&mut rt);
    assert!(shown(&rt, "all-day"), "one empty lane");
}

/// Carries the pointer from `from` to `to`, and lets go there.
fn drag_to(rt: &mut rune::Runtime<crate::tests::Host>, from: (f32, f32), to: (f32, f32)) {
    let by = [to.0 - from.0, to.1 - from.1];
    carry(rt, from, by);
    let_go(rt, from, by);
}

#[test]
fn an_event_carried_from_the_hours_into_the_lane_becomes_one_of_that_whole_day() {
    let mut rt = window(host(Kind::Week));
    let standup = event(OWN, "Standup");
    let tuesday = date(2026, 12, 8);
    let [x, y, w, _] = element(&rt, &when::event_key_on(&standup, tuesday)).rect;
    let from = (x + w / 2.0, y + 3.0);
    let [lane_x, lane_y, lane_w, lane_h] = element(&rt, "all-day").rect;
    let wednesday = (lane_x + 2.5 * lane_w / 7.0, lane_y + lane_h - 2.0);
    carry(&mut rt, from, [wednesday.0 - from.0, wednesday.1 - from.1]);
    assert!(shown(&rt, "lifted-all-day"), "its ghost across Wednesday");
    let_go(&mut rt, from, [wednesday.0 - from.0, wednesday.1 - from.1]);
    assert_eq!(time_of(&rt, &standup), EventTime::day(date(2026, 12, 9)));
}

#[test]
fn an_event_of_whole_days_carried_into_the_hours_takes_an_hour_there() {
    let mut rt = window(host(Kind::Week));
    let offsite = event(TEAM, "Offsite");
    let [x, y, _, h] = element(&rt, &when::event_key_on(&offsite, date(2026, 12, 10))).rect;
    let from = (x + 12.0, y + h / 2.0);
    let tuesday = date(2026, 12, 8);
    let [column_x, column_y, column_w, _] = element(&rt, &format!("hours-{tuesday}")).rect;
    let hour = rt.state.choices.hour_height.points();
    let two_pm = (column_x + column_w / 2.0, column_y + 14.0 * hour + 2.0);
    let by = [two_pm.0 - from.0, two_pm.1 - from.1];
    carry(&mut rt, from, by);
    assert!(shown(&rt, &format!("lifted-{tuesday}")), "its ghost in Tuesday's hours");
    let_go(&mut rt, from, by);
    let two_to_three =
        EventTime::timed("2026-12-08T14:00:00Z".parse().unwrap(), "2026-12-08T15:00:00Z".parse().unwrap(), Some("UTC"));
    assert_eq!(time_of(&rt, &offsite), two_to_three);
}

#[test]
fn in_a_day_alone_a_bar_moves_into_its_hours() {
    let mut day = host(Kind::Day);
    day.half.browsing_mut().go_to(date(2026, 12, 11));
    let mut rt = window(day);
    let offsite = event(TEAM, "Offsite");
    let [x, y, _, h] = element(&rt, &when::event_key_on(&offsite, date(2026, 12, 11))).rect;
    let friday = date(2026, 12, 11);
    let [column_x, column_y, _, _] = element(&rt, &format!("hours-{friday}")).rect;
    let hour = rt.state.choices.hour_height.points();
    drag_to(&mut rt, (x + 12.0, y + h / 2.0), (column_x + 20.0, column_y + 10.0 * hour + 2.0));
    assert!(!time_of(&rt, &offsite).is_all_day());
}

#[test]
fn an_events_words_are_whole_lines_inside_its_block_however_short_it_is() {
    for kind in [Kind::Week, Kind::Day] {
        let rt = window(host(kind));
        let elements = rt.elements();
        let hours = element(&rt, "hours").path;
        let blocks = elements.iter().filter(|e| e.path.starts_with(&hours) && e.role == "button");
        let mut read = 0;
        for block in blocks {
            let [_, top, _, height] = block.rect;
            let inside = format!("{}/", block.path);
            for words in elements.iter().filter(|e| e.path.starts_with(&inside) && e.text.is_some()) {
                let [_, y, _, h] = words.rect;
                assert!(y >= top - 0.5 && y + h <= top + height + 0.5, "{:?} past {:?}", words.text, block.label);
                read += 1;
            }
        }
        assert!(read > 0, "{kind:?} has events in its hours");
    }
}

#[test]
fn a_narrow_block_says_a_whole_time_or_none_and_the_rest_to_a_pointer_resting_on_it() {
    let (planned, wednesday) = (event(OWN, "Planning"), date(2026, 12, 9));
    let mut busy = host(Kind::Week);
    let planning = meeting(OWN, "Planning", "2026-12-09T11:00:00Z", "2026-12-09T13:00:00Z");
    busy.store.apply_events(EventPage { calendar: OWN, events: vec![planning], removed: Vec::new(), listing: None });
    let mut rt = window(busy);
    for (width, time) in [(1280.0, Some("11:00 – 13:00")), (800.0, Some("11:00")), (560.0, None)] {
        rt.set_viewport((width, 700.0), 1.0);
        settle(&mut rt);
        let block = element(&rt, &when::event_key_on(&planned, wednesday));
        let within = format!("{}/", block.path);
        let words = rt.elements().into_iter().filter(|e| e.path.starts_with(&within)).filter_map(|e| e.text);
        assert_eq!(words.skip(1).collect::<Vec<_>>(), time.into_iter().collect::<Vec<_>>(), "in a window {width} wide");
        let help = (width < 1000.0).then_some("Planning\n11:00 – 13:00");
        assert_eq!(block.help.as_deref(), help, "in a window {width} wide");
    }
}

#[test]
fn a_word_longer_than_a_block_is_wide_goes_on_to_its_next_line() {
    let mut long = host(Kind::Week);
    let word = "Donaudampfschifffahrtselektrizitätenhauptbetriebswerkbauunterbeamte";
    let event = Event {
        location: format!("{word}nzimmer"),
        ..meeting(OWN, word, "2026-12-12T12:00:00Z", "2026-12-12T18:00:00Z")
    };
    long.store.apply_events(EventPage { calendar: OWN, events: vec![event], removed: Vec::new(), listing: None });
    let rt = window(long);
    let shown = rt.elements().into_iter().filter(|e| e.text.as_deref().is_some_and(|words| words.starts_with(word)));
    let lines: Vec<f32> = shown.map(|words| words.text_size.expect("laid out")[1] / 14.0).collect();
    assert_eq!(lines, [3.0, 2.0], "its title and its place");
}
