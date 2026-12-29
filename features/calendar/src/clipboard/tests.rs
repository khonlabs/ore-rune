use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_calendar::event::EventId;
use ore_calendar::store::EventPage;
use ore_calendar::time::{EventTime, Window};
use ore_ui::keys::Press;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::dragging::{self, Event, Grip};
use crate::keys::{Command, command_for, run};
use crate::tests::{HOLIDAYS, Host, OWN, at, click, host, meeting, settle, window};
use crate::{Kind, editor};

fn id(calendar: ore_calendar::calendar::CalendarId, remote: &str) -> EventId {
    EventId { calendar, event: remote.to_owned(), instance: None }
}

/// Does `command`, as its key or the Event menu would.
fn does(rt: &mut Runtime<Host>, command: Command) -> bool {
    let mut done = false;
    rt.update(|host, tx| done = run(host, command, tx));
    settle(rt);
    done
}

fn pick(rt: &mut Runtime<Host>, event: &EventId) {
    rt.update(|host, _| host.half.browsing_mut().pick(Some(event.clone())));
    settle(rt);
}

/// The times of the events titled `title` this month and next.
fn times_of(rt: &Runtime<Host>, title: &str) -> Vec<EventTime> {
    let window = Window::days(date(2026, 12, 1), date(2027, 1, 31), &TimeZone::UTC);
    let found = rt.state.store.occurrences(window, &TimeZone::UTC);
    found.into_iter().filter(|occurrence| occurrence.event.title == title).map(|occurrence| occurrence.time).collect()
}

fn utc(start: &str, end: &str) -> EventTime {
    EventTime::timed(at(start), at(end), Some("UTC"))
}

#[test]
fn paste_with_the_event_picked_adds_a_copy_beside_it_and_picks_that() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    pick(&mut rt, &standup);
    assert!(!does(&mut rt, Command::Paste), "nothing kept yet");
    assert!(does(&mut rt, Command::Copy));
    assert!(does(&mut rt, Command::Paste));
    let tuesday = utc("2026-12-08T09:00:00Z", "2026-12-08T09:15:00Z");
    assert_eq!(times_of(&rt, "Standup"), [tuesday.clone(), tuesday]);
    assert_ne!(rt.state.half.browsing().picked(), Some(&standup), "the copy is picked");
}

#[test]
fn a_copy_with_guests_is_picked_once_it_is_added_and_never_when_let_go() {
    let mut host = host(Kind::Week);
    let guest = ore_calendar::event::Attendee::new("mika@ore.example");
    let planning = meeting(OWN, "Planning", "2026-12-10T09:00:00Z", "2026-12-10T10:00:00Z");
    let planning = ore_calendar::Event { attendees: vec![guest], ..planning };
    let page = EventPage { calendar: OWN, events: vec![planning.clone()], removed: Vec::new(), listing: None };
    host.store.apply_events(page);
    let mut rt = window(host);
    let planning = planning.id();
    pick(&mut rt, &planning);
    does(&mut rt, Command::Copy);
    assert!(does(&mut rt, Command::Paste));
    assert_eq!(rt.state.half.browsing().picked(), Some(&planning), "while it asks about its invitations");
    click(&mut rt, "calendar-asking-cancel");
    assert_eq!(rt.state.half.browsing().picked(), Some(&planning), "as before");
    assert_eq!(times_of(&rt, "Planning").len(), 1);

    does(&mut rt, Command::Paste);
    click(&mut rt, "calendar-asking-dont-send");
    assert_eq!(times_of(&rt, "Planning").len(), 2);
    let picked = rt.state.half.browsing().picked().cloned().expect("the copy is picked");
    assert_ne!(picked, planning);
    assert!(rt.state.store.occurrence(&picked).is_some());
}

#[test]
fn paste_puts_the_event_at_the_spot_last_pressed() {
    let mut rt = window(host(Kind::Week));
    pick(&mut rt, &id(OWN, "Standup"));
    assert!(does(&mut rt, Command::Copy));
    let thursday = date(2026, 12, 10);
    rt.update(|host, _| {
        dragging::act(
            host,
            Event::press(Grip::Empty(Spot::Hour { day: thursday, minute: 13 * 60 + 5 }), Some(thursday)),
        );
        dragging::act(host, Event::Release { clicks: 1 });
        editor::close(host);
    });
    settle(&mut rt);
    assert_eq!(rt.state.half.browsing().picked(), None);
    assert!(does(&mut rt, Command::Paste));
    assert!(times_of(&rt, "Standup").contains(&utc("2026-12-10T13:00:00Z", "2026-12-10T13:15:00Z")));
}

#[test]
fn paste_during_a_search_leaves_the_event_out_of_sight_out_of_it() {
    let mut host = host(Kind::Week);
    host.half.clipboard.pressed(Spot::Day(date(2026, 12, 11)));
    let mut rt = window(host);
    pick(&mut rt, &id(OWN, "Standup"));
    does(&mut rt, Command::Copy);
    rt.update(|host, _| host.half.search_for("nothing"));
    settle(&mut rt);
    does(&mut rt, Command::Paste);
    let friday = utc("2026-12-11T09:00:00Z", "2026-12-11T09:15:00Z");
    assert!(times_of(&rt, "Standup").contains(&friday), "on the day last pressed, not that of the event picked");
}

#[test]
fn cut_deletes_the_event_and_paste_brings_it_back_on_the_day_in_view() {
    let mut rt = window(host(Kind::Week));
    let late = id(OWN, "Late call");
    pick(&mut rt, &late);
    assert!(does(&mut rt, Command::Cut));
    assert!(times_of(&rt, "Late call").is_empty(), "cut");
    assert!(does(&mut rt, Command::Paste));
    // The page is made around today, Wednesday: the call keeps its time of day there.
    assert_eq!(times_of(&rt, "Late call"), [utc("2026-12-09T23:00:00Z", "2026-12-10T01:00:00Z")]);
}

#[test]
fn an_event_that_may_not_be_deleted_is_copied_but_not_cut() {
    let mut rt = window(host(Kind::Month));
    rt.update(|host, _| host.half.browsing_mut().go_to(date(2027, 1, 1)));
    let new_year = id(HOLIDAYS, "New Year’s Day");
    pick(&mut rt, &new_year);
    assert!(!does(&mut rt, Command::Cut));
    assert_eq!(times_of(&rt, "New Year’s Day").len(), 1);
    assert!(does(&mut rt, Command::Copy));
    assert!(does(&mut rt, Command::Paste));
    assert_eq!(times_of(&rt, "New Year’s Day").len(), 2, "a copy on the person's own calendar");
}

#[test]
fn the_keys_stay_the_texts_while_a_field_is_typed_in() {
    let mut rt = window(host(Kind::Week));
    pick(&mut rt, &id(OWN, "Standup"));
    let copy = KeyEvent { key: Key::Command('c'), mods: Mods { cmd: true, ..Mods::default() } };
    let mut command = None;
    rt.update(|host, tx| command = command_for(&host.keymap, Press::new(&copy, None), tx));
    assert_eq!(command, Some(Command::Copy));
    click(&mut rt, "calendar-search");
    rt.update(|host, tx| command = command_for(&host.keymap, Press::new(&copy, None), tx));
    assert_eq!(command, None, "the search field's to copy from");
}
