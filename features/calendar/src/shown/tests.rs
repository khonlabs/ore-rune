use jiff::civil::date;
use ore_calendar::event::EventId;

use super::*;
use crate::tests::OWN;
use crate::{CustomDays, Kind, Weeks};
use jiff::civil::Weekday;

fn event(remote: &str) -> EventId {
    EventId { calendar: OWN, event: remote.to_owned(), instance: None }
}

fn week_of(day: i8) -> Page {
    Page::new(Kind::Week, date(2026, 12, day), Weeks { first: Weekday::Monday, weekends: true, days: CustomDays::Four })
}

#[test]
fn an_event_is_where_the_page_drew_it_first() {
    let (mut shown, page) = (Shown::default(), week_of(8));
    shown.redraw(Some(&page));
    shown.note(&event("trip"), "event-trip-on-2026-12-07", Hang::Under);
    shown.note(&event("trip"), "event-trip-on-2026-12-14", Hang::Beside);
    let first = Place { key: "event-trip-on-2026-12-07".to_owned(), hang: Hang::Under };
    assert_eq!(shown.place(&page, &event("trip")), Some(&first));
    assert_eq!(shown.place(&page, &event("call")), None, "not drawn");
}

#[test]
fn what_was_drawn_holds_for_the_page_drawn_until_it_is_drawn_again() {
    let (mut shown, page) = (Shown::default(), week_of(8));
    shown.redraw(Some(&page));
    shown.note(&event("trip"), "event-trip", Hang::Under);
    assert_eq!(shown.place(&week_of(15), &event("trip")), None, "another page, not drawn yet");
    shown.redraw(Some(&page));
    assert_eq!(shown.place(&page, &event("trip")), None, "drawn again without it");
    shown.note(&event("trip"), "event-trip", Hang::Under);
    shown.redraw(None);
    assert_eq!(shown.place(&page, &event("trip")), None, "a search's finds in its place");
}
