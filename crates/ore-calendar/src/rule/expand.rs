//! The dates a rule repeats on, read a period at a time: each day, week, month or year the rule
//! repeats in gives the dates it picks there (RFC 5545 §3.3.10: `BYxxx` parts that narrow the
//! period expand it, the others limit what it gave, then `BYSETPOS` picks among them).

use std::collections::VecDeque;

use jiff::Span;
use jiff::civil::{Date, Weekday};

use super::{Ends, Frequency, NthWeekday, Rule};
use crate::time::days_between;

/// How many years past the last date it gave, times the rule's interval, a rule may go without
/// giving another before it is taken to give none: a 29th of February on a chosen weekday comes
/// round after forty years at most (across a century that isn't a leap year).
const LONGEST_GAP_YEARS: i64 = 40;

/// The dates a rule repeats on, from an event's start: see [`Rule::dates`].
#[derive(Debug)]
pub struct Dates<'a> {
    rule: &'a Rule,
    start: Date,
    /// The first day of the period the start falls in.
    base: Date,
    /// The next period to read, counted in intervals from the base.
    next_period: i64,
    /// What the period read last picked and is still to give, in order.
    picked: VecDeque<Date>,
    /// How many dates were given, the start among them.
    given: u32,
    /// The last date given.
    last: Date,
    /// The start is given first whatever the rule picks, as for a series' own rule; otherwise only
    /// when the rule picks it, as for a rule that takes dates out of a series.
    start_counts: bool,
    done: bool,
}

impl<'a> Dates<'a> {
    pub(super) fn new(rule: &'a Rule, start: Date, start_counts: bool) -> Self {
        let base = match rule.frequency {
            Frequency::Daily => start,
            Frequency::Weekly => week_of(start, rule.week_start),
            Frequency::Monthly => start.first_of_month(),
            Frequency::Yearly => start.first_of_year(),
        };
        let picked = VecDeque::new();
        Self { rule, start, base, next_period: 0, picked, given: 0, last: start, start_counts, done: false }
    }

    /// Skips the periods that end before `from`: the dates a window starting then needs, without
    /// reading every period since the start. A rule that ends after a count reads them all, as
    /// only counting them says which is the last.
    pub fn skip_to(mut self, from: Date) -> Self {
        if from <= self.start || matches!(self.rule.ends, Ends::After(_)) || self.given > 0 {
            return self;
        }
        let units = match self.rule.frequency {
            Frequency::Daily => i64::from(days_between(self.base, from)),
            Frequency::Weekly => i64::from(days_between(self.base, from)) / 7,
            Frequency::Monthly => {
                (i64::from(from.year()) - i64::from(self.base.year())) * 12 + i64::from(from.month())
                    - i64::from(self.base.month())
            }
            Frequency::Yearly => i64::from(from.year()) - i64::from(self.base.year()),
        };
        // The period before the one `from` falls in, as a period may give dates after its first day.
        let period = units / i64::from(self.rule.interval) - 1;
        if let Some(first) = self.period(period).filter(|_| period > 0) {
            self.next_period = period;
            self.given = 1;
            self.last = first;
        }
        self
    }

    /// The first day of period `n`, or None past the last date there is.
    fn period(&self, n: i64) -> Option<Date> {
        let steps = n.checked_mul(i64::from(self.rule.interval))?;
        let span = match self.rule.frequency {
            Frequency::Daily => Span::new().try_days(steps).ok()?,
            Frequency::Weekly => Span::new().try_weeks(steps).ok()?,
            Frequency::Monthly => Span::new().try_months(steps).ok()?,
            Frequency::Yearly => Span::new().try_years(steps).ok()?,
        };
        self.base.checked_add(span).ok()
    }

    /// Whether `period` starts so long after the last date given that the rule gives no more.
    fn gave_up_at(&self, period: Date) -> bool {
        let years = LONGEST_GAP_YEARS.saturating_mul(i64::from(self.rule.interval));
        let limit = Span::new().try_years(years.min(9_999)).ok().and_then(|span| self.last.checked_add(span).ok());
        limit.is_some_and(|limit| period > limit)
    }
}

impl Iterator for Dates<'_> {
    type Item = Date;

    fn next(&mut self) -> Option<Date> {
        if self.done {
            return None;
        }
        if self.given == 0 && self.start_counts {
            self.given = 1;
            return Some(self.start);
        }
        loop {
            if let Ends::After(count) = self.rule.ends
                && self.given >= count
            {
                self.done = true;
                return None;
            }
            if let Some(date) = self.picked.pop_front() {
                let given_already = self.start_counts && date == self.start;
                if date < self.start || given_already {
                    continue;
                }
                self.given += 1;
                self.last = date;
                return Some(date);
            }
            let Some(period) = self.period(self.next_period).filter(|&period| !self.gave_up_at(period)) else {
                self.done = true;
                return None;
            };
            self.next_period += 1;
            self.picked = picked(self.rule, self.start, period).into();
        }
    }
}

/// What `rule`, for an event that starts on `start`, picks in the period that begins on `first`,
/// in order, each once.
fn picked(rule: &Rule, start: Date, first: Date) -> Vec<Date> {
    let mut dates = match rule.frequency {
        Frequency::Daily => {
            let keeps = in_months(rule, first)
                && in_month_days(rule, first)
                && (rule.weekdays.is_empty() || rule.weekdays.iter().any(|day| day.weekday == first.weekday()));
            if keeps { vec![first] } else { Vec::new() }
        }
        Frequency::Weekly => {
            let weekdays = weekdays_or_start(rule, start);
            days(first, 7).filter(|&date| in_months(rule, date) && weekdays.contains(&date.weekday())).collect()
        }
        Frequency::Monthly if in_months(rule, first) => in_month(rule, start, first),
        Frequency::Monthly => Vec::new(),
        Frequency::Yearly => in_year(rule, start, first),
    };
    dates.sort_unstable();
    dates.dedup();
    at_positions(&rule.positions, dates)
}

/// What a monthly rule, or a yearly one by weekday and month, picks in the month that begins on
/// `first`.
fn in_month(rule: &Rule, start: Date, first: Date) -> Vec<Date> {
    if !rule.month_days.is_empty() {
        let days = rule.month_days.iter().filter_map(|&day| month_day(first, day));
        return days.filter(|&date| weekday_in(rule, date, Scope::Month)).collect();
    }
    if !rule.weekdays.is_empty() {
        return rule.weekdays.iter().flat_map(|&day| weekdays_within(first, first.last_of_month(), day)).collect();
    }
    month_day(first, start.day()).into_iter().collect()
}

/// What a yearly rule picks in the year that begins on `first`: the days its narrowest part names,
/// those of them its other parts allow.
fn in_year(rule: &Rule, start: Date, first: Date) -> Vec<Date> {
    let every_month = move || (1..=12).filter_map(move |month| Date::new(first.year(), month, 1).ok());
    let named: Vec<Date> = if !rule.weeks.is_empty() {
        let weeks = rule.weeks.iter().filter_map(|&week| week_of_year(first.year(), week, rule.week_start));
        let any_day = !(rule.weekdays.is_empty() && rule.month_days.is_empty() && rule.year_days.is_empty());
        weeks.flat_map(|day| days(day, 7)).filter(|date| any_day || date.weekday() == start.weekday()).collect()
    } else if !rule.year_days.is_empty() {
        rule.year_days.iter().filter_map(|&day| year_day(first, day)).collect()
    } else if !rule.month_days.is_empty() {
        let months = every_month().filter(|month| !rule.leaves_out_its_month() || month.month() == start.month());
        months.flat_map(|month| rule.month_days.iter().filter_map(move |&day| month_day(month, day))).collect()
    } else if !rule.weekdays.is_empty() && rule.months.is_empty() {
        rule.weekdays.iter().flat_map(|&day| weekdays_within(first, first.last_of_year(), day)).collect()
    } else if !rule.weekdays.is_empty() {
        let months = every_month().filter(|&month| in_months(rule, month));
        months.flat_map(|month| in_month(rule, start, month)).collect()
    } else if !rule.months.is_empty() {
        every_month().filter_map(|month| month_day(month, start.day())).collect()
    } else {
        Date::new(first.year(), start.month(), start.day()).into_iter().collect()
    };
    let scope = if rule.months.is_empty() { Scope::Year } else { Scope::Month };
    named
        .into_iter()
        .filter(|&date| {
            in_months(rule, date)
                && in_year_days(rule, date)
                && in_month_days(rule, date)
                && weekday_in(rule, date, scope)
        })
        .collect()
}

/// Where a weekday's `nth` counts from: its month or its year.
#[derive(Clone, Copy)]
enum Scope {
    Month,
    Year,
}

/// Whether `date` is one of the rule's weekdays, the nth counted in `scope`; any day when it names
/// none.
fn weekday_in(rule: &Rule, date: Date, scope: Scope) -> bool {
    rule.weekdays.is_empty()
        || rule.weekdays.iter().any(|&day| {
            let (first, last) = match scope {
                Scope::Month => (date.first_of_month(), date.last_of_month()),
                Scope::Year => (date.first_of_year(), date.last_of_year()),
            };
            day.weekday == date.weekday() && (day.nth.is_none() || weekdays_within(first, last, day).contains(&date))
        })
}

/// The rule's weekdays, or the start's when it names none.
fn weekdays_or_start(rule: &Rule, start: Date) -> Vec<Weekday> {
    if rule.weekdays.is_empty() { vec![start.weekday()] } else { rule.weekdays.iter().map(|day| day.weekday).collect() }
}

fn in_months(rule: &Rule, date: Date) -> bool {
    rule.months.is_empty() || rule.months.contains(&date.month())
}

fn in_month_days(rule: &Rule, date: Date) -> bool {
    rule.month_days.is_empty() || rule.month_days.iter().any(|&day| month_day(date.first_of_month(), day) == Some(date))
}

fn in_year_days(rule: &Rule, date: Date) -> bool {
    rule.year_days.is_empty() || rule.year_days.iter().any(|&day| year_day(date.first_of_year(), day) == Some(date))
}

/// Day `day` of the month that begins on `first`, counted from its end when negative; None when
/// the month has no such day.
fn month_day(first: Date, day: i8) -> Option<Date> {
    let length = first.days_in_month();
    let day = if day < 0 { length + day + 1 } else { day };
    (1..=length).contains(&day).then(|| first.with().day(day).build().ok()).flatten()
}

/// Day `day` of the year that begins on `first`, counted from its end when negative.
fn year_day(first: Date, day: i16) -> Option<Date> {
    let length = first.days_in_year();
    let day = if day < 0 { length + day + 1 } else { day };
    (1..=length).contains(&day).then(|| first.with().day_of_year(day).build().ok()).flatten()
}

/// The dates from `first` to `last` that are `day`: every one, or its nth from either end.
fn weekdays_within(first: Date, last: Date, day: NthWeekday) -> Vec<Date> {
    let offset = (day.weekday.to_monday_zero_offset() - first.weekday().to_monday_zero_offset()).rem_euclid(7);
    let every =
        days(first, i64::from(days_between(first, last)) + 1).skip(usize::try_from(offset).unwrap_or(0)).step_by(7);
    match day.nth {
        None => every.collect(),
        Some(nth) => {
            let all: Vec<Date> = every.collect();
            let at =
                if nth > 0 { usize::try_from(nth - 1).ok() } else { all.len().checked_sub(nth.unsigned_abs().into()) };
            at.and_then(|at| all.get(at).copied()).into_iter().collect()
        }
    }
}

/// The first day of week `week` of `year`, weeks starting on `week_start`: week 1 is the first with
/// at least four days in the year, a negative week counts from the year's last.
fn week_of_year(year: i16, week: i8, week_start: Weekday) -> Option<Date> {
    let first_week = |year: i16| {
        let january = Date::new(year, 1, 4).ok()?;
        Some(week_of(january, week_start))
    };
    let this = first_week(year)?;
    let weeks = first_week(year.checked_add(1)?)?.since(this).ok()?.get_days() / 7;
    let week = i32::from(week);
    let week = if week < 0 { weeks + week + 1 } else { week };
    (1..=weeks).contains(&week).then(|| this.checked_add(Span::new().weeks(week - 1)).ok()).flatten()
}

/// The first day of the week, starting on `week_start`, that `date` falls in.
fn week_of(date: Date, week_start: Weekday) -> Date {
    let into = (date.weekday().to_monday_zero_offset() - week_start.to_monday_zero_offset()).rem_euclid(7);
    date.checked_sub(Span::new().days(into)).unwrap_or(date)
}

/// `count` days from `first`, as far as there are days.
fn days(first: Date, count: i64) -> impl Iterator<Item = Date> {
    first.series(Span::new().days(1)).take(usize::try_from(count).unwrap_or(0))
}

/// Of `dates`, in order, those at `positions` (1 the first, -1 the last); all of them when it names
/// none.
fn at_positions(positions: &[i16], dates: Vec<Date>) -> Vec<Date> {
    if positions.is_empty() {
        return dates;
    }
    let mut kept: Vec<Date> = positions
        .iter()
        .filter_map(|&position| {
            let at = if position > 0 {
                usize::try_from(position - 1).ok()
            } else {
                dates.len().checked_sub(position.unsigned_abs().into())
            };
            at.and_then(|at| dates.get(at).copied())
        })
        .collect();
    kept.sort_unstable();
    kept.dedup();
    kept
}

#[cfg(test)]
mod tests;
