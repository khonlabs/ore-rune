//! When events happen: whole days that are the same days wherever the person is, or moments
//! with the IANA time zone they were written in, which a series repeats in (its 09:00 stays
//! 09:00 across daylight saving).

use std::cmp::Ordering;
use std::fmt;
use std::sync::Arc;

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

/// A stretch of time from `start` up to, not including, `end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Window {
    pub start: Timestamp,
    pub end: Timestamp,
}

impl Window {
    /// From `start` to `end`, or no time at all at `start` when `end` comes first.
    pub fn new(start: Timestamp, end: Timestamp) -> Self {
        Self { start, end: end.max(start) }
    }

    /// From the midnight that starts `first` to the one that ends `last`, in `zone`.
    pub fn days(first: Date, last: Date, zone: &TimeZone) -> Self {
        let start = start_of(first, zone);
        Self::new(start, last.tomorrow().map_or(Timestamp::MAX, |next| start_of(next, zone)))
    }

    pub fn duration(&self) -> SignedDuration {
        self.end.duration_since(self.start)
    }

    pub fn contains(&self, at: Timestamp) -> bool {
        self.start <= at && at < self.end
    }

    /// Whether something from `start` to `end` happens in this window: one with no length happens
    /// at its start.
    pub fn touches(&self, start: Timestamp, end: Timestamp) -> bool {
        if end <= start { self.contains(start) } else { start < self.end && end > self.start }
    }
}

/// When an event happens.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum EventTime {
    /// Whole days, the same calendar days wherever the person is. `end` is the day after the last.
    AllDay { start: Date, end: Date },
    /// From `start` up to `end`. The zones are the IANA ones the event was written in; None where
    /// its calendar gave none.
    Timed { start: Timestamp, end: Timestamp, zone: Option<Arc<str>>, end_zone: Option<Arc<str>> },
}

impl EventTime {
    /// One whole day.
    pub fn day(day: Date) -> Self {
        Self::AllDay { start: day, end: day.tomorrow().unwrap_or(day) }
    }

    /// From `start` to `end`, written in `zone`.
    pub fn timed(start: Timestamp, end: Timestamp, zone: Option<&str>) -> Self {
        let zone = zone.map(Arc::from);
        Self::Timed { start, end, end_zone: zone.clone(), zone }
    }

    /// From `start` to `end`, written in the zones this is: none for whole days.
    pub(crate) fn retimed(&self, start: Timestamp, end: Timestamp) -> Self {
        let (zone, end_zone) = match self {
            Self::Timed { zone, end_zone, .. } => (zone.clone(), end_zone.clone()),
            Self::AllDay { .. } => (None, None),
        };
        Self::Timed { start, end, zone, end_zone }
    }

    /// From `start`, for so `long`, written in the zones this is.
    pub(crate) fn retimed_from(&self, start: Timestamp, long: SignedDuration) -> Self {
        self.retimed(start, start.saturating_add(long).unwrap_or(start))
    }

    pub fn is_all_day(&self) -> bool {
        matches!(self, Self::AllDay { .. })
    }

    /// The zone a timed series counts its instances in; None for whole days, or one written in a
    /// zone this machine doesn't know.
    pub fn zone(&self) -> Option<TimeZone> {
        match self {
            Self::Timed { zone: Some(zone), .. } => zone_named(zone),
            _ => None,
        }
    }

    /// The moments it covers, its days read in `zone` when it is all-day.
    pub fn window(&self, zone: &TimeZone) -> Window {
        match self {
            Self::AllDay { start, end } => Window::new(start_of(*start, zone), start_of((*end).max(*start), zone)),
            Self::Timed { start, end, .. } => Window::new(*start, *end),
        }
    }

    /// Where an instance of a series with this time starts by the series' rule.
    pub fn instance_start(&self) -> InstanceStart {
        match self {
            Self::AllDay { start, .. } => InstanceStart::Day(*start),
            Self::Timed { start, .. } => InstanceStart::At(*start),
        }
    }

    /// The days from its first to its end: at least one for whole days.
    fn length_in_days(start: Date, end: Date) -> i32 {
        days_between(start, end).max(1)
    }

    /// The same length, starting at `start`: an instance of the series this is the time of.
    /// `zone` is the one the series counts in, which places a day given for a timed series (at the
    /// series' time of day) and a moment given for an all-day one (on its day).
    pub fn moved_to(&self, start: InstanceStart, zone: &TimeZone) -> EventTime {
        match (self, start) {
            (Self::AllDay { start: from, end }, start) => {
                let day = match start {
                    InstanceStart::Day(day) => day,
                    InstanceStart::At(at) => zone.to_datetime(at).date(),
                };
                let days = Self::length_in_days(*from, *end);
                Self::AllDay { start: day, end: add_days(day, days) }
            }
            (Self::Timed { start: from, end, .. }, start) => {
                let at = match start {
                    InstanceStart::At(at) => at,
                    InstanceStart::Day(day) => instant(day.to_datetime(zone.to_datetime(*from).time()), zone),
                };
                self.retimed_from(at, end.duration_since(*from))
            }
        }
    }

    /// This time, a series' own, with the move that took `occurrence`, one of its instances, to
    /// `moved`: as many days on as the occurrence went, at the time of day it was given, on the clock
    /// the series counts in from then on, and as long. That clock is `moved`'s own zone where it has
    /// one, else `zone`, the one the series counted in: made 10:00 in London, a series that was at
    /// 09:00 in New York is at 10:00 in London all year, though the two change their clocks on
    /// different days.
    pub fn moved_by(&self, occurrence: &EventTime, moved: &EventTime, zone: &TimeZone) -> EventTime {
        let to_zone = moved.zone().unwrap_or_else(|| zone.clone());
        let days = days_between(occurrence.first_day(zone), moved.first_day(&to_zone));
        let day = add_days(self.first_day(zone), days);
        match moved {
            Self::AllDay { start, end } => {
                Self::AllDay { start: day, end: add_days(day, Self::length_in_days(*start, *end)) }
            }
            Self::Timed { start: to, end, zone: moved_zone, end_zone: moved_end_zone } => {
                let start = match (self, occurrence) {
                    // Only its end was moved: an instance put after a gap in the clocks says nothing of
                    // the series' time of day.
                    (Self::Timed { start, .. }, Self::Timed { start: from, .. }) if from == to && to_zone == *zone => {
                        *start
                    }
                    _ => instant(day.to_datetime(to_zone.to_datetime(*to).time()), &to_zone),
                };
                let (own_zone, own_end_zone) = match self {
                    Self::Timed { zone, end_zone, .. } => (zone.clone(), end_zone.clone()),
                    Self::AllDay { .. } => (None, None),
                };
                Self::Timed {
                    start,
                    end: start.saturating_add(end.duration_since(*to)).unwrap_or(start),
                    zone: moved_zone.clone().or(own_zone),
                    end_zone: moved_end_zone.clone().or(own_end_zone),
                }
            }
        }
    }

    /// It, written in `zone` when it says none.
    pub fn written_in(self, zone: &TimeZone) -> Self {
        match self {
            Self::Timed { start, end, zone: None, end_zone } => {
                let zone: Arc<str> = zone.iana_name().unwrap_or("UTC").into();
                Self::Timed { start, end, end_zone: end_zone.or_else(|| Some(zone.clone())), zone: Some(zone) }
            }
            written => written,
        }
    }

    /// The day it starts on, a moment's on the clock of `zone`.
    pub(crate) fn first_day(&self, zone: &TimeZone) -> Date {
        match self {
            Self::AllDay { start, .. } => *start,
            Self::Timed { start, .. } => zone.to_datetime(*start).date(),
        }
    }
}

/// Where one instance of a series begins by the series' own rule: a day for an all-day series, a
/// moment for a timed one. It names the instance even after the instance is moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InstanceStart {
    Day(Date),
    At(Timestamp),
}

impl InstanceStart {
    /// Its first moment, its day read in `zone` when it is one.
    pub fn first_moment(&self, zone: &TimeZone) -> Timestamp {
        match self {
            Self::Day(day) => start_of(*day, zone),
            Self::At(at) => *at,
        }
    }

    /// A stable text form, to keep and to look an instance up by: `20261026` or
    /// `20261026T020000Z`.
    pub fn key(&self) -> String {
        self.to_string()
    }

    /// The instance a [`key`](Self::key) names.
    pub fn from_key(key: &str) -> Option<Self> {
        if let Some(day) = basic_date(key) {
            return Some(Self::Day(day));
        }
        let (day, time) = key.strip_suffix('Z')?.split_once('T')?;
        let local = basic_date(day)?.to_datetime(basic_time(time)?);
        TimeZone::UTC.to_timestamp(local).ok().map(Self::At)
    }

    /// When it begins, for ordering a day among moments: a day at its midnight in UTC.
    fn moment_in_utc(&self) -> Timestamp {
        self.first_moment(&TimeZone::UTC)
    }
}

impl fmt::Display for InstanceStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Day(day) => write!(f, "{}", day.strftime("%Y%m%d")),
            Self::At(at) => write!(f, "{}", at.strftime("%Y%m%dT%H%M%SZ")),
        }
    }
}

impl Ord for InstanceStart {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Day(a), Self::Day(b)) => a.cmp(b),
            (Self::At(a), Self::At(b)) => a.cmp(b),
            // A day before a moment at its midnight, so two different starts never tie.
            (Self::Day(_), Self::At(_)) => self.moment_in_utc().cmp(&other.moment_in_utc()).then(Ordering::Less),
            (Self::At(_), Self::Day(_)) => self.moment_in_utc().cmp(&other.moment_in_utc()).then(Ordering::Greater),
        }
    }
}

impl PartialOrd for InstanceStart {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The zone an IANA name names, when this machine knows it.
pub fn zone_named(name: &str) -> Option<TimeZone> {
    TimeZone::get(name).ok()
}

/// The first moment of `day` in `zone`: its midnight, or the moment after the gap when the clocks
/// skip midnight there.
pub fn start_of(day: Date, zone: &TimeZone) -> Timestamp {
    instant(day.to_datetime(jiff::civil::Time::midnight()), zone)
}

/// The moment `local` is on the clocks of `zone`. A time the clocks skip is read after the gap,
/// and one they show twice as the first of the two, as calendars do.
pub fn instant(local: DateTime, zone: &TimeZone) -> Timestamp {
    zone.to_ambiguous_timestamp(local).compatible().unwrap_or(if local.year() < 0 {
        Timestamp::MIN
    } else {
        Timestamp::MAX
    })
}

/// So many `minutes` after `at`, as they pass; before it, when negative.
pub(crate) fn minutes_after(at: Timestamp, minutes: impl Into<i64>) -> Timestamp {
    at.saturating_add(SignedDuration::from_mins(minutes.into())).unwrap_or(at)
}

/// How many days after `from` `to` is, negative when it comes first.
pub(crate) fn days_between(from: Date, to: Date) -> i32 {
    from.until(to).map_or(0, |span| span.get_days())
}

/// `days` days after `day`, as far as there are days.
pub fn add_days(day: Date, days: i32) -> Date {
    day.checked_add(jiff::Span::new().days(days)).unwrap_or(if days < 0 { Date::MIN } else { Date::MAX })
}

/// A date written `20261026`.
pub(crate) fn basic_date(text: &str) -> Option<Date> {
    if text.len() != 8 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year = text[..4].parse().ok()?;
    let month = text[4..6].parse().ok()?;
    let day = text[6..].parse().ok()?;
    Date::new(year, month, day).ok()
}

/// A time of day written `020000`.
pub(crate) fn basic_time(text: &str) -> Option<jiff::civil::Time> {
    if text.len() != 6 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hour = text[..2].parse().ok()?;
    let minute = text[2..4].parse().ok()?;
    // A leap second is read as the second before it.
    let second = text[4..].parse::<i8>().ok()?.min(59);
    jiff::civil::Time::new(hour, minute, second, 0).ok()
}

#[cfg(test)]
mod tests;
