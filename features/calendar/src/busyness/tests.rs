use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_calendar::store::EventPage;

use super::*;
use crate::tests::{TEAM, all_day, meeting, store};

#[test]
fn a_day_counts_the_events_drawn_on_it_and_one_lasting_days_counts_on_each() {
    let utc = TimeZone::UTC;
    let counts = count(&store(), date(2026, 12, 1), date(2026, 12, 31), &utc, true);
    assert_eq!(counts.get(&date(2026, 12, 10)), Some(&1), "the Offsite's first day");
    assert_eq!(counts.get(&date(2026, 12, 9)), Some(&1), "the declined review, while declined ones show");
    let without_declined = count(&store(), date(2026, 12, 1), date(2026, 12, 31), &utc, false);
    assert_eq!(without_declined.get(&date(2026, 12, 9)), None);

    let mut store = store();
    let events = vec![
        all_day(TEAM, "Offsite", date(2026, 12, 10), date(2026, 12, 11)),
        meeting(TEAM, "Plan", "2026-12-10T09:00:00Z", "2026-12-10T09:30:00Z"),
        meeting(TEAM, "Demo", "2026-12-10T11:00:00Z", "2026-12-10T11:30:00Z"),
        all_day(TEAM, "Term", date(2026, 11, 20), date(2027, 1, 10)),
    ];
    store.apply_events(EventPage { calendar: TEAM, events, removed: Vec::new(), listing: None });
    let counts = count(&store, date(2026, 12, 1), date(2026, 12, 31), &utc, true);
    assert_eq!(counts.get(&date(2026, 12, 10)), Some(&4), "the Offsite, two meetings and the term");
    assert_eq!(counts.len(), 31, "the term counts on every day asked for, and none past them");
}

#[test]
fn the_heat_grows_with_the_events_and_a_free_day_has_none() {
    assert_eq!(Heat::of(0), None);
    let heats: Vec<_> = (1..=6).map(|events| Heat::of(events).unwrap()).collect();
    assert_eq!(heats, [Heat::One, Heat::Two, Heat::Few, Heat::Few, Heat::Many, Heat::Many]);
    let alphas = [Heat::One, Heat::Two, Heat::Few, Heat::Many].map(Heat::alpha);
    assert!(alphas.windows(2).all(|pair| pair[0] < pair[1]), "each stronger than the last");
}
