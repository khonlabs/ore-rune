use ore_core::{MessageId, Scope};
use ore_ui::format::Period;

use super::*;
use crate::tests::{has, rect, window};
use crate::{row, rows};

fn ids(range: std::ops::Range<u64>) -> Vec<MessageId> {
    range.map(MessageId).collect()
}

/// Rows 0 and 1 came today, 2 yesterday, 3 to 5 in November, and the period of 6 isn't known.
fn period(row: MessageId) -> Option<Period> {
    let november = Period::Month { first: "2026-11-01".parse().unwrap(), this_year: true };
    match row.0 {
        0 | 1 => Some(Period::Today),
        2 => Some(Period::Yesterday),
        3..=5 => Some(november),
        _ => None,
    }
}

#[test]
fn each_run_of_rows_in_one_period_comes_under_its_header() {
    let lines = Lines::of(&ids(0..7), period);
    let november = period(MessageId(3)).unwrap();
    let all: Vec<Line> = (0..lines.len()).filter_map(|line| lines.get(line)).collect();
    assert_eq!(
        all,
        [
            Line::Header(Period::Today),
            Line::Row(MessageId(0)),
            Line::Row(MessageId(1)),
            Line::Header(Period::Yesterday),
            Line::Row(MessageId(2)),
            Line::Header(november),
            Line::Row(MessageId(3)),
            Line::Row(MessageId(4)),
            Line::Row(MessageId(5)),
            Line::Row(MessageId(6)),
        ],
        "a row whose period isn't known stays under the header before it"
    );
    assert_eq!(lines.headers(), [0, 3, 5]);
}

#[test]
fn a_period_already_headed_heads_no_rows_again() {
    let lines = Lines::of(&[MessageId(0), MessageId(2), MessageId(1)], period);
    assert_eq!(lines.headers(), [0, 2], "one header a period, so one key a header");
}

#[test]
fn lines_on_screen_read_as_the_rows_among_them() {
    // Today, 0, 1, Yesterday, 2, November, 3, 4, 5, 6, then a footer.
    let lines = Lines::of(&ids(0..7), period);
    assert_eq!(lines.rows_among(0..3), 0..2, "a header, then the rows under it");
    assert_eq!(lines.rows_among(1..3), 0..2, "the header scrolled away");
    assert_eq!(lines.rows_among(2..6), 1..3, "a header among them holds no row");
    assert_eq!(lines.rows_among(3..4), 2..2, "a header alone holds none");
    assert_eq!(lines.rows_among(8..11), 5..7, "a footer past the end holds none");
}

#[test]
fn an_empty_list_has_no_lines() {
    let lines = Lines::of(&[], period);
    assert_eq!(lines.len(), 0);
    assert!(lines.headers().is_empty());
    assert_eq!(lines.rows_among(0..1), 0..0, "a footer alone");
}

#[test]
fn the_list_heads_its_rows_with_their_periods_and_holds_a_header_at_the_top_as_they_scroll() {
    let mut rt = window(Scope::AllMail);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let first = rows(&rt.state)[0];
    let received = rt.state.store.message(first).unwrap().received;
    let header = rect(&rt, &key(Period::of(received, ore_ui::format::now())));
    assert_eq!(header[3], HEADER_HEIGHT);
    assert_eq!(rect(&rt, &row::key(first))[1], header[1] + HEADER_HEIGHT, "its first row right under it");

    let scrolled = |rt: &rune::Runtime<crate::tests::Host>| rt.scroll_offset_f64("message-scroll-all-mail").unwrap().1;
    rt.wheel(210.0, 400.0, -400.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(scrolled(&rt) > 0.0, "scrolled");
    let laid_out = crate::lines(&rt.state);
    let headers: Vec<String> = laid_out
        .headers()
        .iter()
        .filter_map(|&line| match laid_out.get(line) {
            Some(Line::Header(period)) => Some(key(period)),
            _ => None,
        })
        .filter(|header| has(&rt, header))
        .collect();
    let tops: Vec<f32> = headers.iter().map(|header| rect(&rt, header)[1]).collect();
    assert!(tops.contains(&header[1]), "a header held where the first stood: {headers:?} at {tops:?}");
}

#[test]
fn a_headers_key_stays_with_its_period() {
    let november = period(MessageId(3)).unwrap();
    assert_eq!(key(Period::Today), "message-period-today");
    assert_eq!(key(november), "message-period-2026-11");
}
