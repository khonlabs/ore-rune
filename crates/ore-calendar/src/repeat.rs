//! The repeats an editor offers in one click, each a plain rule for the event's first day: daily,
//! every weekday, weekly on its weekday, monthly on its date or its weekday, annually; and one of
//! the person's own ([`CustomRepeat`]).

use jiff::SignedDuration;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::describe::describe;
use crate::rule::{Ends, Frequency, NthWeekday, Rule, Until};
use crate::time::{add_days, start_of};

mod custom;

pub use custom::{CustomRepeat, MonthlyOn, Stop};

/// One of the repeats an editor offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Repeat {
    Daily,
    Weekdays,
    /// On the first day's weekday.
    Weekly,
    /// On the first day's date.
    MonthlyOnDate,
    /// On the first day's weekday and place in its month: the second Tuesday, the last Friday.
    MonthlyOnWeekday,
    Annually,
}

impl Repeat {
    /// Every repeat, in the order an editor lists them.
    pub const ALL: [Repeat; 6] =
        [Self::Daily, Self::Weekdays, Self::Weekly, Self::MonthlyOnDate, Self::MonthlyOnWeekday, Self::Annually];

    /// The rule for an event whose first day is `start`, repeating forever.
    pub fn rule(self, start: Date) -> Rule {
        match self {
            Self::Daily => Rule::new(Frequency::Daily, 1),
            Self::Weekdays => Rule {
                weekdays: crate::describe::WORKWEEK.map(NthWeekday::every).to_vec(),
                ..Rule::new(Frequency::Weekly, 1)
            },
            Self::Weekly => {
                Rule { weekdays: vec![NthWeekday::every(start.weekday())], ..Rule::new(Frequency::Weekly, 1) }
            }
            Self::MonthlyOnDate => Rule { month_days: vec![start.day()], ..Rule::new(Frequency::Monthly, 1) },
            Self::MonthlyOnWeekday => Rule {
                weekdays: vec![NthWeekday::nth(place_in_month(start), start.weekday())],
                ..Rule::new(Frequency::Monthly, 1)
            },
            Self::Annually => Rule::new(Frequency::Yearly, 1),
        }
    }

    /// How an editor names it for an event starting on `start`: "Weekly on Monday".
    pub fn label(self, start: Date) -> String {
        describe(&self.rule(start), start, &TimeZone::UTC)
    }

    /// The repeat `rule` is for an event starting on `start`; None for any other rule, an end
    /// included.
    pub fn of(rule: &Rule, start: Date) -> Option<Repeat> {
        Self::ALL.into_iter().find(|repeat| repeat.rule(start) == *rule)
    }
}

/// `rule`, that of a series whose first day was `old`, kept for its new first day `new`: a rule
/// that falls on that one day of its week, month or year moves with it, its interval and end kept,
/// so "every 2 weeks on Monday" becomes "on Wednesday", the 15th of each month the 16th, and
/// Christmas Day the 26th. Any other rule stays as it is: every weekday, weekly on several days.
pub fn following(rule: &Rule, old: Date, new: Date) -> Rule {
    followed(rule, old, new).unwrap_or_else(|| rule.clone())
}

/// `rule`, falling on the day of its week, month or year that `old` is, made to fall on the one that
/// `new` is; None when that isn't the one day it falls on.
pub(crate) fn followed(rule: &Rule, old: Date, new: Date) -> Option<Rule> {
    if !(rule.weeks.is_empty() && rule.year_days.is_empty() && rule.positions.is_empty()) {
        return None;
    }
    let mut moved = rule.clone();
    match (rule.frequency, rule.months.as_slice()) {
        (Frequency::Weekly | Frequency::Monthly, []) => {}
        // Its month is the first day's already.
        (Frequency::Yearly, []) if rule.leaves_out_its_month() => {}
        (Frequency::Yearly, [month]) if *month == old.month() => moved.months = vec![new.month()],
        _ => return None,
    }
    match (rule.weekdays.as_slice(), rule.month_days.as_slice()) {
        // Its day is the first day's already.
        ([], []) => {}
        ([NthWeekday { nth: None, weekday }], [])
            if rule.frequency == Frequency::Weekly && *weekday == old.weekday() =>
        {
            moved.weekdays = vec![NthWeekday::every(new.weekday())];
        }
        ([NthWeekday { nth: Some(nth), weekday }], [])
            if *weekday == old.weekday() && [place_from_start(old), place_from_end(old)].contains(nth) =>
        {
            let place = if *nth > 0 { place_from_start(new) } else { place_from_end(new) };
            // The last goes to one that is the last again or counts from the start, as an editor would
            // have it; and not every month has a fifth.
            let place = if *nth == -1 || place.abs() == 5 { place_in_month(new) } else { place };
            moved.weekdays = vec![NthWeekday::nth(place, new.weekday())];
        }
        ([], [day]) if *day == old.day() => moved.month_days = vec![new.day()],
        // A day counted from the month's end goes on being, as far as it stays in its month.
        ([], [day]) if *day == day_from_end(old) => {
            let stays = new.first_of_month() == old.first_of_month() || new == new.last_of_month();
            moved.month_days = vec![if stays { day_from_end(new) } else { new.day() }];
        }
        _ => return None,
    }
    Some(moved)
}

/// `rule` for a series whose first day is `first`, stopping no sooner than that day: a series
/// moved past the last day it was to happen on still happens on its first, as a repeat of the
/// person's own made with a last day before its first does. An all-day series stops with a day, a
/// timed one at the end of that day in `zone`, the one it counts in, whichever its rule was
/// written for.
pub fn ending_no_sooner_than(rule: Rule, first: Date, all_day: bool, zone: &TimeZone) -> Rule {
    let Ends::On(until) = rule.ends else { return rule };
    let last = until.day(zone);
    if last >= first && all_day == matches!(until, Until::Date(_)) {
        return rule;
    }
    Rule { ends: ending_with(last.max(first), all_day, zone), ..rule }
}

/// The end of a rule whose last day is `day`, as Google Calendar writes it: the day itself for an
/// all-day series, the last second of it in `zone` for a timed one.
pub(crate) fn ending_with(day: Date, all_day: bool, zone: &TimeZone) -> Ends {
    if all_day {
        return Ends::On(Until::Date(day));
    }
    let next = start_of(add_days(day, 1), zone);
    Ends::On(Until::At(next.checked_sub(SignedDuration::from_secs(1)).unwrap_or(next)))
}

/// Which of its weekday in its month `day` is: 1 to 4, or -1 when it is the last, as the last
/// is the likelier wish than "the fifth".
pub fn place_in_month(day: Date) -> i8 {
    if place_from_end(day) == -1 { -1 } else { place_from_start(day) }
}

/// Which of its weekday in its month `day` is: 1 to 5.
fn place_from_start(day: Date) -> i8 {
    (day.day() - 1) / 7 + 1
}

/// Which day of its month `day` is, counted from the end: -1 the last, to -31.
fn day_from_end(day: Date) -> i8 {
    day.day() - day.days_in_month() - 1
}

/// Which of its weekday in its month `day` is, counted from the end: -1 the last, to -5.
fn place_from_end(day: Date) -> i8 {
    -((day.days_in_month() - day.day()) / 7 + 1)
}

#[cfg(test)]
mod tests;
