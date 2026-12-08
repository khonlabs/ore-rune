use super::*;

fn at(s: &str) -> Timestamp {
    s.parse().unwrap()
}

#[test]
fn rows_show_the_time_today_yesterday_the_weekday_then_the_day_and_the_year_before_that() {
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    // Saturday 5 December 2026, noon in Bangkok.
    let now = at("2026-12-05T05:00:00Z");
    assert_eq!(short_date_in(at("2026-12-05T02:41:00Z"), now, &bangkok), "09:41");
    // 23:30 UTC on the 4th is already the 5th in Bangkok.
    assert_eq!(short_date_in(at("2026-12-04T23:30:00Z"), now, &bangkok), "06:30");
    assert_eq!(short_date_in(at("2026-12-04T02:00:00Z"), now, &bangkok), "Yesterday");
    assert_eq!(short_date_in(at("2026-12-03T02:00:00Z"), now, &bangkok), "Thu");
    assert_eq!(short_date_in(at("2026-11-29T02:00:00Z"), now, &bangkok), "Sun");
    assert_eq!(short_date_in(at("2026-11-28T02:00:00Z"), now, &bangkok), "28 Nov", "a week ago is a date");
    assert_eq!(short_date_in(at("2025-12-03T02:00:00Z"), now, &bangkok), "3 Dec 2025");
}

#[test]
fn days_are_counted_on_the_calendar_not_in_spans_of_a_day() {
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    // A minute past midnight: 23:59 a few minutes before was yesterday.
    let now = at("2026-12-04T17:01:00Z");
    assert_eq!(short_date_in(at("2026-12-04T16:59:00Z"), now, &bangkok), "Yesterday");
    // Last Saturday at 13:00 is a week back on the calendar at noon, though not quite by the hour.
    let now = at("2026-12-05T05:00:00Z");
    assert_eq!(short_date_in(at("2026-11-28T06:00:00Z"), now, &bangkok), "28 Nov");
}

#[test]
fn a_chats_days_read_today_yesterday_then_their_date() {
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    // Saturday 5 December 2026, a minute past midnight in Bangkok.
    let now = at("2026-12-04T17:01:00Z");
    let day = |s: &str| s.parse::<Date>().unwrap();
    assert_eq!(day_in(day("2026-12-05"), now, &bangkok), "Today");
    assert_eq!(day_in(day("2026-12-04"), now, &bangkok), "Yesterday");
    assert_eq!(day_in(day("2026-12-03"), now, &bangkok), "3 Dec");
    assert_eq!(day_in(day("2025-12-03"), now, &bangkok), "3 Dec 2025");
    assert_eq!(day_in(day("2026-12-07"), now, &bangkok), "7 Dec", "still to come");
}

#[test]
fn a_time_still_to_come_shows_its_date() {
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    let now = at("2026-12-05T05:00:00Z");
    assert_eq!(short_date_in(at("2026-12-07T05:00:00Z"), now, &bangkok), "7 Dec");
}

#[test]
fn a_day_ends_at_the_next_midnight_where_the_person_is() {
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    assert_eq!(day_end_in(at("2026-12-05T05:00:00Z"), &bangkok), at("2026-12-05T17:00:00Z"));
    assert_eq!(day_end_in(at("2026-12-05T16:59:59Z"), &bangkok), at("2026-12-05T17:00:00Z"));
    assert_eq!(day_end_in(at("2026-12-05T17:00:00Z"), &bangkok), at("2026-12-06T17:00:00Z"));
    // A day the clocks go forward in is an hour short.
    let new_york = TimeZone::get("America/New_York").unwrap();
    assert_eq!(day_end_in(at("2026-03-08T12:00:00Z"), &new_york), at("2026-03-09T04:00:00Z"));
}

#[test]
fn file_sizes_read_in_decimal_units() {
    for (bytes, shown) in [
        (0, "0 bytes"),
        (1, "1 byte"),
        (999, "999 bytes"),
        (1_000, "1 KB"),
        (88_204, "88 KB"),
        (999_999, "1 MB"),
        (1_482_113, "1.5 MB"),
        (2_000_000, "2 MB"),
        (9_960_000, "10 MB"),
        (12_340_000, "12 MB"),
        (12_450_000, "12 MB"),
        (3_210_000_000, "3.2 GB"),
    ] {
        assert_eq!(file_size(bytes), shown, "{bytes}");
    }
}

#[test]
fn the_reader_shows_the_whole_date() {
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    assert_eq!(long_date_in(at("2026-12-05T02:41:00Z"), &bangkok), "Sat 5 Dec 2026, 09:41");
}

#[test]
fn a_file_stamp_sorts_in_time_order_and_suits_any_file_system() {
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    assert_eq!(file_stamp_in(at("2026-12-05T12:30:07Z"), &bangkok), "2026-12-05 19.30.07");
    assert_eq!(file_stamp_in(at("2027-01-01T00:00:00Z"), &bangkok), "2027-01-01 07.00.00");
}

#[test]
fn a_time_of_day_reads_in_the_zone_on_a_24_hour_clock() {
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    assert_eq!(time_of_day_in(at("2026-12-05T07:05:00Z"), &bangkok), "14:05");
    assert_eq!(time_of_day_in(at("2026-12-05T17:15:00Z"), &bangkok), "00:15");
}
