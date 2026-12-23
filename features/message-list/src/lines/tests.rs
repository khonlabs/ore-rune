use std::time::Duration;

use ore_core::{NewMessage, Scope, fixture};
use ore_ui::format::{self, Period};

use super::*;
use crate::tests::{has, host, rect, window};
use crate::{row, rows};

fn november() -> Period {
    Period::Month { first: "2026-11-01".parse().unwrap(), this_year: true }
}

/// Six rows: two came today, one yesterday and three in November.
fn six() -> Lines {
    let periods = [Period::Today, Period::Today, Period::Yesterday, november(), november(), november()];
    Lines::of(&periods, |period| *period)
}

#[test]
fn each_run_of_rows_in_one_period_comes_under_its_header() {
    let lines = six();
    let all: Vec<Line> = (0..lines.len()).filter_map(|line| lines.get(line)).collect();
    assert_eq!(
        all,
        [
            Line::Header(Period::Today),
            Line::Row(0),
            Line::Row(1),
            Line::Header(Period::Yesterday),
            Line::Row(2),
            Line::Header(november()),
            Line::Row(3),
            Line::Row(4),
            Line::Row(5),
        ]
    );
    assert_eq!(lines.headers(), [0, 3, 5]);
    assert_eq!(lines.len(), 9);
    assert_eq!(lines.get(9), None, "a footer's line is none of the list's");
}

#[test]
fn a_row_lies_under_the_period_of_the_newest_copy_of_it_listed() {
    let mut host = host(Scope::AllMail);
    let now = format::now();
    // Written yesterday to the person and to a list they are on, a message comes again as the list
    // passes it on today: it lies there, shown by its author's copy.
    let mut comes = |message_id: &str, list: Option<&str>, received| {
        let message = NewMessage {
            account: fixture::WORK,
            mailboxes: vec![fixture::WORK_INBOX],
            subject: message_id.to_owned(),
            message_id: Some(message_id.to_owned()),
            list_id: list.map(str::to_owned),
            received,
            ..NewMessage::default()
        };
        host.store.ingest(message).unwrap()
    };
    let authors = comes("twice", None, now - Duration::from_secs(24 * 60 * 60));
    let other = comes("other", None, now);
    comes("twice", Some("team"), now);

    assert_eq!(rows(&host)[..2], [authors, other]);
    let lines = crate::lines(&host);
    let first: Vec<Option<Line>> = (0..3).map(|line| lines.get(line)).collect();
    assert_eq!(first, [Some(Line::Header(Period::Today)), Some(Line::Row(0)), Some(Line::Row(1))]);
}

#[test]
fn lines_on_screen_read_as_the_rows_among_them() {
    // Today, 0, 1, Yesterday, 2, November, 3, 4, 5, then a footer.
    let lines = six();
    assert_eq!(lines.rows_among(0..3), 0..2, "a header, then the rows under it");
    assert_eq!(lines.rows_among(1..3), 0..2, "the header scrolled away");
    assert_eq!(lines.rows_among(2..6), 1..3, "a header among them holds no row");
    assert_eq!(lines.rows_among(3..4), 2..2, "a header alone holds none");
    assert_eq!(lines.rows_among(7..10), 4..6, "a footer past the end holds none");
}

#[test]
fn an_empty_list_has_no_lines() {
    let lines = Lines::of(&[], |period: &Period| *period);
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
    assert_eq!(key(Period::Today), "message-period-today");
    assert_eq!(key(november()), "message-period-2026-11");
}
