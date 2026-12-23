//! A repeat of the person's own, as a sheet builds it: every so many days, weeks, months or years;
//! the weekdays a weekly one falls on, and whether a monthly one keeps its first day's date or its
//! weekday; and when it stops. Read from the rule a series has, it writes a rule back for the
//! event's first day: what it can't show of the rule it read ("the last weekday of the month") stays
//! until the person chooses other days, so a rule read and written back is the same rule.

use jiff::Span;
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;

use super::{ending_with, place_in_month};
use crate::describe::{describe, ordinal, weekday_name};
use crate::rule::{Ends, Frequency, NthWeekday, Rule, Until};

/// Which of its first day's days a monthly repeat keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonthlyOn {
    /// The date: the 29th.
    Date,
    /// The weekday and its place in the month: the last Tuesday.
    Weekday,
}

impl MonthlyOn {
    /// How a sheet offers it for a series whose first day is `start`: "On day 29", "On the last
    /// Tuesday".
    pub fn label(self, start: Date) -> String {
        match self {
            Self::Date => format!("On day {}", start.day()),
            Self::Weekday => format!("On the {} {}", ordinal(place_in_month(start)), weekday_name(start.weekday())),
        }
    }
}

/// When a repeat of the person's own stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Never,
    /// On the day it holds as its last.
    OnDate,
    /// After the number of times it holds.
    AfterTimes,
}

/// A repeat as the person builds it. The last day and the number of times are kept while another
/// way of stopping is chosen, so switching back finds them as they were.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomRepeat {
    pub frequency: Frequency,
    pub monthly_on: MonthlyOn,
    pub stop: Stop,
    every: u32,
    /// The weekdays a weekly repeat falls on, from its week start on; never none.
    weekdays: Vec<Weekday>,
    /// The day its weeks start on (`WKST`), which says which weeks one every other week or more
    /// falls in: the series' own, kept as it was; a new repeat's, the day the person's weeks start.
    week_start: Weekday,
    until: Date,
    times: u32,
    /// The rule it was read from, and the first day of the series that has it.
    read: Option<(Rule, Date)>,
}

impl CustomRepeat {
    /// The most days, weeks, months or years between two of its events.
    pub const MOST_EVERY: u32 = 999;
    /// The most times it can happen when it stops after a number.
    pub const MOST_TIMES: u32 = 999;
    /// How many times it happens when the person first chooses to stop after a number.
    const FIRST_TIMES: u32 = 10;

    /// The repeat `rule` makes for a series whose first day is `start`, its last day read in
    /// `zone`; with no rule, weekly on `start`'s weekday, its weeks starting on `week_start`, the
    /// day the person's do.
    pub fn of(rule: Option<&Rule>, start: Date, week_start: Weekday, zone: &TimeZone) -> Self {
        let first = Self {
            frequency: Frequency::Weekly,
            monthly_on: MonthlyOn::Date,
            stop: Stop::Never,
            every: 1,
            weekdays: vec![start.weekday()],
            week_start,
            until: start.checked_add(Span::new().months(3)).unwrap_or(start),
            times: Self::FIRST_TIMES,
            read: None,
        };
        let Some(rule) = rule else { return first };
        let mut weekdays: Vec<Weekday> =
            rule.weekdays.iter().filter(|day| day.nth.is_none()).map(|day| day.weekday).collect();
        weekdays.sort_by_key(|day| day.since(rule.week_start));
        weekdays.dedup();
        let (stop, until, times) = match rule.ends {
            Ends::Never => (Stop::Never, first.until, first.times),
            Ends::After(times) => (Stop::AfterTimes, first.until, times),
            Ends::On(until) => (Stop::OnDate, until.day(zone), first.times),
        };
        Self {
            frequency: rule.frequency,
            monthly_on: match rule.weekdays.iter().any(|day| day.nth.is_some()) {
                true => MonthlyOn::Weekday,
                false => MonthlyOn::Date,
            },
            stop,
            every: rule.interval,
            weekdays: if weekdays.is_empty() { first.weekdays } else { weekdays },
            week_start: rule.week_start,
            until,
            times,
            read: Some((rule.clone(), start)),
        }
    }

    /// Every how many days, weeks, months or years it happens.
    pub fn every(&self) -> u32 {
        self.every
    }

    pub fn set_every(&mut self, every: u32) {
        self.every = every.clamp(1, Self::MOST_EVERY);
    }

    /// Whether a weekly repeat falls on `weekday`.
    pub fn falls_on(&self, weekday: Weekday) -> bool {
        self.weekdays.contains(&weekday)
    }

    /// Makes a weekly repeat fall on `weekday`, or no longer; the last day it falls on stays.
    pub fn toggle(&mut self, weekday: Weekday) {
        match self.weekdays.iter().position(|&day| day == weekday) {
            Some(_) if self.weekdays.len() == 1 => {}
            Some(at) => {
                self.weekdays.remove(at);
            }
            None => {
                self.weekdays.push(weekday);
                let week_start = self.week_start;
                self.weekdays.sort_by_key(|day| day.since(week_start));
            }
        }
    }

    /// The last day it may happen on, when it stops on a date.
    pub fn until(&self) -> Date {
        self.until
    }

    pub fn set_until(&mut self, until: Date) {
        self.until = until;
    }

    /// How many times it happens, when it stops after a number.
    pub fn times(&self) -> u32 {
        self.times
    }

    pub fn set_times(&mut self, times: u32) {
        self.times = times.clamp(1, Self::MOST_TIMES);
    }

    /// The repeat in words, for a series whose first day is `start`: "Every 2 weeks on Monday and
    /// Wednesday, 6 times".
    pub fn words(&self, start: Date) -> String {
        // Written as an all-day series' rule, its last day is a day on any clock.
        describe(&self.rule(start, true, &TimeZone::UTC), start, &TimeZone::UTC)
    }

    /// The rule for a series whose first day is `start`: a monthly one on that day's date or
    /// weekday, a weekly one on the weekdays chosen, in weeks that start on its week start. A last
    /// day before `start` is `start`; a timed series stops at the end of it in `zone`. While the first
    /// day stays, so do the days and the end of the rule it was read from, as they were written,
    /// until the person chooses others.
    pub fn rule(&self, start: Date, all_day: bool, zone: &TimeZone) -> Rule {
        let mut rule = Rule { week_start: self.week_start, ..Rule::new(self.frequency, self.every) };
        match (self.frequency, self.monthly_on) {
            (Frequency::Weekly, _) => rule.weekdays = self.weekdays.iter().copied().map(NthWeekday::every).collect(),
            (Frequency::Monthly, MonthlyOn::Date) => rule.month_days = vec![start.day()],
            (Frequency::Monthly, MonthlyOn::Weekday) => {
                rule.weekdays = vec![NthWeekday::nth(place_in_month(start), start.weekday())];
            }
            (Frequency::Daily | Frequency::Yearly, _) => {}
        }
        rule.ends = match self.stop {
            Stop::Never => Ends::Never,
            Stop::AfterTimes => Ends::After(self.times),
            Stop::OnDate => ending_with(self.until.max(start), all_day, zone),
        };
        let Some((read, _)) = self.read.as_ref().filter(|(_, first)| *first == start) else { return rule };
        let as_read = Self::of(Some(read), start, self.week_start, zone);
        let ends = match read.ends {
            // A moment may end the rule before that day's instance.
            Ends::On(until) if self.ends_as(&as_read) && all_day == matches!(until, Until::Date(_)) => read.ends,
            _ => rule.ends,
        };
        if self.falls_as(&as_read) {
            Rule { interval: self.every, ends, ..read.clone() }
        } else {
            Rule { ends, ..rule }
        }
    }

    /// Whether it stops on the day `other` does.
    fn ends_as(&self, other: &Self) -> bool {
        (self.stop, self.until) == (Stop::OnDate, other.until)
    }

    /// Whether it falls on the days `other` does, as a sheet shows both.
    fn falls_as(&self, other: &Self) -> bool {
        self.frequency == other.frequency
            && match self.frequency {
                Frequency::Weekly => self.weekdays == other.weekdays,
                Frequency::Monthly => self.monthly_on == other.monthly_on,
                Frequency::Daily | Frequency::Yearly => true,
            }
    }
}

#[cfg(test)]
mod tests;
