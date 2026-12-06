//! The repeats an editor offers in one click, each a plain rule for the event's first day: daily,
//! every weekday, weekly on its weekday, monthly on its date or its weekday, annually.

use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::describe::describe;
use crate::rule::{Frequency, NthWeekday, Rule};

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

    /// The repeat chosen for `old`, kept for the event's new first day `new`: weekly on the new
    /// weekday, monthly on the new date. A rule that is none of them stays as it is.
    pub fn following(rule: &Rule, old: Date, new: Date) -> Rule {
        match Self::of(&Rule { ends: crate::rule::Ends::Never, ..rule.clone() }, old) {
            Some(repeat) => Rule { ends: rule.ends, ..repeat.rule(new) },
            None => rule.clone(),
        }
    }
}

/// Which of its weekday in its month `day` is: 1 to 4, or -1 when it is the last, as the last
/// is the likelier wish than "the fifth".
pub fn place_in_month(day: Date) -> i8 {
    if day.day() + 7 > day.days_in_month() { -1 } else { (day.day() - 1) / 7 + 1 }
}

#[cfg(test)]
mod tests;
