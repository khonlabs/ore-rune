//! The repeats an editor offers in one click, each a plain rule for the event's first day: daily,
//! every weekday, weekly on its weekday, monthly on its date or its weekday, annually; and one of
//! the person's own ([`CustomRepeat`]).

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::describe::describe;
use crate::rule::{Ends, Frequency, NthWeekday, Rule, Until};
use crate::time::{add_days, instant};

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

/// `rule`, chosen for a series whose first day was `old`, kept for its new first day `new`: a day
/// it takes from its first day moves with it, weekly on that weekday alone or monthly on its date
/// or its weekday's place, so "every 2 weeks on Monday" becomes "on Wednesday", its interval and
/// end kept. Any other rule stays as it is: every weekday, weekly on several days.
pub fn following(rule: &Rule, old: Date, new: Date) -> Rule {
    let on = |day: Date| -> Vec<Rule> {
        let plain = Rule { ends: rule.ends, week_start: rule.week_start, ..Rule::new(rule.frequency, rule.interval) };
        match rule.frequency {
            Frequency::Weekly => vec![Rule { weekdays: vec![NthWeekday::every(day.weekday())], ..plain }],
            Frequency::Monthly => vec![
                Rule { month_days: vec![day.day()], ..plain.clone() },
                Rule { weekdays: vec![NthWeekday::nth(place_in_month(day), day.weekday())], ..plain },
            ],
            Frequency::Daily | Frequency::Yearly => Vec::new(),
        }
    };
    on(old).into_iter().zip(on(new)).find(|(was, _)| was == rule).map_or_else(|| rule.clone(), |(_, moved)| moved)
}

/// `rule` for a series whose first day is `first`, stopping no sooner than that day: a series
/// moved past the last day it was to happen on still happens on its first, as a repeat of the
/// person's own made with a last day before its first does. A timed series stops at the end of the
/// day in `zone`, the one it counts in.
pub fn ending_no_sooner_than(rule: Rule, first: Date, zone: &TimeZone) -> Rule {
    let until = match rule.ends {
        Ends::On(Until::Date(day)) if day < first => Until::Date(first),
        Ends::On(Until::At(at)) if zone.to_datetime(at).date() < first => Until::At(last_moment(first, zone)),
        Ends::On(Until::Local(at)) if at.date() < first => Until::Local(first.to_datetime(LAST_SECOND)),
        _ => return rule,
    };
    Rule { ends: Ends::On(until), ..rule }
}

/// The last second of a day on the clock.
const LAST_SECOND: Time = Time::constant(23, 59, 59, 0);

/// The last second of `day` in `zone`.
fn last_moment(day: Date, zone: &TimeZone) -> Timestamp {
    let next = instant(add_days(day, 1).to_datetime(Time::midnight()), zone);
    next.checked_sub(SignedDuration::from_secs(1)).unwrap_or(next)
}

/// Which of its weekday in its month `day` is: 1 to 4, or -1 when it is the last, as the last
/// is the likelier wish than "the fifth".
pub fn place_in_month(day: Date) -> i8 {
    if day.day() + 7 > day.days_in_month() { -1 } else { (day.day() - 1) / 7 + 1 }
}

#[cfg(test)]
mod tests;
