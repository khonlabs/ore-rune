use ore_calendar::CalendarId;
use ore_core::AccountId;

use super::*;

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

/// A calendar the account has `access` to.
fn calendar(access: AccessRole) -> Calendar {
    Calendar { access, ..Calendar::new(CalendarId(1), AccountId(1), "dana@example.com", "Dana") }
}

#[test]
fn a_free_and_busy_calendar_is_read_as_far_ahead_as_back_and_whole_again_in_time() {
    let dana = calendar(AccessRole::FreeBusyReader);
    let (since, until) = (at("2025-12-25T00:00:00Z"), at("2027-12-25T00:00:00Z"));
    let asked = |read: &EventRead, begins, now| asking(&dana, read, begins, at(now));

    let first = asked(&EventRead::Since(since), true, "2026-12-25T00:00:00Z");
    assert_eq!(first, Asking::Until { read: EventRead::Between(Window::new(since, until)), until });

    let next = EventRead::Changes(next_from(until, Some("CPj=".to_owned())));
    let changes = Asking::Until { read: EventRead::Changes("CPj=".to_owned()), until };
    assert_eq!(asked(&next, true, "2027-01-25T00:00:00Z"), changes);
    // Half a year on what lies ahead runs short; pages after the first go on as they began.
    assert_eq!(asked(&next, true, "2027-07-25T00:00:00Z"), Asking::Whole);
    assert_eq!(asked(&next, false, "2027-07-25T00:00:00Z"), changes);
    // Google Calendar gave nothing to read what changes by.
    let tokenless = EventRead::Changes(next_from(until, None));
    assert_eq!(asked(&tokenless, true, "2027-01-25T00:00:00Z"), Asking::Whole);
}

#[test]
fn a_calendar_the_account_sees_more_or_less_of_than_before_is_read_whole_again() {
    let now = at("2026-12-25T00:00:00Z");
    let own = EventRead::Changes("CPj=".to_owned());
    let free_busy = EventRead::Changes(next_from(at("2027-12-25T00:00:00Z"), Some("CPj=".to_owned())));
    let (reader, busy_reader) = (calendar(AccessRole::Reader), calendar(AccessRole::FreeBusyReader));

    assert_eq!(asking(&reader, &own, true, now), Asking::Of(own.clone()));
    assert_eq!(asking(&busy_reader, &own, true, now), Asking::Whole);
    assert_eq!(asking(&reader, &free_busy, true, now), Asking::Whole);
}
