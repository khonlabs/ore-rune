use std::cell::RefCell;

use super::*;
use crate::tests::{TEAM, meeting, store};

#[test]
fn a_part_is_worked_out_once_until_what_it_is_from_changes_or_it_is_far() {
    let mut store = store();
    let kept = Kept::<i32, i32>::default();
    let worked_out = RefCell::new(Vec::new());
    let part = |store: &CalendarStore, zone: &TimeZone, declined: bool, key: i32| {
        *kept.part(Source::new(store, zone, declined), key, || {
            worked_out.borrow_mut().push(key);
            10 * key
        })
    };
    let utc = TimeZone::UTC;
    assert_eq!([1, 2, 1, 2].map(|key| part(&store, &utc, true, key)), [10, 20, 10, 20]);
    assert_eq!(worked_out.take(), [1, 2]);

    kept.keep(|&key| key > 1);
    assert_eq!([1, 2].map(|key| part(&store, &utc, true, key)), [10, 20]);
    assert_eq!(worked_out.take(), [1], "the one let go of alone");

    part(&store, &utc, false, 1);
    part(&store, &TimeZone::fixed(jiff::tz::offset(7)), false, 1);
    let plan = meeting(TEAM, "Plan", "2026-12-10T09:00:00Z", "2026-12-10T09:30:00Z");
    let page =
        ore_calendar::store::EventPage { calendar: TEAM, events: vec![plan], removed: Vec::new(), listing: None };
    store.apply_events(page);
    part(&store, &TimeZone::fixed(jiff::tz::offset(7)), false, 1);
    part(&store, &TimeZone::fixed(jiff::tz::offset(7)), false, 1);
    assert_eq!(worked_out.take(), [1, 1, 1], "as declined ones hide, in another zone, and with another event");
}
