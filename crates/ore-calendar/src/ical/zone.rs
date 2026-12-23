//! Time zones an iCalendar object defines itself (`VTIMEZONE`), for zone ids no time zone database
//! knows: Outlook's "W. Europe Standard Time", or an id a calendar made up. A definition lists the
//! zone's observances: standard or daylight time from a moment on, which most start again on a
//! weekday of a month every year, and some only once, for the one year an invitation is about.

use std::cmp::Reverse;

use jiff::civil::{Date, DateTime};
use jiff::tz::{Offset, TimeZone};
use jiff::{SignedDuration, Timestamp};

use super::{Component, Moment};
use crate::rule::{Ends, Frequency, Rule, Until};

/// The most observances read of a zone: the whole history of the most changeable one has some two
/// hundred.
const MOST_OBSERVANCES: usize = 1_000;

/// The parts of a rule that say a time of day.
const TIMES_OF_DAY: [&str; 3] = ["BYHOUR", "BYMINUTE", "BYSECOND"];

/// The zone `definition`, a `VTIMEZONE`, describes, as it counts around `local`, a time on its
/// clocks: moving between standard and daylight time every year where it does then, else at the
/// offset it has at `local`. None when it describes no offset at all.
pub fn defined_zone(definition: &Component, local: DateTime) -> Option<TimeZone> {
    let observances: Vec<Observance> =
        definition.components.iter().filter_map(Observance::read).take(MOST_OBSERVANCES).collect();
    let begun: Vec<(Option<DateTime>, &Observance)> =
        observances.iter().map(|observance| (observance.began(local), observance)).collect();
    // The last to begin by then, else the first that will.
    let latest = |kinds: &[Kind]| {
        let of_kinds = begun.iter().filter(|(_, observance)| kinds.contains(&observance.kind));
        of_kinds.max_by_key(|(began, observance)| (*began, Reverse(observance.onset))).copied()
    };
    if let (Some((_, standard)), Some((_, daylight))) = (latest(&[Kind::Standard]), latest(&[Kind::Daylight]))
        && let Some(zone) = changing_zone(standard, daylight)
    {
        return Some(zone);
    }
    let (began, observance) = latest(&[Kind::Standard, Kind::Daylight])?;
    Offset::from_seconds(observance.offset_at(local, began)).ok().map(TimeZone::fixed)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Standard,
    Daylight,
}

/// Standard or daylight time as a zone defines it: from `onset`, read on the clocks it ends, `to`
/// seconds from UTC where they were `from` before, starting again each time `rule` says.
struct Observance {
    kind: Kind,
    onset: DateTime,
    from: i32,
    to: i32,
    /// None for one that starts once, or by a rule that isn't every year's.
    rule: Option<Rule>,
}

impl Observance {
    fn read(component: &Component) -> Option<Self> {
        let kind = match component.name.as_str() {
            "STANDARD" => Kind::Standard,
            "DAYLIGHT" => Kind::Daylight,
            _ => return None,
        };
        let onset = match component.property("DTSTART")?.moment()? {
            Moment::Local { at, .. } => at,
            Moment::Date(day) => day.to_datetime(jiff::civil::Time::midnight()),
            Moment::At(at) => at.to_zoned(TimeZone::UTC).datetime(),
        };
        let offset = |name| offset_seconds(&component.property(name)?.value);
        let to = offset("TZOFFSETTO")?;
        let rule = component.property("RRULE").and_then(|rule| yearly(&rule.value));
        Some(Self { kind, onset, from: offset("TZOFFSETFROM").unwrap_or(to), to, rule })
    }

    /// When it last began by `local`; None when it hadn't yet.
    fn began(&self, local: DateTime) -> Option<DateTime> {
        if self.onset > local {
            return None;
        }
        let first = self.onset.date();
        let again = |rule: &Rule| {
            // Whatever day its rule picks, it has begun once since the year before last.
            let recent = Date::new(local.year() - 2, first.month(), first.day()).map_or(first, |day| day.max(first));
            let onsets = rule.picked_dates(recent).map(|day| day.to_datetime(self.onset.time()));
            onsets.take_while(|&onset| onset <= local && !self.has_ended(rule, onset)).last()
        };
        Some(self.rule.as_ref().and_then(again).unwrap_or(self.onset))
    }

    /// Whether `rule`, its own, ended before `onset`.
    fn has_ended(&self, rule: &Rule, onset: DateTime) -> bool {
        let Ends::On(until) = rule.ends else { return false };
        match until {
            Until::Date(day) => onset.date() > day,
            Until::Local(at) => onset > at,
            Until::At(at) => self.instant(onset).is_some_and(|onset| onset > at),
        }
    }

    /// The moment `onset` is, on the clocks it ends.
    fn instant(&self, onset: DateTime) -> Option<Timestamp> {
        Offset::from_seconds(self.from).ok()?.to_timestamp(onset).ok()
    }

    /// The offset at `local`, having last begun at `began`: the one before it until it does, and
    /// for a time its change skips, which is read as if the clocks hadn't changed.
    fn offset_at(&self, local: DateTime, began: Option<DateTime>) -> i32 {
        let skipped = SignedDuration::from_secs((self.to - self.from).max(0).into());
        let after = began.and_then(|began| began.checked_add(skipped).ok());
        if after.is_some_and(|after| local >= after) { self.to } else { self.from }
    }
}

/// The rule in `value`, when it is one of every year. Its time of day is the one of the onset it
/// starts from, so parts that say it again, as Lotus Notes writes them, are passed over.
fn yearly(value: &str) -> Option<Rule> {
    let says_a_time = |part: &&str| {
        let name = part.split('=').next().unwrap_or_default().trim();
        TIMES_OF_DAY.iter().any(|time| name.eq_ignore_ascii_case(time))
    };
    let dates: Vec<&str> = value.split(';').filter(|part| !says_a_time(part)).collect();
    let rule: Rule = dates.join(";").parse().ok()?;
    let every_year = rule.frequency == Frequency::Yearly && rule.interval == 1;
    (every_year && !matches!(rule.ends, Ends::After(_))).then_some(rule)
}

/// The zone moving between `standard` and `daylight` time every year, as a POSIX TZ rule; None
/// when either change isn't a weekday of a month every year from now on.
fn changing_zone(standard: &Observance, daylight: &Observance) -> Option<TimeZone> {
    let rule = format!(
        "{}{}{}{},{},{}",
        zone_name(standard.to),
        posix_offset(standard.to),
        zone_name(daylight.to),
        posix_offset(daylight.to),
        posix_change(daylight)?,
        posix_change(standard)?,
    );
    TimeZone::posix(&rule).ok()
}

/// When an observance starts each year, as POSIX writes it: `M3.5.0/02:00:00`, the last (5)
/// Sunday (0) of March at two on the clocks it ends. None unless its rule is one weekday of one
/// month, forever.
fn posix_change(observance: &Observance) -> Option<String> {
    let rule = observance.rule.as_ref()?;
    let only_by_month_and_weekday =
        rule.weeks.is_empty() && rule.year_days.is_empty() && rule.month_days.is_empty() && rule.positions.is_empty();
    let ([month], [weekday]) = (rule.months.as_slice(), rule.weekdays.as_slice()) else { return None };
    if rule.ends != Ends::Never || !only_by_month_and_weekday {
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
