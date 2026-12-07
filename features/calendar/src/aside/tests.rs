use jiff::civil::date;
use ore_calendar::calendar::CalendarId;
use ore_calendar::event::EventId;

use super::*;
use crate::tests::{OWN, TEAM, click, element, host, settle, shown, shows, texts, window};

fn event(calendar: CalendarId, remote: &str) -> EventId {
    EventId { calendar, event: remote.to_owned(), instance: None }
}

fn listing(kind: Kind, day: jiff::civil::Date) -> rune::Runtime<crate::tests::Host> {
    let mut rt = window(host(kind));
    rt.update(|host, _| host.half.browsing_mut().list_day(day));
    settle(&mut rt);
    rt
}

#[test]
fn a_day_listed_beside_the_month_shows_its_events_in_the_order_the_day_runs() {
    let rt = listing(Kind::Month, date(2026, 12, 11));
    assert!(shows(&rt, "Fri 11 Dec"));
    let offsite = element(&rt, &format!("aside-{}", when::event_key(&event(TEAM, "Offsite"))));
    let late = element(&rt, &format!("aside-{}", when::event_key(&event(OWN, "Late call"))));
    assert!(offsite.rect[1] < late.rect[1], "all day first");
    assert!(shows(&rt, "All day") && shows(&rt, "From 23:00"), "{:?}", texts(&rt));
    let month = element(&rt, "month").rect;
    assert!(element(&rt, "aside").rect[0] >= month[0] + month[2] - 1.0, "beside the month, not over it");
}

#[test]
fn a_day_without_events_says_so() {
    let rt = listing(Kind::Month, date(2026, 12, 15));
    assert!(shows(&rt, "No events"));
}

#[test]
fn the_list_closes_and_goes_with_the_page() {
    let mut rt = listing(Kind::Month, date(2026, 12, 15));
    click(&mut rt, "aside-close");
    assert!(!shown(&rt, "aside"));

    rt.update(|host, _| host.half.browsing_mut().list_day(date(2026, 12, 15)));
    settle(&mut rt);
    assert!(shown(&rt, "aside"));
    rt.update(|host, _| host.half.browsing_mut().step(1));
    settle(&mut rt);
    assert!(!shown(&rt, "aside"), "the next month lists nothing beside it");
}

#[test]
fn its_heading_shows_the_day_alone() {
    let mut rt = listing(Kind::Month, date(2026, 12, 15));
    click(&mut rt, "aside-day");
    let browsing = rt.state.half.browsing();
    assert_eq!((browsing.kind(), browsing.anchor()), (Kind::Day, date(2026, 12, 15)));
    assert_eq!(rt.state.kept, [Kind::Day]);
}

#[test]
fn a_press_on_an_event_shows_it_on_its_day_picked() {
    let mut rt = listing(Kind::Month, date(2026, 12, 8));
    let standup = event(OWN, "Standup");
    click(&mut rt, &format!("aside-{}", when::event_key(&standup)));
    let browsing = rt.state.half.browsing();
    assert_eq!((browsing.kind(), browsing.anchor(), browsing.picked()), (Kind::Day, date(2026, 12, 8), Some(&standup)));
    assert_eq!(rt.state.kept, [Kind::Day], "kept, as a view the person chose");
    assert!(!shown(&rt, "aside"));
}
