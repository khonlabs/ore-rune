//! Turning values into the words a row or header shows.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};

/// The present moment, read through Rune's clock so browser builds and headless runs agree.
pub fn now() -> Timestamp {
    Timestamp::try_from(rune::time::system_now()).unwrap_or(Timestamp::UNIX_EPOCH)
}

/// A received time as a list row shows it, in the person's time zone: the time for today
/// (`09:41`), the day and month earlier this year (`3 Dec`), and the full date before that
/// (`3 Dec 2025`).
pub fn short_date(at: Timestamp, now: Timestamp) -> String {
    short_date_in(at, now, &TimeZone::system())
}

/// A received time in full, as the reader's header shows it: `Sat 5 Dec 2026, 09:41`.
pub fn long_date(at: Timestamp) -> String {
    long_date_in(at, &TimeZone::system())
}

fn short_date_in(at: Timestamp, now: Timestamp, tz: &TimeZone) -> String {
    let at = at.to_zoned(tz.clone());
    let today: Date = now.to_zoned(tz.clone()).date();
    if at.date() == today {
        at.strftime("%H:%M").to_string()
    } else if at.year() == today.year() {
        at.strftime("%-d %b").to_string()
    } else {
        at.strftime("%-d %b %Y").to_string()
    }
}

fn long_date_in(at: Timestamp, tz: &TimeZone) -> String {
    let at: Zoned = at.to_zoned(tz.clone());
    at.strftime("%a %-d %b %Y, %H:%M").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    #[test]
    fn rows_show_the_time_today_the_day_this_year_and_the_year_before_that() {
        let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
        let now = at("2026-12-05T05:00:00Z");
        assert_eq!(short_date_in(at("2026-12-05T02:41:00Z"), now, &bangkok), "09:41");
        // 23:30 UTC on the 4th is already the 5th in Bangkok.
        assert_eq!(short_date_in(at("2026-12-04T23:30:00Z"), now, &bangkok), "06:30");
        assert_eq!(short_date_in(at("2026-12-03T02:00:00Z"), now, &bangkok), "3 Dec");
        assert_eq!(short_date_in(at("2025-12-03T02:00:00Z"), now, &bangkok), "3 Dec 2025");
    }

    #[test]
    fn the_reader_shows_the_whole_date() {
        let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
        assert_eq!(long_date_in(at("2026-12-05T02:41:00Z"), &bangkok), "Sat 5 Dec 2026, 09:41");
    }
}
