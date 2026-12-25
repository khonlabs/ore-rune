use super::*;

/// Thu, 16 Oct 2026 09:30:00 +0700.
const INSTANT: i64 = 1_792_117_800;

fn seconds(raw: &str) -> Option<i64> {
    parse(raw).map(|at| at.as_second())
}

#[test]
fn reads_rfc5322_dates() {
    assert_eq!(seconds("Fri, 16 Oct 2026 09:30:00 +0700 (ICT)"), Some(INSTANT));
    assert_eq!(seconds("16 Oct 2026 02:30:00 GMT"), Some(INSTANT));
    assert_eq!(seconds("16 Oct 2026 02:30 UT"), Some(INSTANT));
    assert_eq!(seconds("Fri,   16 Oct 26\r\n 02:30:00 -0000"), Some(INSTANT));
}

#[test]
fn reads_what_senders_write_besides() {
    for raw in [
        // A wrong weekday, one in full, one without its comma.
        "Mon, 16 Oct 2026 02:30:00 +0000",
        "Friday, 16 October 2026 02:30:00 +0000",
        "Fri 16 Oct 2026 02:30:00 +0000",
        // A zone name, or none.
        "Fri, 16 Oct 2026 02:30:00 UTC",
        "Thu, 15 Oct 2026 21:30:00 EST",
        "Fri, 16 Oct 2026 02:30:00",
        // A comment in the middle.
        "Fri, 16 Oct 2026 02:30:00 (UTC) +0000",
        "Fri (at (last)), 16 Oct (October) 2026 09:30:00 +0700 (never closed",
    ] {
        assert_eq!(seconds(raw), Some(INSTANT), "{raw:?}");
    }
}

#[test]
fn what_is_no_date_reads_as_none() {
    for raw in ["", "   ", "(comment)", "yesterday", "32 Oct 2026 10:00:00 +0000", "16 Foo 2026 10:00 +0000"] {
        assert_eq!(parse(raw), None, "{raw:?}");
    }
}

#[test]
fn writes_utc_and_reads_back() {
    let at = Timestamp::from_second(INSTANT).unwrap();
    assert_eq!(format(at), "Fri, 16 Oct 2026 02:30:00 +0000");
    assert_eq!(parse(&format(at)), Some(at));
    assert_eq!(format(Timestamp::from_second(1_796_428_800).unwrap()), "Sat, 05 Dec 2026 00:00:00 +0000");
}
