//! Time zones an iCalendar object defines itself (`VTIMEZONE`), for zone ids no time zone database
//! knows: Outlook's "W. Europe Standard Time", or an id a calendar made up. A zone is read as the
//! rule its latest observances follow, which is the whole of what calendars write nowadays: a
//! fixed offset, or standard and daylight time each starting on a weekday of a month every year.

use jiff::civil::DateTime;
use jiff::tz::{Offset, TimeZone};

use super::{Component, Moment};
use crate::rule::{Ends, Frequency, Rule};

/// The zone `definition`, a `VTIMEZONE`, describes; None when it describes no offset at all.
pub fn defined_zone(definition: &Component) -> Option<TimeZone> {
    let standard = latest(definition, "STANDARD");
    let daylight = latest(definition, "DAYLIGHT");
    if let (Some(standard), Some(daylight)) = (&standard, &daylight)
        && let Some(zone) = changing_zone(standard, daylight)
    {
        return Some(zone);
    }
    // Without both changes each year, the zone keeps the offset its latest observance set.
    let latest = [standard, daylight].into_iter().flatten().max_by_key(|observance| observance.onset)?;
    Offset::from_seconds(latest.offset).ok().map(TimeZone::fixed)
}

/// Standard or daylight time as a zone defines it: from `onset` on its clock, `offset` seconds
/// from UTC, starting again each time `rule` says.
struct Observance {
    onset: DateTime,
    offset: i32,
    rule: Option<Rule>,
}

/// The observance of `kind` that started last.
fn latest(definition: &Component, kind: &str) -> Option<Observance> {
    definition
        .components_named(kind)
        .filter_map(|observance| {
            let onset = match observance.property("DTSTART")?.moment()? {
                Moment::Local { at, .. } => at,
                Moment::Date(day) => day.to_datetime(jiff::civil::Time::midnight()),
                Moment::At(at) => at.to_zoned(TimeZone::UTC).datetime(),
            };
            let offset = offset_seconds(&observance.property("TZOFFSETTO")?.value)?;
            let rule = observance.property("RRULE").and_then(|rule| rule.value.parse().ok());
            Some(Observance { onset, offset, rule })
        })
        .max_by_key(|observance| observance.onset)
}

/// The zone moving between `standard` and `daylight` time every year, as a POSIX TZ rule; None
/// when either change isn't a weekday of a month every year from now on.
fn changing_zone(standard: &Observance, daylight: &Observance) -> Option<TimeZone> {
    let rule = format!(
        "{}{}{}{},{},{}",
        zone_name(standard.offset),
        posix_offset(standard.offset),
        zone_name(daylight.offset),
        posix_offset(daylight.offset),
        posix_change(daylight)?,
        posix_change(standard)?,
    );
    TimeZone::posix(&rule).ok()
}

/// When an observance starts each year, as POSIX writes it: `M3.5.0/02:00:00`, the last (5)
/// Sunday (0) of March at two on the clock it ends. None unless its rule is yearly on one weekday
/// of one month, forever.
fn posix_change(observance: &Observance) -> Option<String> {
    let rule = observance.rule.as_ref()?;
    let yearly = rule.frequency == Frequency::Yearly && rule.interval == 1 && rule.ends == Ends::Never;
    let only_by_month_and_weekday =
        rule.weeks.is_empty() && rule.year_days.is_empty() && rule.month_days.is_empty() && rule.positions.is_empty();
    let ([month], [weekday]) = (rule.months.as_slice(), rule.weekdays.as_slice()) else { return None };
    if !yearly || !only_by_month_and_weekday {
        return None;
    }
    let week = match weekday.nth? {
        nth @ 1..=4 => nth,
        5 | -1 => 5,
        _ => return None,
    };
    let time = observance.onset.time();
    Some(format!(
        "M{month}.{week}.{}/{:02}:{:02}:{:02}",
        weekday.weekday.to_sunday_zero_offset(),
        time.hour(),
        time.minute(),
        time.second()
    ))
}

/// `+0700` or `-033000`, an offset from UTC as iCalendar writes it, in seconds.
fn offset_seconds(text: &str) -> Option<i32> {
    let text = text.trim();
    let (sign, digits) = match text.as_bytes().first()? {
        b'+' => (1, &text[1..]),
        b'-' => (-1, &text[1..]),
        _ => return None,
    };
    if !matches!(digits.len(), 4 | 6) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let part = |range: std::ops::Range<usize>| digits.get(range).map_or(Some(0), |part| part.parse::<i32>().ok());
    let (hours, minutes, seconds) = (part(0..2)?, part(2..4)?, part(4..6)?);
    (minutes < 60 && seconds < 60).then_some(sign * (hours * 3600 + minutes * 60 + seconds))
}

/// An offset as a POSIX TZ rule writes it: hours west of UTC, `-7` for seven hours east.
fn posix_offset(seconds: i32) -> String {
    let sign = if seconds > 0 { "-" } else { "" };
    let magnitude = seconds.unsigned_abs();
    let (hours, minutes, seconds) = (magnitude / 3600, magnitude / 60 % 60, magnitude % 60);
    match (minutes, seconds) {
        (0, 0) => format!("{sign}{hours}"),
        (_, 0) => format!("{sign}{hours}:{minutes:02}"),
        _ => format!("{sign}{hours}:{minutes:02}:{seconds:02}"),
    }
}

/// A name for the zone at an offset, as POSIX TZ rules need one: `<+0700>`.
fn zone_name(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let magnitude = seconds.unsigned_abs();
    format!("<{sign}{:02}{:02}>", magnitude / 3600, magnitude / 60 % 60)
}

#[cfg(test)]
mod tests;
