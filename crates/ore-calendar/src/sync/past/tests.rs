use jiff::Timestamp;

use super::Past;
use crate::sync::HORIZON;
use crate::{CalendarId, Window};

const WORK: CalendarId = CalendarId(1);
const HOME: CalendarId = CalendarId(2);

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn window(start: &str, end: &str) -> Window {
    Window::new(at(start), at(end))
}

fn now() -> Timestamp {
    at("2026-12-06T09:00:00Z")
}

#[test]
fn a_window_after_the_horizon_wants_nothing() {
    let december = window("2026-12-01T00:00:00Z", "2027-01-01T00:00:00Z");
    assert_eq!(Past::default().wanted(&[WORK], december, now(), &[]), vec![]);
    let at_the_horizon = Window::new(now() - HORIZON, now());
    assert_eq!(Past::default().wanted(&[WORK], at_the_horizon, now(), &[]), vec![]);
}

#[test]
fn the_stretch_before_the_horizon_is_read_in_whole_months_up_to_it() {
    let page = window("2025-11-10T00:00:00Z", "2025-12-20T00:00:00Z");
    let wanted = Past::default().wanted(&[WORK, HOME], page, now(), &[]);
    let stretch = Window::new(at("2025-11-01T00:00:00Z"), now() - HORIZON);
    assert_eq!(wanted, vec![(WORK, stretch), (HOME, stretch)]);
}

#[test]
fn months_read_or_being_read_arent_asked_again() {
    let mut past = Past::default();
    past.read(WORK, window("2024-01-01T00:00:00Z", "2024-03-01T00:00:00Z"));
    let reading = [(WORK, window("2024-04-01T00:00:00Z", "2024-05-01T00:00:00Z"))];
    let page = window("2023-12-15T00:00:00Z", "2024-06-10T00:00:00Z");

    let wanted = past.wanted(&[WORK, HOME], page, now(), &reading);
    assert_eq!(
        wanted,
        vec![
            (WORK, window("2023-12-01T00:00:00Z", "2024-01-01T00:00:00Z")),
            (WORK, window("2024-03-01T00:00:00Z", "2024-04-01T00:00:00Z")),
            (WORK, window("2024-05-01T00:00:00Z", "2024-07-01T00:00:00Z")),
            (HOME, window("2023-12-01T00:00:00Z", "2024-07-01T00:00:00Z")),
        ],
        "each run of months unread, and every month of a calendar read for none",
    );
}

#[test]
fn stepping_through_a_month_read_asks_nothing_more() {
    let mut past = Past::default();
    let march = window("2024-03-01T00:00:00Z", "2024-04-01T00:00:00Z");
    assert_eq!(
        past.wanted(&[WORK], window("2024-03-09T00:00:00Z", "2024-03-12T00:00:00Z"), now(), &[]),
        vec![(WORK, march)]
    );
    past.read(WORK, march);
    for day in ["2024-03-10", "2024-03-11", "2024-03-30"] {
        let page = window(&format!("{day}T00:00:00Z"), &format!("{day}T23:00:00Z"));
        assert_eq!(past.wanted(&[WORK], page, now(), &[]), vec![], "{day}");
    }
}
