use std::collections::BTreeMap;
use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;

use super::{
    Bar, Chip, Continues, GridItem, MINUTES_PER_DAY, Slot, SpanItem, days_of, grid_items, grid_minutes, is_spanning,
    place_in_grid, place_month_row, span_items,
};
use crate::calendar::CalendarId;
use crate::event::{Event, EventId};
use crate::occurrence::Occurrence;
use crate::time::EventTime;

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn id(name: &str) -> EventId {
    EventId { calendar: CalendarId(1), event: name.to_owned(), instance: None }
}

fn occurrence(name: &str, time: EventTime) -> Occurrence {
    Occurrence::new(Arc::new(Event::new(CalendarId(1), name, time.clone())), time, None)
}

/// An occurrence of event `name`, for a layout to place wherever a test says it is.
fn some(name: &str) -> &'static Occurrence {
    Box::leak(Box::new(occurrence(name, EventTime::day(date(2026, 12, 7)))))
}

fn timed(name: &str, start: &str, end: &str) -> Occurrence {
    occurrence(name, EventTime::timed(at(start), at(end), None))
}

fn item(name: &str, start: i32, end: i32) -> GridItem<'static> {
    GridItem { occurrence: some(name), start, end }
}

/// A bar within the week, over the columns `first` to `last`.
fn span(name: &str, first: usize, last: usize) -> SpanItem<'static> {
    SpanItem { occurrence: some(name), first, last, continues: Continues::default() }
}

/// Each placed item as (name, column, span, columns).
fn columns<'a>(placed: &[(&'a Occurrence, Slot)]) -> Vec<(&'a str, usize, usize, usize)> {
    placed.iter().map(|(occurrence, slot)| (occurrence.remote(), slot.column, slot.span, slot.columns)).collect()
}

#[test]
fn a_days_grid_holds_the_part_of_each_timed_event_on_it_in_minutes_of_its_clock() {
    let utc = TimeZone::UTC;
    let events = [
        timed("review", "2026-12-07T09:00:00Z", "2026-12-07T10:30:00Z"),
        timed("late", "2026-12-06T22:00:00Z", "2026-12-07T01:00:00Z"),
        timed("overnight", "2026-12-07T23:00:00Z", "2026-12-08T02:00:00Z"),
        timed("deadline", "2026-12-07T00:00:00Z", "2026-12-07T00:00:00Z"),
        timed("conference", "2026-12-07T08:00:00Z", "2026-12-08T09:00:00Z"),
        timed("tomorrow", "2026-12-08T00:00:00Z", "2026-12-08T01:00:00Z"),
        occurrence("holiday", EventTime::day(date(2026, 12, 7))),
    ];
    let found = grid_items(&events, date(2026, 12, 7), &utc);
    let minutes: Vec<(&str, i32, i32)> = found.iter().map(|i| (i.occurrence.remote(), i.start, i.end)).collect();
    assert_eq!(
        minutes,
        [("review", 540, 630), ("late", 0, 60), ("overnight", 1_380, MINUTES_PER_DAY), ("deadline", 0, 0)]
    );

    // New York's clocks skip from 02:00 to 03:00 on 8 March 2026: 03:00 stays where 03:00 is.
    let new_york = TimeZone::get("America/New_York").unwrap();
    let after_the_gap = [timed("after", "2026-03-08T07:00:00Z", "2026-03-08T08:00:00Z")];
    let found = grid_items(&after_the_gap, date(2026, 3, 8), &new_york);
    assert_eq!((found[0].start, found[0].end), (180, 240));

    // A time of its own, one being dragged, by the same rules.
    let review = EventTime::timed(at("2026-12-07T09:00:00Z"), at("2026-12-07T10:30:00Z"), None);
    assert_eq!(grid_minutes(&review, date(2026, 12, 7), &utc), Some([540, 630]));
    assert_eq!(grid_minutes(&review, date(2026, 12, 8), &utc), None);
    assert_eq!(grid_minutes(&EventTime::day(date(2026, 12, 7)), date(2026, 12, 7), &utc), None, "a bar");
}

#[test]
fn overlapping_events_sit_side_by_side_and_widen_where_nothing_is_beside_them() {
    let placed = place_in_grid(
        vec![
            item("long", 540, 720),
            item("a", 540, 600),
            item("b", 540, 600),
            item("after", 600, 660),
            item("lunch", 780, 840),
        ],
        15,
    );
    assert_eq!(
        columns(&placed),
        [("long", 0, 1, 3), ("a", 1, 1, 3), ("b", 2, 1, 3), ("after", 1, 2, 3), ("lunch", 0, 1, 1)]
    );
}

#[test]
fn short_events_make_room_for_each_other_as_if_drawn_their_minimum_height() {
    let placed = place_in_grid(vec![item("first", 540, 545), item("second", 550, 555)], 15);
    assert_eq!(columns(&placed), [("first", 0, 1, 2), ("second", 1, 1, 2)]);
    let apart = place_in_grid(vec![item("first", 540, 545), item("second", 555, 560)], 15);
    assert_eq!(columns(&apart), [("first", 0, 1, 1), ("second", 0, 1, 1)]);
}

#[test]
fn events_that_start_too_late_for_their_minimum_height_are_drawn_up_to_midnight() {
    let placed = place_in_grid(vec![item("check", 1_430, 1_440), item("backup", 1_425, 1_430)], 20);
    let minutes: Vec<_> = placed.iter().map(|(of, slot)| (of.remote(), slot.start, slot.end, slot.column)).collect();
    assert_eq!(minutes, [("backup", 1_420, 1_440, 0), ("check", 1_420, 1_440, 1)], "the first to start first");
}

#[test]
fn whole_days_and_events_a_day_long_are_bars_even_on_a_short_day() {
    let utc = TimeZone::UTC;
    let new_york = TimeZone::get("America/New_York").unwrap();
    assert!(is_spanning(&EventTime::day(date(2026, 12, 7)), &utc));
    assert!(is_spanning(&EventTime::timed(at("2026-12-07T09:00:00Z"), at("2026-12-08T09:00:00Z"), None), &utc));
    assert!(!is_spanning(&EventTime::timed(at("2026-12-07T09:00:00Z"), at("2026-12-08T08:00:00Z"), None), &utc));
    // Midnight to midnight on 8 March 2026 in New York is 23 hours.
    let short_day = EventTime::timed(at("2026-03-08T05:00:00Z"), at("2026-03-09T04:00:00Z"), None);
    assert!(is_spanning(&short_day, &new_york));
    assert!(!is_spanning(&short_day, &utc));
    // 1 November 2026 in New York is 25 hours: 00:00 to 23:00 is 24 hours, within the day.
    let long_day = EventTime::timed(at("2026-11-01T04:00:00Z"), at("2026-11-02T05:00:00Z"), None);
    assert!(is_spanning(&long_day, &new_york));
    let most_of_it = EventTime::timed(at("2026-11-01T04:00:00Z"), at("2026-11-02T04:00:00Z"), None);
    assert!(!is_spanning(&most_of_it, &new_york));
    assert_eq!(grid_minutes(&most_of_it, date(2026, 11, 1), &new_york), Some([0, 23 * 60]));
}

#[test]
fn an_event_ending_at_midnight_doesnt_touch_the_next_day() {
    let utc = TimeZone::UTC;
    let to_midnight = EventTime::timed(at("2026-12-07T09:00:00Z"), at("2026-12-09T00:00:00Z"), None);
    assert_eq!(days_of(&to_midnight, &utc), (date(2026, 12, 7), date(2026, 12, 8)));
    let trip = EventTime::AllDay { start: date(2026, 12, 7), end: date(2026, 12, 10) };
    assert_eq!(days_of(&trip, &utc), (date(2026, 12, 7), date(2026, 12, 9)));
    let moment = EventTime::timed(at("2026-12-07T09:00:00Z"), at("2026-12-07T09:00:00Z"), None);
    assert_eq!(days_of(&moment, &utc), (date(2026, 12, 7), date(2026, 12, 7)));
}

#[test]
fn bars_are_cut_to_the_days_shown_and_longer_ones_settle_on_top() {
    let workweek: Vec<Date> = (7..=11).map(|day| date(2026, 12, day)).collect();
    let events = [
        occurrence("weekend trip", EventTime::AllDay { start: date(2026, 12, 4), end: date(2026, 12, 8) }),
        occurrence("saturday", EventTime::day(date(2026, 12, 12))),
        occurrence("course", EventTime::AllDay { start: date(2026, 12, 8), end: date(2026, 12, 11) }),
        occurrence("holiday", EventTime::day(date(2026, 12, 8))),
        timed("meeting", "2026-12-08T09:00:00Z", "2026-12-08T10:00:00Z"),
    ];
    let bars = span_items(&events, &workweek, &TimeZone::UTC);
    let spans: Vec<(&str, usize, usize)> = bars.iter().map(|b| (b.occurrence.remote(), b.first, b.last)).collect();
    assert_eq!(spans, [("weekend trip", 0, 0), ("course", 1, 3), ("holiday", 1, 1)]);
    assert!(bars[0].continues.before && !bars[0].continues.after, "from the weekend before");
    assert!(!bars[1].continues.before && !bars[1].continues.after);
    let placed = place_month_row(bars, &vec![Vec::new(); 5], 2);
    let rows: Vec<(&str, usize)> = placed.bars.iter().map(|bar| (bar.occurrence.remote(), bar.row)).collect();
    assert_eq!(rows, [("weekend trip", 0), ("course", 0), ("holiday", 1)]);
}

#[test]
fn a_crowded_day_of_a_month_week_counts_what_it_leaves_out_and_cuts_bars_through_it() {
    let mut singles: Vec<Vec<&Occurrence>> = vec![Vec::new(); 7];
    singles[1] = vec![some("lunch"), some("dentist")];
    singles[3] = vec![some("call")];
    let trip = SpanItem { continues: Continues { before: true, after: false }, ..span("trip", 0, 4) };
    let row = place_month_row(vec![trip, span("course", 2, 3)], &singles, 2);

    // Tuesday holds the trip, lunch and the dentist: a row too many, so "N more" takes its last.
    assert_eq!(row.more_row, 1);
    assert_eq!(row.hidden.get(&1), Some(&2), "lunch and the dentist go");
    assert_eq!(row.hidden.get(&3), Some(&2), "Thursday's course and call go");
    assert_eq!(row.hidden.get(&2), None, "Wednesday's trip and course fit");
    assert!(row.chips.is_empty());
    assert_eq!(
        row.bars,
        [
            Bar {
                occurrence: some("trip"),
                first: 0,
                last: 4,
                row: 0,
                continues: Continues { before: true, after: false }
            },
            Bar {
                occurrence: some("course"),
                first: 2,
                last: 2,
                row: 1,
                continues: Continues { before: false, after: true }
            },
        ]
    );

    let roomy = place_month_row(vec![span("trip", 0, 4)], &singles, 4);
    assert!(roomy.hidden.is_empty());
    assert_eq!(
        roomy.chips,
        [
            Chip { occurrence: some("lunch"), column: 1, row: 1 },
            Chip { occurrence: some("dentist"), column: 1, row: 2 },
            Chip { occurrence: some("call"), column: 3, row: 1 },
        ]
    );
}

#[test]
fn a_bar_a_crowded_day_leaves_out_carries_on_where_there_is_room_for_it() {
    let spans = vec![span("a", 0, 1), span("b", 0, 1), span("c", 0, 1), span("trip", 1, 3)];
    let row = place_month_row(spans, &vec![Vec::new(); 5], 3);
    assert_eq!(row.hidden, BTreeMap::from([(1, 2)]), "a day of three shows all three, one of four two of them");
    let trip: Vec<&Bar> = row.bars.iter().filter(|bar| bar.occurrence == some("trip")).collect();
    let on = Bar {
        occurrence: some("trip"),
        first: 2,
        last: 3,
        row: 0,
        continues: Continues { before: true, after: false },
    };
    assert_eq!(trip, [&on], "on from the day after the crowded one");
}

#[test]
fn an_event_carried_into_a_month_week_takes_the_first_row_free_on_its_days() {
    let mut singles: Vec<Vec<&Occurrence>> = vec![Vec::new(); 7];
    singles[1] = vec![some("lunch"), some("dentist")];
    singles[3] = vec![some("call")];
    let row = place_month_row(vec![span("trip", 0, 2)], &singles, 4);

    assert_eq!(row.free_row(4, 4, 4, &id("moved")), Some(0), "Friday is empty");
    assert_eq!(row.free_row(3, 3, 4, &id("moved")), Some(1), "under the call");
    assert_eq!(row.free_row(1, 3, 4, &id("moved")), Some(3), "a bar needs the row free on all its days");
    assert_eq!(row.free_row(1, 1, 4, &id("dentist")), Some(2), "the dentist moved leaves its own row free");
    assert_eq!(row.free_row(1, 1, 3, &id("moved")), None, "Tuesday has no row left");

    let crowded = place_month_row(vec![span("trip", 0, 2)], &singles, 2);
    assert_eq!(crowded.free_row(1, 1, 2, &id("moved")), None, "the trip and \"N more\" take Tuesday's two rows");
    assert_eq!(crowded.free_row(4, 4, 2, &id("moved")), Some(0));
}

#[test]
fn an_event_as_a_day_without_a_midnight_begins_sits_at_its_own_hour() {
    // Santiago's clocks go from midnight to 01:00 as 6 September 2026 begins.
    let santiago = TimeZone::get("America/Santiago").unwrap();
    let first_thing = EventTime::timed(at("2026-09-06T04:00:00Z"), at("2026-09-06T05:00:00Z"), None);
    assert_eq!(grid_minutes(&first_thing, date(2026, 9, 6), &santiago), Some([60, 120]));
    let through_it = EventTime::timed(at("2026-09-06T03:00:00Z"), at("2026-09-06T05:00:00Z"), None);
    assert_eq!(grid_minutes(&through_it, date(2026, 9, 6), &santiago), Some([0, 120]));
}
