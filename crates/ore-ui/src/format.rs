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
/// the full date before that (`3 Dec 2025`). A time still to come, as of mail scheduled or on a
/// clock set wrong, shows the time for today and its date after.
pub fn short_date(at: Timestamp, now: Timestamp) -> String {
    short_date_in(at, now, &zone())
}

/// A day as a chat's separator names it, counted on the calendar where the person is: `Today`,
/// `Yesterday`, the day and month earlier this year (`3 Dec`), and the full date before that
/// (`3 Dec 2025`). A day still to come, as of mail scheduled or on a clock set wrong, shows its
/// date.
pub fn day(day: Date, now: Timestamp) -> String {
    day_in(day, now, &zone())
}

/// A stretch of time a list newest first is headed by, counted on the calendar where the person is
/// as [`short_date`] counts: the rows under `Today` show their time, those under `Yesterday` say
/// so, those under `Previous 7 Days` their weekday, and the rest their date, a month at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Period {
    /// The day it is, and any time still to come, of mail scheduled or on a clock set wrong, which
    /// lists first.
    Today,
    Yesterday,
    /// The five days before yesterday.
    Week,
    /// The month that began on `first`, short of the days above; `this_year` while it is in the
    /// year it is now.
    Month {
        first: Date,
        this_year: bool,
    },
}

impl Period {
    /// The period `at` falls in, seen from `now`.
    pub fn of(at: Timestamp, now: Timestamp) -> Self {
        period_in(at, now, &zone())
    }

    /// What its header says: `Today`, `Yesterday`, `Previous 7 Days`, then the month (`November`),
    /// with its year before this one (`December 2025`).
    pub fn title(self) -> String {
        match self {
            Self::Today => "Today".to_owned(),
            Self::Yesterday => "Yesterday".to_owned(),
            Self::Week => "Previous 7 Days".to_owned(),
            Self::Month { first, this_year: true } => first.strftime("%B").to_string(),
            Self::Month { first, this_year: false } => first.strftime("%B %Y").to_string(),
        }
    }
}

/// When the day `at` falls on ends in the person's time zone: when what `short_date` says of any
/// time moves on.
pub fn day_end(at: Timestamp) -> Timestamp {
    day_end_in(at, &zone())
}

/// When each of the last `N` days began in the person's time zone, the oldest first and the day
/// `now` falls on last: what mail is counted by the day against.
pub fn last_days<const N: usize>(now: Timestamp) -> [Timestamp; N] {
    last_days_in(now, &zone())
}

/// The first letter of the weekday `at` falls on, as a chart with a bar a day names its bars: `S`.
pub fn weekday_initial(at: Timestamp) -> String {
    weekday_in(at, &zone()).chars().take(1).collect()
}

/// The weekday `at` falls on, in full: `Saturday`.
pub fn weekday(at: Timestamp) -> String {
    weekday_in(at, &zone())
}

/// The day `at` falls on, in full, as a page about it is headed: `Saturday 5 December`.
pub fn full_day(at: Timestamp) -> String {
    full_day_in(at, &zone())
}

/// The part of the day `at` falls in where the person is, for greeting them by.
pub fn part_of_day(at: Timestamp) -> PartOfDay {
    part_of_day_in(at, &zone())
}

/// A part of the day, as people greet each other by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartOfDay {
    /// From five in the morning.
    Morning,
    /// From noon.
    Afternoon,
    /// From six in the evening, through the night.
    Evening,
}

impl PartOfDay {
    /// What one says to someone met in it.
    pub const fn greeting(self) -> &'static str {
        match self {
            Self::Morning => "Good morning",
            Self::Afternoon => "Good afternoon",
            Self::Evening => "Good evening",
        }
    }
}

/// A received time in full, as the reader's header shows it: `Sat 5 Dec 2026, 09:41`.
pub fn long_date(at: Timestamp) -> String {
    long_date_in(at, &zone())
}

/// A moment still to come, as when a scheduled message goes, in the person's time zone: `Sun 13
/// Dec, 08:00`, the year too when it isn't `now`'s: `Fri 1 Jan 2027, 08:00`.
pub fn coming(at: Timestamp, now: Timestamp) -> String {
    coming_in(at, now, &zone())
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

/// The most names a sentence lists: more would hide what it has to say.
const NAMES_LISTED: usize = 5;

/// `names`, of files say, each in quotes, as a sentence lists them: “a”, “b” and “c”, or, of many, the
/// first and how many more.
pub fn quoted(names: &[impl AsRef<str>]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("“{}”", name.as_ref())).collect();
    match quoted.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [rest @ .., last] if names.len() <= NAMES_LISTED => format!("{} and {last}", rest.join(", ")),
        many => {
            let (first, rest) = many.split_at(NAMES_LISTED - 1);
            format!("{} and {} more", first.join(", "), rest.len())
        }
    }
}

/// `count` of something, in the words for `one` of it or for `many`: `1 message`, `3 messages`.
pub fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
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

fn period_in(at: Timestamp, now: Timestamp, tz: &TimeZone) -> Period {
    let day = at.to_zoned(tz.clone()).date();
    let today: Date = now.to_zoned(tz.clone()).date();
    match today.duration_since(day).as_hours() / 24 {
        ..=0 => Period::Today,
        1 => Period::Yesterday,
        2..=6 => Period::Week,
        _ => Period::Month { first: day.first_of_month(), this_year: day.year() == today.year() },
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

fn last_days_in<const N: usize>(now: Timestamp, tz: &TimeZone) -> [Timestamp; N] {
    let today = now.to_zoned(tz.clone()).date();
    let mut days = [Timestamp::MIN; N];
    // Counted back on the calendar, not in spans of 24 hours: a day the clocks change is one day.
    let mut day = Some(today);
    for began in days.iter_mut().rev() {
        // Only a day jiff can't place in the zone has no start; nothing came before it.
        *began = day.and_then(|day| day.to_zoned(tz.clone()).ok()).map_or(Timestamp::MIN, |start| start.timestamp());
        day = day.and_then(|day| day.yesterday().ok());
    }
    days
}

fn weekday_in(at: Timestamp, tz: &TimeZone) -> String {
    at.to_zoned(tz.clone()).strftime("%A").to_string()
}

fn full_day_in(at: Timestamp, tz: &TimeZone) -> String {
    at.to_zoned(tz.clone()).strftime("%A %-d %B").to_string()
}

fn part_of_day_in(at: Timestamp, tz: &TimeZone) -> PartOfDay {
    match at.to_zoned(tz.clone()).hour() {
        5..12 => PartOfDay::Morning,
        12..18 => PartOfDay::Afternoon,
        _ => PartOfDay::Evening,
    }
}

fn long_date_in(at: Timestamp, tz: &TimeZone) -> String {
    let at: Zoned = at.to_zoned(tz.clone());
    at.strftime("%a %-d %b %Y, %H:%M").to_string()
}

fn coming_in(at: Timestamp, now: Timestamp, tz: &TimeZone) -> String {
    let at: Zoned = at.to_zoned(tz.clone());
    if at.year() == now.to_zoned(tz.clone()).year() {
        at.strftime("%a %-d %b, %H:%M").to_string()
    } else {
        at.strftime("%a %-d %b %Y, %H:%M").to_string()
    }
}

fn time_of_day_in(at: Timestamp, tz: &TimeZone) -> String {
    at.to_zoned(tz.clone()).strftime("%H:%M").to_string()
}

fn file_stamp_in(at: Timestamp, tz: &TimeZone) -> String {
    at.to_zoned(tz.clone()).strftime("%Y-%m-%d %H.%M.%S").to_string()
}

#[cfg(test)]
mod tests;
