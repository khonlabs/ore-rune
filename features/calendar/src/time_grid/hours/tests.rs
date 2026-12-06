use jiff::civil::date;
use ore_calendar::calendar::CalendarId;
use ore_calendar::time::zone_named;
use rune::Runtime;

use super::*;
use crate::Kind;
use crate::tests::{Host, element, host, window};

/// How far down the hours are scrolled, in hours: how far up their days moved with them.
fn top_hour(rt: &Runtime<Host>) -> f32 {
    element(rt, "day-columns").scrolled[1] / rt.state.choices.hour_height.points()
}

fn slot(start: i32, end: i32) -> GridPlaced {
    let id = EventId { calendar: CalendarId(1), event: "slot".to_owned(), instance: None };
    GridPlaced { id, start, end, column: 0, span: 1, columns: 1 }
}

#[test]
fn the_grid_opens_an_hour_before_now_on_today_and_at_the_working_day_elsewhere() {
    let rt = window(host(Kind::Week));
    assert_eq!(top_hour(&rt), 9.0, "10:30 now");

    let mut later = host(Kind::Week);
    later.half.browsing_mut().step(1);
    let rt = window(later);
    assert_eq!(top_hour(&rt), 8.0, "the working day starts at 08:00");
}

#[test]
fn the_grid_opens_where_the_person_left_it() {
    let left = host(Kind::Week);
    left.half.seen.top_hour.set(Some(4.0));
    let rt = window(left);
    assert_eq!(top_hour(&rt), 4.0, "not an hour before now");
}

#[test]
fn a_second_zone_reads_the_hours_on_its_own_clock_minutes_and_all() {
    let day = date(2026, 12, 9);
    let bangkok = zone_named("Asia/Bangkok").unwrap();
    assert_eq!(there(9, day, &TimeZone::UTC, &bangkok), "16:00");
    let kolkata = zone_named("Asia/Kolkata").unwrap();
    assert_eq!(there(9, day, &TimeZone::UTC, &kolkata), "14:30");
}

#[test]
fn a_short_event_is_drawn_as_tall_as_a_quarter_hour_and_none_runs_past_midnight() {
    let hour = 48.0;
    assert_eq!(height(&slot(540, 600), hour), hour - GAP);
    assert_eq!(height(&slot(540, 545), hour), hour / 4.0 - GAP, "five minutes drawn as fifteen");
    assert_eq!(height(&slot(1435, 1440), hour), hour * 5.0 / 60.0 - GAP, "the day's last five minutes");
}

#[test]
fn overlapping_events_share_the_day_less_the_room_kept_to_press_it() {
    let half = GridPlaced { columns: 2, ..slot(540, 600) };
    let [width, _] = block_size(&half, 48.0, 208.0);
    assert_eq!(width, (208.0 - TRAILING_ROOM) / 2.0 - GAP);
}
