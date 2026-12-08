//! Turning values into the words a row or header shows.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};

/// The present moment, read through Rune's clock so browser builds and headless runs agree.
pub fn now() -> Timestamp {
    Timestamp::try_from(rune::time::system_now()).unwrap_or(Timestamp::UNIX_EPOCH)
}

/// The person's time zone, which every date Ore shows or writes reads in. The system's answer is
/// kept for minutes at a time; [`reread_zone`] asks it again.
pub fn zone() -> TimeZone {
    TimeZone::system()
}

/// Has [`zone`] ask the system again next time, not answer as it last did: for when the machine may
/// have moved to another zone, as when the person comes back to Ore.
pub fn reread_zone() {
    jiff::tz::reset_system_time_zone_cache();
}

/// A received time as a list row shows it, in the person's time zone, counted in days on the
/// calendar rather than spans of 24 hours: the time for today (`09:41`), `Yesterday`, the short
/// weekday for the five days before (`Fri`), the day and month earlier this year (`3 Dec`), and
/// the full date before that (`3 Dec 2025`). A time still to come, on a clock set wrong, shows its
/// date.
pub fn short_date(at: Timestamp, now: Timestamp) -> String {
    short_date_in(at, now, &zone())
}

/// A day as a chat's separator names it, counted on the calendar where the person is: `Today`,
/// `Yesterday`, the day and month earlier this year (`3 Dec`), and the full date before that
/// (`3 Dec 2025`). A day still to come, on a clock set wrong, shows its date.
pub fn day(day: Date, now: Timestamp) -> String {
    day_in(day, now, &zone())
}

/// When the day `at` falls on ends in the person's time zone: when what `short_date` says of any
/// time moves on.
pub fn day_end(at: Timestamp) -> Timestamp {
    day_end_in(at, &zone())
}

/// A received time in full, as the reader's header shows it: `Sat 5 Dec 2026, 09:41`.
pub fn long_date(at: Timestamp) -> String {
    long_date_in(at, &zone())
}

/// A time of day, in the person's time zone: `14:05`. For a moment within the day, as when a
/// message is tried again.
pub fn time_of_day(at: Timestamp) -> String {
    time_of_day_in(at, &zone())
}

/// A moment as a file or folder name carries it, in the person's time zone:
/// `2026-12-05 19.30.12`. Names sort in time order, and hold no character a file system refuses.
pub fn file_stamp(at: Timestamp) -> String {
    file_stamp_in(at, &zone())
}

/// A file's size as people read it, in decimal units: `512 bytes`, `88 KB`, `1.5 MB`, `12 MB`.
/// Under ten of a unit above KB shows one decimal; everything else is whole.
pub fn file_size(bytes: u64) -> String {
    const UNITS: [&str; 3] = ["KB", "MB", "GB"];
    if bytes < 1_000 {
        return if bytes == 1 { "1 byte".to_owned() } else { format!("{bytes} bytes") };
    }
    let bytes = u128::from(bytes);
    let (mut scale, mut unit) = (1_000u128, 0);
    while unit + 1 < UNITS.len() && bytes >= scale * 1_000 {
        scale *= 1_000;
        unit += 1;
    }
    let tenths = (bytes * 10 + scale / 2) / scale;
    if unit > 0 && tenths < 100 {
        let (whole, tenth) = (tenths / 10, tenths % 10);
        return if tenth == 0 {
            format!("{whole} {}", UNITS[unit])
        } else {
            format!("{whole}.{tenth} {}", UNITS[unit])
        };
    }
    let whole = (bytes + scale / 2) / scale;
    // Rounding up to a thousand of one unit reads as one of the next: 999,999 bytes is `1 MB`.
    match UNITS.get(unit + 1) {
        Some(next) if whole >= 1_000 => format!("1 {next}"),
        _ => format!("{whole} {}", UNITS[unit]),
    }
}

fn short_date_in(at: Timestamp, now: Timestamp, tz: &TimeZone) -> String {
    let at = at.to_zoned(tz.clone());
    let today: Date = now.to_zoned(tz.clone()).date();
    let days_ago = today.duration_since(at.date()).as_hours() / 24;
    match days_ago {
        0 => at.strftime("%H:%M").to_string(),
        1 => "Yesterday".to_owned(),
        2..=6 => at.strftime("%a").to_string(),
        _ if at.year() == today.year() => at.strftime("%-d %b").to_string(),
        _ => at.strftime("%-d %b %Y").to_string(),
    }
}

fn day_in(day: Date, now: Timestamp, tz: &TimeZone) -> String {
    let today: Date = now.to_zoned(tz.clone()).date();
    match today.duration_since(day).as_hours() / 24 {
        0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        _ if day.year() == today.year() => day.strftime("%-d %b").to_string(),
        _ => day.strftime("%-d %b %Y").to_string(),
    }
}

fn day_end_in(at: Timestamp, tz: &TimeZone) -> Timestamp {
    let tomorrow = at.to_zoned(tz.clone()).date().tomorrow().and_then(|day| day.to_zoned(tz.clone()));
    // Only the last day jiff knows has no tomorrow; it never ends.
    tomorrow.map_or(Timestamp::MAX, |start| start.timestamp())
}

fn long_date_in(at: Timestamp, tz: &TimeZone) -> String {
    let at: Zoned = at.to_zoned(tz.clone());
    at.strftime("%a %-d %b %Y, %H:%M").to_string()
}

fn time_of_day_in(at: Timestamp, tz: &TimeZone) -> String {
    at.to_zoned(tz.clone()).strftime("%H:%M").to_string()
}

fn file_stamp_in(at: Timestamp, tz: &TimeZone) -> String {
    at.to_zoned(tz.clone()).strftime("%Y-%m-%d %H.%M.%S").to_string()
}

#[cfg(test)]
mod tests;
