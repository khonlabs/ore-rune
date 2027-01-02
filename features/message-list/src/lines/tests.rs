use std::time::Duration;

use ore_core::{NewMessage, Scope, fixture};
use ore_ui::format::{self, Period};

use super::*;
use crate::tests::{host, many_older, rect, window};
use crate::{MessageListHost, row, row_height, rows};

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
    assert_eq!(lines.headers, [0, 3, 5]);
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
            message_id: Some(message_id.into()),
            list_id: list.map(Into::into),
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
    assert!(lines.headers.is_empty());
    assert_eq!(lines.rows_among(0..1), 0..0, "a footer alone");
}

#[test]
fn what_is_on_screen_is_told_by_how_far_down_it_lies() {
    // Today, 0, 1, Yesterday, 2, November, 3, 4, 5, with rows of 80.
    let lines = six();
    assert_eq!(lines.between(0.0, 100.0, 80.0), 0..2, "a header, and the row under it");
    assert_eq!(lines.between(31.0, 32.0, 80.0), 0..2, "the last of the header");
    assert_eq!(lines.between(32.0, 191.0, 80.0), 1..3, "the header scrolled away");
    assert_eq!(lines.between(192.0, 304.0, 80.0), 3..6, "from one header to the next");
    assert_eq!(lines.between(335.0, 340.0, 80.0), 5..7, "the last of the last header");
    assert_eq!(lines.between(500.0, 800.0, 80.0), 8..12, "on past the last row, as places go");
}

#[test]
fn the_list_heads_its_rows_with_their_periods() {
    let mut rt = window(Scope::AllMail);
    rt.settle_all();
    let first = rows(&rt.state)[0];
    let received = rt.state.store.message(first).unwrap().received;
    let header = rect(&rt, &key(Period::of(received, ore_ui::format::now())));
    assert_eq!(header[3], HEADER_HEIGHT);
    assert_eq!(rect(&rt, &row::key(first))[1], header[1] + HEADER_HEIGHT, "its first row right under it");
    assert_eq!(rect(&rt, HELD)[1], header[1] - HEADER_HEIGHT, "none is held while it stands there itself");
}

/// The top of the list, a frame at a time, as its second period comes up to it and goes past.
#[test]
fn a_header_is_held_at_the_top_until_the_next_pushes_it_out() {
    let mut rt = window(Scope::AllInboxes);
    many_older(&mut rt, 60);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    let top = rect(&rt, HELD)[1] + HEADER_HEIGHT;
    let laid_out = crate::lines(&rt.state);
    let periods = [laid_out.periods[0], laid_out.periods[1]];
    let (heads, next) = (laid_out.top_of(1, row_height(rt.state.density())), key(periods[1]));
    rt.wheel(210.0, 400.0, HEADER_HEIGHT + 20.0 - heads);
    rt.settle_all();
    let mut pushed = 0;
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
        let (held, below) = (rect(&rt, HELD)[1] - top, rect(&rt, &next)[1] - top);
        let says = if below > 0.0 { periods[0] } else { periods[1] };
        assert_eq!(held, if below < 0.0 { 0.0 } else { (below - HEADER_HEIGHT).min(0.0) }, "the next {below} below");
        assert!(held_says(&rt, &says.title()), "{says:?} with the next {below} below");
        pushed += usize::from(held < 0.0);
        rt.wheel(210.0, 400.0, -3.0);
    }
    assert!(pushed > 5, "pushed out a little at a time: {pushed}");
}

/// Whether the header held at the top of the list reads `title`.
fn held_says(rt: &rune::Runtime<crate::tests::Host>, title: &str) -> bool {
    let elements = rt.elements();
    let held = elements.iter().position(|e| e.key.as_deref() == Some(HELD)).expect("one is held");
    elements.iter().any(|e| e.parent == Some(held) && e.text.as_deref() == Some(title))
}

/// A scroll moves the rows as they are drawn, however far down the list: drawing them again each
/// frame costs ten times as much.
#[test]
fn rows_scroll_as_they_are_drawn() {
    let mut rt = window(Scope::AllInboxes);
    many_older(&mut rt, 400);
    let drawn = |rt: &rune::Runtime<crate::tests::Host>| rt.core().fast_path_paint_keep_snapshot().frames_built;
    for _ in 0..8 {
        rt.settle_all();
        // The first step after a rest draws the rows once, for the rest to move.
        for _ in 0..2 {
            rt.wheel(210.0, 400.0, -2.0);
            rt.frame(1.0 / 60.0);
        }
        let before = drawn(&rt);
        for _ in 0..4 {
            rt.wheel(210.0, 400.0, -2.0);
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(drawn(&rt), before, "{} down", rt.scroll_offset_f64("message-scroll-all-inboxes").unwrap().1);
        rt.wheel(210.0, 400.0, -1000.0);
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn a_headers_key_stays_with_its_period() {
    assert_eq!(key(Period::Today), "message-period-today");
    assert_eq!(key(november()), "message-period-2026-11");
}
