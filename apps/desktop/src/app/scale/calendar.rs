//! What Ore takes with a full calendar: years of meetings and the series people keep, on each of its
//! pages.

use jiff::SignedDuration;
use ore_calendar::store::EventPage;
use ore_calendar::{CalendarId, Event, EventTime, Recurrence, Series};
use ore_feature_calendar::Kind;
use ore_feature_calendar::keys::{self, Command};
use ore_ui::format;

use super::{once, times};
use crate::app::calendar::Half;
use crate::app::sync::demo;
use crate::testing::{press_tab, settle, type_text, window};

/// How many events stand by themselves: about seven a day for the year behind and the one ahead.
const EVENTS: i64 = 5_000;

/// How many series go on, every day of the week or on some.
const SERIES: i64 = 30;

const ZONE: &str = "Asia/Bangkok";

#[test]
#[ignore = "it measures, and checks nothing"]
fn scale_of_a_calendar() {
    let mut app = crate::testing::demo();
    app.add_demo_account();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let own = rt.state.calendars.calendar_named(demo::ACCOUNT, &demo::account().email).unwrap().id;
    let page = EventPage { calendar: own, events: busy(own), removed: Vec::new(), listing: None };
    once("take in the events", || rt.state.calendars.apply_events(page));

    let rt = &mut rt;
    once("open the calendar", || press_tab(rt, &woken, Half::Calendar.title()));
    for kind in [Kind::Week, Kind::Month, Kind::Year, Kind::Schedule] {
        rt.update(|app, _| _ = app.calendar.half.browsing_mut().show(kind));
        settle(rt, &woken);
        println!("{kind:?}: {} elements", rt.stats.layout_total_nodes);
        times(rt, &format!("the next {kind:?}"), |rt, _| {
            rt.update(|app, tx| _ = keys::run(app, Command::Next, tx));
            rt.frame(1.0 / 60.0);
        });
        times(rt, "scroll it half a second", |rt, nth| {
            let by = if nth % 2 == 0 { -20.0 } else { 20.0 };
            for _ in 0..30 {
                rt.wheel(700.0, 450.0, by);
                rt.frame(1.0 / 60.0);
            }
        });
        times(rt, "point at it", |rt, nth| {
            rt.pointer_move(500.0 + nth as f32 * 9.0, 300.0 + nth as f32 * 11.0);
            rt.frame(1.0 / 60.0);
        });
        times(rt, "a poll", |rt, _| {
            rt.update(|app, tx| _ = app.poll(0.0, tx));
        });
        times(rt, "a minute goes by", |rt, nth| {
            rt.update(|app, _| {
                let half = &mut app.calendar.half;
                half.keep_time(format::now() + SignedDuration::from_mins(nth as i64 + 1), format::zone());
            });
            rt.frame(1.0 / 60.0);
        });
        times(rt, "pick the next event", |rt, _| {
            rt.update(|app, tx| _ = keys::run(app, Command::NextEvent, tx));
            rt.frame(1.0 / 60.0);
        });
        rt.update(|app, _| app.calendar.half.browsing_mut().pick(None));
        times(rt, "an event changes", |rt, nth| {
            let event = Event { title: format!("Moved {nth}"), ..meeting(own, EVENTS / 2 + nth as i64) };
            let page = EventPage { calendar: own, events: vec![event], removed: Vec::new(), listing: None };
            rt.update(|app, _| app.calendars.apply_events(page));
            rt.frame(1.0 / 60.0);
        });
    }
    rt.update(|app, _| app.calendar.half.focus_search());
    settle(rt, &woken);
    let typed: Vec<char> = "meeting standup 12".chars().collect();
    times(rt, "type a letter and find it", |rt, nth| {
        type_text(rt, &typed[nth % typed.len()].to_string());
        settle(rt, &woken);
    });
}

/// The events of a busy person's calendar around today.
fn busy(calendar: CalendarId) -> Vec<Event> {
    let single = (0..EVENTS).map(|nth| meeting(calendar, nth));
    let series = (0..SERIES).map(|nth| {
        let rule = if nth % 3 == 0 { "RRULE:FREQ=DAILY" } else { "RRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR" };
        Event {
            title: format!("Standup {nth}"),
            series: Series::Recurring(Recurrence { lines: vec![rule.to_owned()] }),
            ..Event::new(calendar, format!("standup-{nth}"), at(nth * 97 - 700 * 24 * 60, 30))
        }
    });
    single.chain(series).collect()
}

/// The `nth` of the events that stand by themselves, the one in the middle now.
fn meeting(calendar: CalendarId, nth: i64) -> Event {
    Event {
        title: format!("Meeting {nth}"),
        ..Event::new(calendar, format!("meeting-{nth}"), at((nth - EVENTS / 2) * 210, 45))
    }
}

/// `minutes` from now, for so `long`.
fn at(minutes: i64, long: i64) -> EventTime {
    let start = format::now() + SignedDuration::from_mins(minutes);
    EventTime::timed(start, start + SignedDuration::from_mins(long), Some(ZONE))
}
