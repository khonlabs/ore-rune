//! Where a series' rules put its instances: from its first one on, by the day or by the clock of
//! the zone it counts in, up to where a rule ends.

use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::repeat::ending_with;
use crate::rule::{Dates, Ends, Rule, Until};
use crate::time::{InstanceStart, Window, add_days, instant};

/// How a series counts: from its first instance, by the day or by the clock of its zone.
#[derive(Clone, Debug)]
pub(super) struct Series {
    pub(super) first: InstanceStart,
    /// The first instance on the series' clock, an all-day one's at midnight.
    pub(super) local: DateTime,
    pub(super) zone: TimeZone,
}

impl Series {
    pub(super) fn new(first: InstanceStart, zone: &TimeZone) -> Self {
        let local = match first {
            InstanceStart::Day(day) => day.to_datetime(Time::midnight()),
            InstanceStart::At(at) => zone.to_datetime(at),
        };
        Self { first, local, zone: zone.clone() }
    }

    pub(super) fn is_all_day(&self) -> bool {
        matches!(self.first, InstanceStart::Day(_))
    }

    /// The day of its first instance.
    pub(super) fn first_day(&self) -> Date {
        self.local.date()
    }

    /// The instance a rule puts on `day`, at the series' time of day.
    pub(super) fn on(&self, day: Date) -> InstanceStart {
        match self.first {
            first if day == self.first_day() => first,
            InstanceStart::Day(_) => InstanceStart::Day(day),
            InstanceStart::At(_) => InstanceStart::At(instant(day.to_datetime(self.local.time()), &self.zone)),
        }
    }

    /// The day `start` is on.
    pub(super) fn day_of(&self, start: InstanceStart) -> Date {
        match start {
            InstanceStart::Day(day) => day,
            InstanceStart::At(at) => self.zone.to_datetime(at).date(),
        }
    }

    /// The instance a date written in the series' lines names: a day alone, in a timed series, that
    /// day's.
    pub(super) fn named_by(&self, date: InstanceStart) -> InstanceStart {
        match date {
            InstanceStart::Day(day) => self.on(day),
            InstanceStart::At(_) => date,
        }
    }

    /// The instances `rule` puts on `dates`, those it gives, that start in `within`; in order.
    pub(super) fn placed(&self, rule: &Rule, dates: Dates<'_>, within: Window) -> impl Iterator<Item = InstanceStart> {
        let from = self.zone.to_datetime(within.start).date();
        dates
            .skip_to(from)
            .skip_while(move |&day| day < from)
            .map(move |day| self.on(day))
            .take_while(move |start| start.first_moment(&self.zone) < within.end && self.reaches(rule, *start))
            .filter(move |start| start.first_moment(&self.zone) >= within.start)
    }

    /// Whether `rule` still goes on at `start`: it ends no sooner. A count is for [`Rule::dates`] to
    /// keep to.
    pub(super) fn reaches(&self, rule: &Rule, start: InstanceStart) -> bool {
        let Ends::On(until) = rule.ends else { return true };
        match (until, start) {
            (Until::Date(last), _) => self.day_of(start) <= last,
            (Until::At(last), InstanceStart::At(at)) => at <= last,
            (Until::At(last), InstanceStart::Day(day)) => day <= whole_day(last, &self.zone),
            (Until::Local(last), InstanceStart::At(at)) => at <= instant(last, &self.zone),
            (Until::Local(last), InstanceStart::Day(day)) => day <= last.date(),
        }
    }

    /// The first instance `rule` puts at `start` or after it, if it still goes on by then.
    pub(super) fn next_from(&self, rule: &Rule, start: InstanceStart) -> Option<InstanceStart> {
        let mut instances = rule.dates(self.first_day()).skip_to(self.day_of(start)).map(|day| self.on(day));
        instances.find(|&instance| instance >= start).filter(|&instance| self.reaches(rule, instance))
    }

    /// The last day `rule` lets the series have an instance on, when it ends on a day or at a
    /// moment.
    pub(super) fn last_day(&self, rule: &Rule) -> Option<Date> {
        let day = match rule.ends {
            Ends::Never | Ends::After(_) => return None,
            Ends::On(Until::At(at)) if self.is_all_day() => whole_day(at, &self.zone),
            Ends::On(until) => until.day(&self.zone),
        };
        // It may end earlier in that day than the series' time of day.
        Some(if self.reaches(rule, self.on(day)) { day } else { add_days(day, -1) })
    }

    /// Whether a series starting at `start` is at this one's time of day. An instance the clocks put
    /// after the hour they skip isn't.
    pub(super) fn is_on_time(&self, start: InstanceStart) -> bool {
        match start {
            InstanceStart::Day(_) => true,
            InstanceStart::At(at) => self.zone.to_datetime(at).time() == self.local.time(),
        }
    }

    /// The end of a rule of the series whose last day is `day`.
    pub(super) fn ending_with(&self, day: Date) -> Ends {
        ending_with(day, self.is_all_day(), &self.zone)
    }
}

/// The day a moment stands for in the lines of an all-day series counting in `zone`, where some
/// calendars write one: midnight in UTC is that day, wherever the series is; any other moment is
/// the day on the zone's clock.
pub(super) fn whole_day(at: Timestamp, zone: &TimeZone) -> Date {
    const DAY: i64 = SignedDuration::from_hours(24).as_secs();
    let zone = if at.as_second().rem_euclid(DAY) == 0 { &TimeZone::UTC } else { zone };
    zone.to_datetime(at).date()
}
