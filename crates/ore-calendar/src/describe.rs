//! Repeating rules in words, the way Google Calendar puts them: "Every weekday", "Weekly on
//! Monday and Wednesday", "Monthly on the last Friday", "Annually on 25 October", then ", until
//! 31 December 2026" or ", 10 times". A rule no single such sentence says is "Custom".

use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::TimeZone;

use crate::event::{Event, Series};
use crate::invitation::Invitation;
use crate::recurrence::Recurrence;
use crate::rule::{Ends, Frequency, NthWeekday, Rule, Until};
use crate::time::{EventTime, add_days};

/// What a rule that no sentence below says is called.
pub const CUSTOM: &str = "Custom";
/// What an instance of a series changed on its own says in place of its series' rule.
const PART_OF_A_SERIES: &str = "Part of a series";

pub(crate) const WORKWEEK: [Weekday; 5] =
    [Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday, Weekday::Thursday, Weekday::Friday];

/// `rule` in words, for a series first on `start` (whose day a rule without days of its own repeats
/// on), counting in `zone`. A rule that ends at a moment ends on the last day the series' time
/// comes by then: the day before, where that time is later in the day.
pub fn describe(rule: &Rule, start: impl Into<DateTime>, zone: &TimeZone) -> String {
    let start = start.into();
    let last_by = |at: DateTime| if at.time() < start.time() { add_days(at.date(), -1) } else { at.date() };
    let pattern = pattern(rule, start.date()).unwrap_or_else(|| CUSTOM.to_owned());
    match rule.ends {
        Ends::Never => pattern,
        Ends::After(1) => format!("{pattern}, once"),
        Ends::After(count) => format!("{pattern}, {count} times"),
        Ends::On(until) => {
            let day = match until {
                Until::Date(day) => day,
                Until::At(at) => last_by(zone.to_datetime(at)),
                Until::Local(at) => last_by(at),
            };
            format!("{pattern}, until {}", long_date(day))
        }
    }
}

/// How `event` repeats, in words, for its details: its rule's sentence for a series counting in
/// `zone` (its own, else its calendar's), "Repeats" for one whose rules no sentence says, and "Part
/// of a series" for an instance changed on its own; None for a single event.
pub fn repeats(event: &Event, zone: &TimeZone) -> Option<String> {
    match &event.series {
        Series::Single => None,
        Series::Instance { .. } => Some(PART_OF_A_SERIES.to_owned()),
        Series::Recurring(recurrence) => Some(series(recurrence, &event.time, zone)),
    }
}

/// How an invitation's event repeats, in words, as [`repeats`] says it of an event on a calendar:
/// the zone it was written in counts.
pub fn invitation_repeats(invitation: &Invitation) -> Option<String> {
    match (&invitation.recurrence, invitation.instance) {
        (_, Some(_)) => Some(PART_OF_A_SERIES.to_owned()),
        (Some(recurrence), None) => Some(series(recurrence, &invitation.time, &invitation.zone)),
        (None, None) => None,
    }
}

/// How a series first at `time` repeats by `recurrence`, counting in `zone`: its rule's sentence,
/// "Custom" for more rules than one, or "Repeats" where it repeats on dates alone.
fn series(recurrence: &Recurrence, time: &EventTime, zone: &TimeZone) -> String {
    let parsed = recurrence.parsed(time.is_all_day(), zone);
    let start = match *time {
        EventTime::AllDay { start, .. } => start.into(),
        EventTime::Timed { start, .. } => zone.to_datetime(start),
    };
    match (parsed.rules.as_slice(), parsed.exclusion_rules.is_empty()) {
        ([], _) => "Repeats".to_owned(),
        ([rule], true) => describe(rule, start, zone),
        _ => CUSTOM.to_owned(),
    }
}

/// The sentence for how a rule repeats; None for one that takes more than one.
fn pattern(rule: &Rule, start: Date) -> Option<String> {
    if !rule.positions.is_empty() || !rule.weeks.is_empty() || !rule.year_days.is_empty() {
        return None;
    }
    let every_day: Option<Vec<Weekday>> =
        rule.weekdays.iter().map(|day| day.nth.is_none().then_some(day.weekday)).collect();
    let workweek = every_day.as_ref().is_some_and(|days| is_workweek(days));
    let interval = rule.interval;
    let every = |one: &str, many: &str| if interval == 1 { one.to_owned() } else { format!("Every {interval} {many}") };
    match rule.frequency {
        Frequency::Daily if !rule.months.is_empty() || !rule.month_days.is_empty() => None,
        Frequency::Daily if rule.weekdays.is_empty() => Some(every("Daily", "days")),
        Frequency::Daily => (interval == 1 && workweek).then(|| "Every weekday".to_owned()),
        Frequency::Weekly => {
            let days = every_day.filter(|_| rule.months.is_empty() && rule.month_days.is_empty())?;
            if interval == 1 && workweek {
                return Some("Every weekday".to_owned());
            }
            let days = if days.is_empty() { vec![start.weekday()] } else { days };
            Some(format!("{} on {}", every("Weekly", "weeks"), weekday_list(days)))
        }
        Frequency::Monthly if rule.months.is_empty() => {
            Some(format!("{} on {}", every("Monthly", "months"), monthly_day(rule, start)?))
        }
        Frequency::Monthly => None,
        Frequency::Yearly => {
            let on_its_first_day = rule.weekdays.is_empty() && rule.month_days.is_empty();
            let month = match rule.months.as_slice() {
                [] if on_its_first_day => start.month(),
                [month] => *month,
                // No month to a day of the month is that day in every month, and to an nth
                // weekday the nth of the year: neither one date a year.
                _ => return None,
            };
            let name = month_name(month);
            let on = match (rule.weekdays.as_slice(), rule.month_days.as_slice()) {
                ([], []) => format!("{} {name}", start.day()),
                ([], [day]) if *day > 0 => format!("{day} {name}"),
                ([NthWeekday { nth: Some(nth), weekday }], []) => {
                    format!("the {} {} of {name}", ordinal(*nth), weekday_name(*weekday))
                }
                _ => return None,
            };
            Some(format!("{} on {on}", every("Annually", "years")))
        }
    }
}

/// The day a monthly rule picks: "day 15", "the last day", "the second Tuesday".
fn monthly_day(rule: &Rule, start: Date) -> Option<String> {
    match (rule.weekdays.as_slice(), rule.month_days.as_slice()) {
        ([], []) => Some(format!("day {}", start.day())),
        ([], [-1]) => Some("the last day".to_owned()),
        ([], [day]) if *day > 0 => Some(format!("day {day}")),
        ([NthWeekday { nth: Some(nth), weekday }], []) => {
            Some(format!("the {} {}", ordinal(*nth), weekday_name(*weekday)))
        }
        _ => None,
    }
}

/// Whether `days` are exactly Monday to Friday.
pub(crate) fn is_workweek(days: &[Weekday]) -> bool {
    days.len() == WORKWEEK.len() && WORKWEEK.iter().all(|day| days.contains(day))
}

/// "first" to "fifth", "last" and "second to last" from the end, "6th" and "third to last" past them.
pub fn ordinal(nth: i8) -> String {
    const WORDS: [&str; 5] = ["first", "second", "third", "fourth", "fifth"];
    let word = |n: u8| match WORDS.get(usize::from(n).wrapping_sub(1)) {
        Some(word) => (*word).to_owned(),
        None => {
            let suffix = match (n % 10, n % 100) {
                (_, 11..=13) => "th",
                (1, _) => "st",
                (2, _) => "nd",
                (3, _) => "rd",
                _ => "th",
            };
            format!("{n}{suffix}")
        }
    };
    match nth {
        -1 => "last".to_owned(),
        n if n < 0 => format!("{} to last", word(n.unsigned_abs())),
        n => word(n.unsigned_abs()),
    }
}

/// Weekdays Monday first, joined as people list them: "Monday, Wednesday and Friday".
pub fn weekday_list(mut days: Vec<Weekday>) -> String {
    days.sort_by_key(|day| day.to_monday_zero_offset());
    days.dedup();
    let names: Vec<&str> = days.into_iter().map(weekday_name).collect();
    list(&names)
}

/// Items joined as people list them: "A", "A and B", "A, B and C".
pub fn list(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

pub fn weekday_name(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    }
}

/// A month's name, 1 for January; empty for a number that is none.
pub fn month_name(month: i8) -> &'static str {
    const NAMES: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    usize::try_from(month - 1).ok().and_then(|at| NAMES.get(at)).copied().unwrap_or_default()
}

/// A date in full: "31 December 2026".
pub fn long_date(day: Date) -> String {
    format!("{} {} {}", day.day(), month_name(day.month()), day.year())
}

#[cfg(test)]
mod tests;
