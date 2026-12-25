//! How an event repeats: an RFC 5545 recurrence rule (`RRULE`), the part of it calendars write.
//! A rule repeats by the day, week, month or year, every `interval` of them, picking dates by
//! weekday, day of the month, month, day of the year, week of the year and position in the set it
//! picked, until a count or a last day. Rules that repeat within a day (by the hour, minute or
//! second) are refused: no calendar Ore talks to writes them for people.
//!
//! [`Rule::dates`] gives the dates a rule repeats on; times of day and time zones are the event's.

use std::fmt;
use std::str::FromStr;

use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::TimeZone;

mod expand;

pub use expand::Dates;

/// How often a rule repeats, before its `interval`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// A weekday a rule picks: every one in its period, or the `nth` of its month or year (1 the
/// first, -1 the last).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NthWeekday {
    pub nth: Option<i8>,
    pub weekday: Weekday,
}

impl NthWeekday {
    /// Every `weekday`.
    pub fn every(weekday: Weekday) -> Self {
        Self { nth: None, weekday }
    }

    /// The `nth` `weekday` of the month or year.
    pub fn nth(nth: i8, weekday: Weekday) -> Self {
        Self { nth: Some(nth), weekday }
    }
}

/// When a rule stops repeating.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ends {
    Never,
    /// After this many occurrences, the first included.
    After(u32),
    /// With the last occurrence that starts on or before this.
    On(Until),
}

/// The last moment a rule repeats at, as rules write it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Until {
    /// A day: the rule of an all-day event.
    Date(Date),
    /// An instant: the rule of a timed event.
    At(Timestamp),
    /// A wall-clock time in the event's own time zone, which some calendars write instead of an
    /// instant.
    Local(DateTime),
}

impl Until {
    /// The day it is on, an instant's on the clock of `zone`.
    pub fn day(self, zone: &TimeZone) -> Date {
        match self {
            Self::Date(day) => day,
            Self::At(at) => zone.to_datetime(at).date(),
            Self::Local(at) => at.date(),
        }
    }
}

/// An RFC 5545 recurrence rule.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Rule {
    pub frequency: Frequency,
    /// Every how many days, weeks, months or years: at least 1.
    pub interval: u32,
    pub ends: Ends,
    /// `BYMONTH`: the months it repeats in, 1 to 12.
    pub months: Vec<i8>,
    /// `BYWEEKNO`: the weeks of the year, 1 to 53 or -53 to -1 from its end.
    pub weeks: Vec<i8>,
    /// `BYYEARDAY`: the days of the year, 1 to 366 or -366 to -1 from its end.
    pub year_days: Vec<i16>,
    /// `BYMONTHDAY`: the days of the month, 1 to 31 or -31 to -1 from its end.
    pub month_days: Vec<i8>,
    /// `BYDAY`: the weekdays.
    pub weekdays: Vec<NthWeekday>,
    /// `BYSETPOS`: which of the dates each period picked, 1 to 366 or -366 to -1 from its end.
    pub positions: Vec<i16>,
    /// `WKST`: the day weeks start on, for weekly rules every other week or more, and weeks of
    /// the year.
    pub week_start: Weekday,
}

impl Rule {
    /// Repeats every `interval` of `frequency`, picking the dates the event's start says, forever.
    pub fn new(frequency: Frequency, interval: u32) -> Self {
        Self {
            frequency,
            interval: interval.max(1),
            ends: Ends::Never,
            months: Vec::new(),
            weeks: Vec::new(),
            year_days: Vec::new(),
            month_days: Vec::new(),
            weekdays: Vec::new(),
            positions: Vec::new(),
            week_start: Weekday::Monday,
        }
    }

    /// The dates this rule repeats on for an event that starts on `start`: `start` first, then
    /// every later date it picks, in order, each once. A count is kept to; a last day isn't, as
    /// only the event knows the time of day each date starts at.
    pub fn dates(&self, start: Date) -> Dates<'_> {
        Dates::new(self, start, true)
    }

    /// The dates this rule picks from `start` on, the start among them only when the rule picks
    /// it: what a rule that takes dates out of a series (`EXRULE`) takes out.
    pub fn picked_dates(&self, start: Date) -> Dates<'_> {
        Dates::new(self, start, false)
    }

    /// Whether which dates it picks hangs on the day it starts from, not on the calendar alone: it
    /// counts its dates or the periods between them from that day, or takes its own day from it.
    pub fn counts_from_its_start(&self) -> bool {
        let names_its_days = match self.frequency {
            Frequency::Daily => true,
            Frequency::Weekly => !self.weekdays.is_empty(),
            Frequency::Monthly | Frequency::Yearly => {
                !(self.weekdays.is_empty() && self.month_days.is_empty() && self.year_days.is_empty())
                    && !self.leaves_out_its_month()
            }
        };
        self.interval > 1 || matches!(self.ends, Ends::After(_)) || !names_its_days
    }

    /// Whether it repeats every year on days of a month it doesn't name: that of its start.
    /// `FREQ=YEARLY;BYMONTHDAY=25` is the 25th of every month as RFC 5545 has it, but calendars write
    /// it for a birthday, and Google Calendar, which hands such rules on as they came, shows it once a
    /// year.
    pub(crate) fn leaves_out_its_month(&self) -> bool {
        self.frequency == Frequency::Yearly
            && !self.month_days.is_empty()
            && self.months.is_empty()
            && self.weeks.is_empty()
            && self.year_days.is_empty()
            && self.weekdays.is_empty()
    }
}

/// Why a recurrence rule can't be read, in a few words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadRule(pub String);

impl fmt::Display for BadRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BadRule {}

fn bad(why: impl Into<String>) -> BadRule {
    BadRule(why.into())
}

impl FromStr for Rule {
    type Err = BadRule;

    /// Reads a rule as RFC 5545 writes it, with or without its `RRULE:` name: `FREQ=WEEKLY;BYDAY=MO`.
    fn from_str(written: &str) -> Result<Self, BadRule> {
        let written = written.trim();
        let value = match written.split_once(':') {
            Some((name, value)) if name.eq_ignore_ascii_case("RRULE") => value,
            Some(_) => return Err(bad("not a recurrence rule")),
            None => written,
        };
        let mut frequency = None;
        let mut rule = Self::new(Frequency::Daily, 1);
        let mut count = None;
        let mut until = None;
        for part in value.split(';').filter(|part| !part.is_empty()) {
            let (name, value) = part.split_once('=').ok_or_else(|| bad(format!("“{part}” has no value")))?;
            match name.to_ascii_uppercase().as_str() {
                "FREQ" => frequency = Some(read_frequency(value)?),
                "INTERVAL" => rule.interval = read_number(value, 1..=i64::from(u32::MAX), name)?,
                "COUNT" => count = Some(read_number(value, 1..=i64::from(u32::MAX), name)?),
                "UNTIL" => until = Some(read_until(value)?),
                "BYMONTH" => rule.months = read_list(value, |v| read_number(v, 1..=12, name))?,
                "BYWEEKNO" => rule.weeks = read_list(value, |v| read_signed(v, 53, name))?,
                "BYYEARDAY" => rule.year_days = read_list(value, |v| read_signed(v, 366, name))?,
                "BYMONTHDAY" => rule.month_days = read_list(value, |v| read_signed(v, 31, name))?,
                "BYDAY" => rule.weekdays = read_list(value, read_nth_weekday)?,
                "BYSETPOS" => rule.positions = read_list(value, |v| read_signed(v, 366, name))?,
                "WKST" => rule.week_start = read_weekday(value)?,
                "BYHOUR" | "BYMINUTE" | "BYSECOND" => return Err(bad("it repeats within a day")),
                // RFC 5545 asks readers to keep to what they know; a calendar's own part changes nothing.
                _ if name.len() > 2 && name.as_bytes()[..2].eq_ignore_ascii_case(b"X-") => {}
                _ => return Err(bad(format!("“{name}” isn’t a part of a recurrence rule"))),
            }
        }
        rule.frequency = frequency.ok_or_else(|| bad("it says not how often it repeats"))?;
        rule.ends = match (count, until) {
            (None, None) => Ends::Never,
            (Some(count), None) => Ends::After(count),
            (None, Some(until)) => Ends::On(until),
            (Some(_), Some(_)) => return Err(bad("it ends both after a count and on a day")),
        };
        if rule.frequency != Frequency::Yearly && !rule.weeks.is_empty() {
            return Err(bad("only a yearly rule repeats by week of the year"));
        }
        if rule.frequency != Frequency::Yearly && !rule.year_days.is_empty() {
            return Err(bad("only a yearly rule repeats by day of the year"));
        }
        if rule.frequency == Frequency::Weekly && !rule.month_days.is_empty() {
            return Err(bad("a weekly rule can’t repeat by day of the month"));
        }
        let ordinal_allowed = matches!(rule.frequency, Frequency::Monthly | Frequency::Yearly) && rule.weeks.is_empty();
        if !ordinal_allowed && rule.weekdays.iter().any(|day| day.nth.is_some()) {
            return Err(bad("only a monthly or yearly rule picks the nth weekday"));
        }
        Ok(rule)
    }
}

impl fmt::Display for Rule {
    /// The rule as RFC 5545 writes it, without its `RRULE:` name, its parts in a fixed order.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let frequency = match self.frequency {
            Frequency::Daily => "DAILY",
            Frequency::Weekly => "WEEKLY",
            Frequency::Monthly => "MONTHLY",
            Frequency::Yearly => "YEARLY",
        };
        write!(f, "FREQ={frequency}")?;
        if self.interval > 1 {
            write!(f, ";INTERVAL={}", self.interval)?;
        }
        match self.ends {
            Ends::Never => {}
            Ends::After(count) => write!(f, ";COUNT={count}")?,
            Ends::On(Until::Date(date)) => write!(f, ";UNTIL={}", date.strftime("%Y%m%d"))?,
            Ends::On(Until::At(at)) => write!(f, ";UNTIL={}", at.strftime("%Y%m%dT%H%M%SZ"))?,
            Ends::On(Until::Local(at)) => write!(f, ";UNTIL={}", at.strftime("%Y%m%dT%H%M%S"))?,
        }
        write_list(f, "BYMONTH", &self.months)?;
        write_list(f, "BYWEEKNO", &self.weeks)?;
        write_list(f, "BYYEARDAY", &self.year_days)?;
        write_list(f, "BYMONTHDAY", &self.month_days)?;
        let weekdays: Vec<String> = self
            .weekdays
            .iter()
            .map(|day| {
                format!("{}{}", day.nth.map(|nth| nth.to_string()).unwrap_or_default(), weekday_code(day.weekday))
            })
            .collect();
        write_list(f, "BYDAY", &weekdays)?;
        write_list(f, "BYSETPOS", &self.positions)?;
        if self.week_start != Weekday::Monday {
            write!(f, ";WKST={}", weekday_code(self.week_start))?;
        }
        Ok(())
    }
}

fn write_list<T: fmt::Display>(f: &mut fmt::Formatter<'_>, name: &str, values: &[T]) -> fmt::Result {
    let Some((first, rest)) = values.split_first() else { return Ok(()) };
    write!(f, ";{name}={first}")?;
    rest.iter().try_for_each(|value| write!(f, ",{value}"))
}

fn read_frequency(value: &str) -> Result<Frequency, BadRule> {
    match value.to_ascii_uppercase().as_str() {
        "DAILY" => Ok(Frequency::Daily),
        "WEEKLY" => Ok(Frequency::Weekly),
        "MONTHLY" => Ok(Frequency::Monthly),
        "YEARLY" => Ok(Frequency::Yearly),
        "HOURLY" | "MINUTELY" | "SECONDLY" => Err(bad("it repeats within a day")),
        _ => Err(bad(format!("“{value}” isn’t how often a rule repeats"))),
    }
}

fn read_list<T>(value: &str, read: impl Fn(&str) -> Result<T, BadRule>) -> Result<Vec<T>, BadRule> {
    value.split(',').map(|item| read(item.trim())).collect()
}

/// A whole number in `range`, for the part called `name`.
fn read_number<T: TryFrom<i64>>(value: &str, range: std::ops::RangeInclusive<i64>, name: &str) -> Result<T, BadRule> {
    let number = value.parse::<i64>().ok().filter(|number| range.contains(number));
    number.and_then(|number| T::try_from(number).ok()).ok_or_else(|| bad(format!("{name} can’t be “{value}”")))
}

/// A number from 1 to `most`, or from `-most` to -1 counting from the end.
fn read_signed<T: TryFrom<i64>>(value: &str, most: i64, name: &str) -> Result<T, BadRule> {
    let number: i64 = read_number(value, -most..=most, name)?;
    if number == 0 {
        return Err(bad(format!("{name} can’t be 0")));
    }
    T::try_from(number).map_err(|_| bad(format!("{name} can’t be “{value}”")))
}

fn read_nth_weekday(value: &str) -> Result<NthWeekday, BadRule> {
    let split = value.len().saturating_sub(2);
    let (nth, code) = value.split_at_checked(split).ok_or_else(|| bad(format!("“{value}” isn’t a weekday")))?;
    let weekday = read_weekday(code)?;
    if nth.is_empty() {
        return Ok(NthWeekday::every(weekday));
    }
    let nth = nth.strip_prefix('+').unwrap_or(nth);
    Ok(NthWeekday::nth(read_signed(nth, 53, "BYDAY")?, weekday))
}

fn read_weekday(code: &str) -> Result<Weekday, BadRule> {
    WEEKDAYS
        .iter()
        .find(|(_, written)| written.eq_ignore_ascii_case(code))
        .map(|&(weekday, _)| weekday)
        .ok_or_else(|| bad(format!("“{code}” isn’t a weekday")))
}

fn read_until(value: &str) -> Result<Until, BadRule> {
    let unreadable = || bad(format!("UNTIL can’t be “{value}”"));
    if let Some(utc) = value.strip_suffix(['Z', 'z']) {
        let at = DateTime::strptime("%Y%m%dT%H%M%S", utc).map_err(|_| unreadable())?;
        return at.to_zoned(TimeZone::UTC).map(|at| Until::At(at.timestamp())).map_err(|_| unreadable());
    }
    if value.len() == 8 {
        return Date::strptime("%Y%m%d", value).map(Until::Date).map_err(|_| unreadable());
    }
    DateTime::strptime("%Y%m%dT%H%M%S", value).map(Until::Local).map_err(|_| unreadable())
}

/// The weekdays as rules write them.
const WEEKDAYS: [(Weekday, &str); 7] = [
    (Weekday::Monday, "MO"),
    (Weekday::Tuesday, "TU"),
    (Weekday::Wednesday, "WE"),
    (Weekday::Thursday, "TH"),
    (Weekday::Friday, "FR"),
    (Weekday::Saturday, "SA"),
    (Weekday::Sunday, "SU"),
];

fn weekday_code(weekday: Weekday) -> &'static str {
    WEEKDAYS.iter().find(|(day, _)| *day == weekday).map_or("MO", |(_, code)| code)
}

#[cfg(test)]
mod tests;
