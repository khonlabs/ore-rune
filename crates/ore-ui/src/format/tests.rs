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
fn a_list_is_headed_by_today_yesterday_the_week_before_then_each_month() {
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    // Saturday 5 December 2026, noon in Bangkok.
    let now = at("2026-12-05T05:00:00Z");
    let period = |s: &str| period_in(at(s), now, &bangkok);
    let month = |s: &str, this_year| Period::Month { first: s.parse().unwrap(), this_year };
    // 23:30 UTC on the 4th is already the 5th in Bangkok.
    assert_eq!(period("2026-12-04T23:30:00Z"), Period::Today);
    assert_eq!(period("2026-12-07T05:00:00Z"), Period::Today, "a time still to come lists first");
    assert_eq!(period("2026-12-04T02:00:00Z"), Period::Yesterday);
    assert_eq!(period("2026-12-03T02:00:00Z"), Period::Week);
    assert_eq!(period("2026-11-29T02:00:00Z"), Period::Week, "as far back as a row shows its weekday");
    assert_eq!(period("2026-11-28T02:00:00Z"), month("2026-11-01", true));
    assert_eq!(period("2026-12-01T02:00:00Z"), Period::Week);
    assert_eq!(period("2025-12-03T02:00:00Z"), month("2025-12-01", false));
}

#[test]
fn a_periods_header_names_the_month_and_its_year_before_this_one() {
    let month = |s: &str, this_year| Period::Month { first: s.parse().unwrap(), this_year };
    assert_eq!(Period::Today.title(), "Today");
    assert_eq!(Period::Yesterday.title(), "Yesterday");
    assert_eq!(Period::Week.title(), "Previous 7 Days");
    assert_eq!(month("2026-11-01", true).title(), "November");
    assert_eq!(month("2025-12-01", false).title(), "December 2025");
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
fn a_count_reads_in_the_words_for_one_or_for_many() {
    let messages = |count| counted(count, "message", "messages");
    assert_eq!([messages(0), messages(1), messages(12)], ["0 messages", "1 message", "12 messages"]);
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

#[test]
fn the_last_days_begin_at_midnight_where_the_person_is_oldest_first_and_today_last() {
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    let days: [Timestamp; 3] = last_days_in(at("2026-12-05T05:00:00Z"), &bangkok);
    assert_eq!(days, [at("2026-12-02T17:00:00Z"), at("2026-12-03T17:00:00Z"), at("2026-12-04T17:00:00Z")]);
    // The moment a day begins is that day's.
    let from_midnight: [Timestamp; 1] = last_days_in(at("2026-12-04T17:00:00Z"), &bangkok);
    assert_eq!(from_midnight, [at("2026-12-04T17:00:00Z")]);
}

#[test]
fn days_are_counted_back_on_the_calendar_across_a_change_of_the_clocks() {
    // The clocks went back in New York on 1 November 2026: that day was 25 hours long.
    let new_york = TimeZone::get("America/New_York").unwrap();
    let days: [Timestamp; 3] = last_days_in(at("2026-11-02T15:00:00Z"), &new_york);
    assert_eq!(days, [at("2026-10-31T04:00:00Z"), at("2026-11-01T04:00:00Z"), at("2026-11-02T05:00:00Z")]);
}

#[test]
fn a_day_is_named_in_full_and_by_its_weekday() {
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    assert_eq!(full_day_in(at("2026-12-05T05:00:00Z"), &bangkok), "Saturday 5 December");
    assert_eq!(weekday_in(at("2026-12-05T05:00:00Z"), &bangkok), "Saturday");
    assert_eq!(weekday_in(at("2026-12-05T17:00:00Z"), &bangkok), "Sunday", "midnight there");
}

#[test]
fn people_are_greeted_by_the_part_of_the_day_it_is_where_they_are() {
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    let part = |utc: &str| part_of_day_in(at(utc), &bangkok);

    assert_eq!(part("2026-12-04T22:00:00Z"), PartOfDay::Morning, "05:00 in Bangkok");
    assert_eq!(part("2026-12-05T04:59:00Z"), PartOfDay::Morning);
    assert_eq!(part("2026-12-05T05:00:00Z"), PartOfDay::Afternoon, "noon");
    assert_eq!(part("2026-12-05T11:00:00Z"), PartOfDay::Evening, "18:00");
    assert_eq!(part("2026-12-05T20:00:00Z"), PartOfDay::Evening, "03:00, still last night's");
    assert_eq!(PartOfDay::Evening.greeting(), "Good evening");
}

#[test]
fn a_moment_to_come_shows_its_day_and_time_and_its_year_once_it_is_another() {
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    let now = at("2026-12-12T05:00:00Z");
    assert_eq!(coming_in(at("2026-12-13T01:00:00Z"), now, &bangkok), "Sun 13 Dec, 08:00");
    assert_eq!(coming_in(at("2027-01-01T01:00:00Z"), now, &bangkok), "Fri 1 Jan 2027, 08:00");
}

#[test]
fn names_are_listed_as_a_sentence_lists_them() {
    assert_eq!(quoted(&[""; 0]), "");
    assert_eq!(quoted(&["a"]), "“a”");
    assert_eq!(quoted(&["a", "b"]), "“a” and “b”");
    assert_eq!(quoted(&["a", "b", "c", "d", "e"]), "“a”, “b”, “c”, “d” and “e”");
    assert_eq!(quoted(&["a", "b", "c", "d", "e", "f"]), "“a”, “b”, “c”, “d” and 2 more");
}
