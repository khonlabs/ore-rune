use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};

use jiff::tz::TimeZone;
use ore_calendar::calendar::Palette;
use ore_calendar::event::Event;
use ore_calendar::store::EventPage;
use ore_ui::{Contrast, PaneStyle};

use super::*;
use crate::tests::{Host, OWN, account, at, host, meeting};
use crate::{CalendarChoice, Kind};

/// What the week draws its events by on the day at `place`, as a memo keeps it.
fn drawn_by(host: &Host, place: usize) -> u64 {
    let scheme = host.theme.scheme(host.dark, Contrast::Standard, PaneStyle::Separate);
    let drawn = host.half.drawn(&host.store, host.choices.declined);
    BuildHasherDefault::<DefaultHasher>::new().hash_one(Pen::new(host, scheme).draws(drawn.of_day(place)))
}

/// Which of the week's days have to be drawn again once `change` is made to `host`.
fn drawn_again(host: &mut Host, change: impl FnOnce(&mut Host)) -> Vec<usize> {
    let before: Vec<u64> = (0..7).map(|place| drawn_by(host, place)).collect();
    change(host);
    (0..7).filter(|&place| drawn_by(host, place) != before[place]).collect()
}

const TUESDAY: usize = 1;
const WEDNESDAY: usize = 2;
const FRIDAY: usize = 4;
const SATURDAY: usize = 5;

#[test]
fn an_event_picked_has_its_own_days_drawn_again_alone() {
    let mut host = host(Kind::Week);
    let pick = |remote: &str| Some(EventId { calendar: OWN, event: remote.into(), instance: None });
    assert_eq!(drawn_again(&mut host, |host| host.half.browsing_mut().pick(pick("Standup"))), [TUESDAY]);
    let again = drawn_again(&mut host, |host| host.half.browsing_mut().pick(pick("Late call")));
    assert_eq!(again, [TUESDAY, FRIDAY, SATURDAY], "the one let go of, and both days of the one past midnight");
}

#[test]
fn a_minute_has_only_the_days_where_an_event_ends_drawn_again() {
    let mut host = host(Kind::Week);
    let mut pass = |to: &str| drawn_again(&mut host, |host| _ = host.half.keep_time(at(to), TimeZone::UTC));
    assert_eq!(pass("2026-12-09T10:31:00Z"), [0; 0]);
    assert_eq!(pass("2026-12-12T00:59:00Z"), [2, 3, FRIDAY], "the review and the offsite are over");
    assert_eq!(pass("2026-12-12T01:00:00Z"), [FRIDAY, SATURDAY], "and the late call");
}

#[test]
fn an_event_changed_has_its_own_days_drawn_again_alone() {
    let mut host = host(Kind::Week);
    let renamed = meeting(OWN, "Standup", "2026-12-08T09:00:00Z", "2026-12-08T09:15:00Z");
    let renamed = Event { title: "Short standup".to_owned(), ..renamed };
    let page = EventPage { calendar: OWN, events: vec![renamed], removed: Vec::new(), listing: None };
    assert_eq!(drawn_again(&mut host, |host| host.store.apply_events(page)), [TUESDAY]);
    let hidden = drawn_again(&mut host, |host| host.make_calendar_choice(CalendarChoice::Declined(false)));
    assert_eq!(hidden, [WEDNESDAY], "the review declined");
}

#[test]
fn a_change_to_the_calendars_or_to_how_the_window_looks_has_every_day_drawn_again() {
    let mut host = host(Kind::Week);
    assert_eq!(drawn_again(&mut host, |host| host.dark = true).len(), 7);
    let palette = Palette::default();
    assert_eq!(drawn_again(&mut host, |host| host.store.set_palette(account().id, palette)).len(), 7);
}
