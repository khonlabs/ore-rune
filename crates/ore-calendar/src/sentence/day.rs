//! The days a sentence names, placed on the calendar as of today.

use jiff::civil::{Date, Weekday};

use crate::rule::{Frequency, NthWeekday, Rule};
use crate::time::add_days;

/// How far ahead the Buddhist Era, by which Thailand counts its years, is of the common one: 2569
/// is 2026.
const BUDDHIST_ERA: i16 = 543;

/// The years an event is said to be in; a number past them counts something else.
const YEARS: std::ops::RangeInclusive<i16> = 1900..=2199;

/// How many months ahead a day of the month on a weekday is looked for: a Friday the 13th is no
/// further off than the longest there is between two.
const MOST_MONTHS: i32 = 14;

/// The year `number` says, of either era.
pub(super) fn year(number: u32) -> Option<i16> {
    let year = i16::try_from(number).ok()?;
    [year, year - BUDDHIST_ERA].into_iter().find(|year| YEARS.contains(year))
}

/// A day the words name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Day {
    /// So many days after today: today, tomorrow, in 3 days.
    After(i32),
    /// The next of a weekday, today among them; or, `next_week`, that weekday in the week after
    /// this one.
    Weekday { weekday: Weekday, next_week: bool },
    /// The next of a day of the month: the 5th, today among them; on `weekday` when that is said too
    /// ("Friday the 13th").
    OfMonth { day: i8, weekday: Option<Weekday> },
    /// A date: the next one to come when no year is given.
    Date { month: i8, day: i8, year: Option<i16> },
}

impl Day {
    /// The date it names, as of `today`.
    pub(super) fn on(self, today: Date) -> Option<Date> {
        let after =
            |weekday: Weekday| i32::from(weekday.to_monday_zero_offset() - today.weekday().to_monday_zero_offset());
        match self {
            Self::After(days) => Some(add_days(today, days)),
            Self::Weekday { weekday, next_week: false } => Some(add_days(today, after(weekday).rem_euclid(7))),
            Self::Weekday { weekday, next_week: true } => Some(add_days(today, 7 + after(weekday))),
            Self::OfMonth { day, weekday } => (0..=MOST_MONTHS)
                .filter_map(|months| today.first_of_month().checked_add(jiff::Span::new().months(months)).ok())
                .filter_map(|month| Date::new(month.year(), month.month(), day).ok())
                .find(|date| *date >= today && weekday.is_none_or(|weekday| date.weekday() == weekday)),
            Self::Date { month, day, year: Some(year) } => Date::new(year, month, day).ok(),
            // A leap day waits for the next leap year.
            Self::Date { month, day, year: None } => (today.year()..=today.year().saturating_add(8))
                .filter_map(|year| Date::new(year, month, day).ok())
                .find(|date| *date >= today),
        }
    }

    /// Whether it is counted from today, whatever day comes before it.
    pub(super) fn is_from_today(self) -> bool {
        matches!(self, Self::After(_))
    }

    /// A date, when `month` and `day` make one in some year (`year` when given).
    pub(super) fn date(month: u32, day: u32, year: Option<i16>) -> Option<Self> {
        let (month, day) = (i8::try_from(month).ok()?, i8::try_from(day).ok()?);
        Date::new(year.unwrap_or(2024), month, day).ok()?;
        Some(Self::Date { month, day, year })
    }

    /// A day of the month, when some month has it; on `weekday` when that is said too.
    pub(super) fn of_month(day: u32, weekday: Option<Weekday>) -> Option<Self> {
        let day = i8::try_from(day).ok().filter(|day| (1..=31).contains(day))?;
        Some(Self::OfMonth { day, weekday })
    }
}

/// The first and the last day of a run of them ("Dec 30 – Jan 2"), as of `today`; None when they
/// make none. A run of dates is the next to end, so one under way is this one, and a year said of
/// either end is said of both.
pub(super) fn run(first: Day, last: Day, today: Date) -> Option<(Date, Date)> {
    let (first, last) = match (first, last) {
        (Day::Date { month, day, year }, Day::Date { month: last_month, day: last_day, year: last_year }) => {
            let crosses_a_year = (last_month, last_day) < (month, day);
            let last = match (year, last_year) {
                (Some(year), None) => Date::new(year + i16::from(crosses_a_year), last_month, last_day).ok()?,
                _ => last.on(today)?,
            };
            let year = year.unwrap_or(last.year() - i16::from(crosses_a_year));
            (Date::new(year, month, day).ok()?, last)
        }
        _ => {
            let first = first.on(today)?;
            (first, last.on(first)?)
        }
    };
    (first <= last).then_some((first, last))
}

/// How often the words say it comes again: every so many days, weeks, months or years, on some
/// weekdays or on the day it first happens on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Every {
    pub(super) frequency: Frequency,
    pub(super) interval: u32,
    /// The weekdays it is on, Monday first; none for the day it first happens on.
    pub(super) weekdays: [bool; 7],
}

impl Every {
    pub(super) const WORKWEEK: [bool; 7] = [true, true, true, true, true, false, false];

    pub(super) fn new(frequency: Frequency, interval: u32) -> Self {
        Self { frequency, interval, weekdays: [false; 7] }
    }

    /// Every week, or every `interval` of them, on `weekdays`.
    pub(super) fn week_on(weekdays: [bool; 7], interval: u32) -> Self {
        Self { weekdays, ..Self::new(Frequency::Weekly, interval) }
    }

    /// How many days it is, at the least, until it comes again: two of its weekdays aside.
    pub(super) fn round(&self) -> i32 {
        let each = match self.frequency {
            Frequency::Daily => 1,
            Frequency::Weekly => 7,
            Frequency::Monthly => 28,
            Frequency::Yearly => 365,
        };
        i32::try_from(self.interval).unwrap_or(i32::MAX).saturating_mul(each)
    }

    /// The first day on or after `day` it can happen on.
    pub(super) fn first_from(&self, day: Date) -> Date {
        (0..7).map(|days| add_days(day, days)).find(|date| self.weekdays[in_week(date.weekday())]).unwrap_or(day)
    }

    /// The same, each of its weekdays `days` later.
    pub(super) fn later(mut self, days: i32) -> Self {
        self.weekdays.rotate_right(usize::try_from(days).unwrap_or(0) % 7);
        self
    }

    /// The rule it makes of an event that first happens on `first`: the rules the editor's own
    /// repeats make.
    pub(super) fn rule(&self, first: Date) -> Rule {
        let mut rule = Rule::new(self.frequency, self.interval);
        match self.frequency {
            Frequency::Weekly => {
                let mut on = self.weekdays;
                on[in_week(first.weekday())] = true;
                let week = std::iter::successors(Some(Weekday::Monday), |day| Some(day.next()));
                rule.weekdays = week.zip(on).filter(|(_, on)| *on).map(|(day, _)| NthWeekday::every(day)).collect();
            }
            Frequency::Monthly => rule.month_days = vec![first.day()],
            Frequency::Daily | Frequency::Yearly => {}
        }
        rule
    }
}

/// A weekday's place in [`Every::weekdays`].
pub(super) fn in_week(weekday: Weekday) -> usize {
    usize::from(weekday.to_monday_zero_offset().unsigned_abs())
}
