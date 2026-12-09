//! A repeat of the person's own, as a sheet builds it: every so many days, weeks, months or years;
//! the weekdays a weekly one falls on, and whether a monthly one keeps its first day's date or its
//! weekday; and when it stops. Read from the rule a series has, it writes a rule back for the
//! event's first day.

use jiff::Span;
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;

use super::{last_moment, place_in_month};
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
}

impl CustomRepeat {
    /// The most days, weeks, months or years between two of its events.
    pub const MOST_EVERY: u32 = 99;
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
        };
        let Some(rule) = rule else { return first };
        let mut weekdays: Vec<Weekday> =
            rule.weekdays.iter().filter(|day| day.nth.is_none()).map(|day| day.weekday).collect();
        weekdays.sort_by_key(|day| day.since(rule.week_start));
        weekdays.dedup();
        let mut custom = Self {
            frequency: rule.frequency,
            monthly_on: match rule.weekdays.iter().any(|day| day.nth.is_some()) {
                true => MonthlyOn::Weekday,
                false => MonthlyOn::Date,
            },
            every: rule.interval.clamp(1, Self::MOST_EVERY),
            weekdays: if weekdays.is_empty() { first.weekdays.clone() } else { weekdays },
            week_start: rule.week_start,
            ..first
        };
        match rule.ends {
            Ends::Never => {}
            Ends::After(times) => {
                custom.stop = Stop::AfterTimes;
                custom.set_times(times);
            }
            Ends::On(until) => {
                custom.stop = Stop::OnDate;
                custom.until = match until {
                    Until::Date(day) => day,
                    Until::At(at) => zone.to_datetime(at).date(),
                    Until::Local(at) => at.date(),
                };
            }
        }
        custom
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
    /// day before `start` is `start`; a timed series stops at the end of it in `zone`, written as an
    /// instant, as Google Calendar writes it.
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
            Stop::OnDate => {
                let last = self.until.max(start);
                Ends::On(match all_day {
                    true => Until::Date(last),
                    false => Until::At(last_moment(last, zone)),
                })
            }
        };
        rule
    }
}

#[cfg(test)]
mod tests;
