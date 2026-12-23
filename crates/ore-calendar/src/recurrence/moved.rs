//! A series moved whole: one of its events went from one time to another, and each of the others goes
//! the same way.

use jiff::Span;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::series::Series;
use super::{LineKind, Recurrence, date_list, kind_of, rule_of};
use crate::describe::is_workweek;
use crate::repeat;
use crate::rule::{Ends, Frequency, NthWeekday, Rule, Until};
use crate::time::{EventTime, InstanceStart, add_days, instant};

/// Where each instance of a series goes when all its events are moved as one of them was: to the
/// time of day that one was given, on the day as its rule goes ([`Way`]). The instances stay as
/// many, one deleted stays deleted, and the last stays the last.
#[derive(Clone, Debug)]
pub struct SeriesMove {
    recurrence: Recurrence,
    time: EventTime,
    old: Series,
    new: Series,
    way: Way,
}

/// How a series' days go.
#[derive(Clone, Debug, PartialEq)]
enum Way {
    /// Each as many days on, a weekly rule's weekdays with them. None at all for a rule whose days
    /// say something of their own, which it wouldn't on others: every weekday, the 1st and the 15th,
    /// the last working day of the month.
    DaysOn(i32),
    /// Each to the day `to` picks `months` months after the one `from` picked: the first Monday of
    /// each month to its first Tuesday, which is a day later in most months, and six days sooner in
    /// others. Any day `from` doesn't pick goes `days` on.
    InItsMonth { from: Box<Rule>, to: Box<Rule>, months: i32, days: i32 },
}

impl SeriesMove {
    /// The series at `time` repeating by `recurrence`, moved whole as its event at `occurrence` was to
    /// `moved`. `zone` is the one the series counts in; it counts in `moved`'s from then on, where it
    /// has one.
    pub fn new(
        time: &EventTime,
        recurrence: &Recurrence,
        occurrence: &EventTime,
        moved: &EventTime,
        zone: &TimeZone,
    ) -> Self {
        let new_zone = moved.zone().unwrap_or_else(|| zone.clone());
        let old = Series::new(time.instance_start(), zone);
        let (from, to) = (occurrence.first_day(zone), moved.first_day(&new_zone));
        let days = days_between(from, to);
        let parsed = recurrence.parsed(old.is_all_day(), zone);
        let way = match (parsed.rules.as_slice(), parsed.exclusion_rules.as_slice()) {
            ([], []) => Way::DaysOn(days),
            ([rule], []) => Way::of(rule, old.first_day(), from, to),
            _ => Way::DaysOn(0),
        };
        // The series' time on the day that goes to its new first, `days` on.
        let before = add_days(way.first(old.first_day()), -days);
        let on_day =
            if before == old.first_day() { time.clone() } else { time.moved_to(InstanceStart::Day(before), zone) };
        let time = on_day.moved_by(occurrence, moved, zone);
        let new = Series::new(time.instance_start(), &new_zone);
        Self { recurrence: recurrence.clone(), time, old, new, way }
    }

    /// The series' time once moved: its first instance's.
    pub fn time(&self) -> &EventTime {
        &self.time
    }

    /// The series' recurrence once moved. A line that says the same of it there stays as written.
    pub fn recurrence(&self) -> Recurrence {
        rewritten(&self.recurrence, |line| match kind_of(line) {
            LineKind::Rule => self.rule(line),
            LineKind::Dates | LineKind::ExclusionDates => self.dates(line),
            LineKind::ExclusionRule | LineKind::Other => None,
        })
    }

    /// `chosen`, a recurrence whose rule is already the one for where the series went, with the dates
    /// it leaves out or adds, still the old ones, where they go.
    pub fn moving_dates(&self, chosen: &Recurrence) -> Recurrence {
        rewritten(chosen, |line| match kind_of(line) {
            LineKind::Dates | LineKind::ExclusionDates => self.dates(line),
            LineKind::Rule | LineKind::ExclusionRule | LineKind::Other => None,
        })
    }

    /// Where the instance that started at `start` goes. One added at a time of its own stays as far
    /// from the series' time as it was.
    pub fn place(&self, start: InstanceStart) -> InstanceStart {
        if start == self.old.first {
            return self.new.first;
        }
        let day = self.old.day_of(start);
        let goes = self.way.day(day);
        match start {
            InstanceStart::At(at) if self.old.on(day) != start && !self.new.is_all_day() => {
                let later = self.old.local.time().duration_until(self.new.local.time());
                let local = goes.to_datetime(self.old.zone.to_datetime(at).time()).saturating_add(later);
                InstanceStart::At(instant(local, &self.new.zone))
            }
            _ => self.new.on(goes),
        }
    }

    /// A rule's line for the series moved; None when it is the one written, or can't be read.
    fn rule(&self, line: &str) -> Option<String> {
        let rule = rule_of(line)?;
        let mut moved = self.way.rule(&rule, self.old.first_day());
        if let Some(last) = self.last_day(&rule) {
            // A day ends an all-day series, a moment a timed one.
            let fits = matches!(moved.ends, Ends::On(Until::Date(_))) == self.new.is_all_day();
            if !fits || self.new.last_day(&moved) != Some(last) {
                moved.ends = self.new.ending_with(last);
            }
        }
        (moved != rule).then(|| super::rule_line(&moved))
    }

    /// The last day the series moved may have an instance on, when `rule` has one.
    fn last_day(&self, rule: &Rule) -> Option<Date> {
        let day = self.old.last_day(rule)?;
        Some(match &self.way {
            Way::DaysOn(days) => add_days(day, *days),
            // The days between two instances aren't as many in every month: only the last's own is
            // sure to part it from the next.
            Way::InItsMonth { .. } => {
                let days = rule.dates(self.old.first_day()).take_while(|&date| date <= day);
                self.way.day(days.last().unwrap_or(day))
            }
        })
    }

    /// A line of dates for the series moved; None when they are those written, or can't be read.
    fn dates(&self, line: &str) -> Option<String> {
        let dates = date_list(line, self.old.is_all_day(), &self.old.zone)?;
        let named: Vec<InstanceStart> = dates.iter().map(|(_, date)| self.old.named_by(*date)).collect();
        let moved: Vec<InstanceStart> = named.iter().map(|&start| self.place(start)).collect();
        if moved == named {
            return None;
        }
        let name = line.split([';', ':']).next()?;
        let name = if self.new.is_all_day() { format!("{name};VALUE=DATE") } else { name.to_owned() };
        let written: Vec<String> = moved.iter().map(InstanceStart::to_string).collect();
        Some(format!("{name}:{}", written.join(",")))
    }
}

impl Way {
    /// How the days of a series first on `first` go when its event on `from` goes to `to`.
    fn of(rule: &Rule, first: Date, from: Date, to: Date) -> Self {
        let days = days_between(from, to);
        match rule.frequency {
            _ if days == 0 => Self::DaysOn(0),
            Frequency::Daily | Frequency::Weekly => {
                let weekdays: Vec<_> = rule.weekdays.iter().map(|day| day.weekday).collect();
                let stays = !rule.months.is_empty() || !rule.month_days.is_empty() || is_workweek(&weekdays);
                Self::DaysOn(if stays { 0 } else { days })
            }
            Frequency::Monthly | Frequency::Yearly => {
                let named = Box::new(naming_its_day(rule, first));
                // An event moved on its own before may be on a day the rule doesn't pick.
                [(from, to), (first, add_days(first, days))]
                    .into_iter()
                    .find_map(|(from, to)| {
                        let moved = repeat::followed(&named, from, to)?;
                        Some(Self::InItsMonth {
                            from: named.clone(),
                            to: Box::new(moved),
                            months: months_between(from, to),
                            days,
                        })
                    })
                    .unwrap_or(Self::DaysOn(0))
            }
        }
    }

    /// Where `day` goes.
    fn day(&self, day: Date) -> Date {
        match self {
            Self::DaysOn(days) => add_days(day, *days),
            Self::InItsMonth { from, to, months, days } => {
                let month = add_months(day, *months);
                let picked = (picked_from(from, day.first_of_month()) == Some(day)).then(|| picked_from(to, month));
                picked.flatten().filter(|picked| picked.first_of_month() == month).unwrap_or(add_days(day, *days))
            }
        }
    }

    /// Where the series' first day goes: as [`day`](Self::day) says, or to the next one its rule picks
    /// when it picks none there, as the 31st in a month of 30.
    fn first(&self, first: Date) -> Date {
        match self {
            Self::InItsMonth { from, to, months, .. } if picked_from(from, first.first_of_month()) == Some(first) => {
                picked_from(to, add_months(first, *months)).unwrap_or(first)
            }
            _ => self.day(first),
        }
    }

    /// `rule`, that of a series first on `first`, for its days where they go; its end as it is.
    fn rule(&self, rule: &Rule, first: Date) -> Rule {
        match self {
            Self::DaysOn(days) => weekdays_on(rule, first, *days),
            Self::InItsMonth { to, .. } => {
                let mut moved = Rule::clone(to);
                // What the rule leaves to the first day, it leaves to the new one.
                if rule.weekdays.is_empty() && rule.month_days.is_empty() {
                    moved.month_days.clear();
                }
                if rule.months.is_empty() {
                    moved.months.clear();
                }
                moved
            }
        }
    }
}

/// `rule` with its weekdays `days` days on, for a series that was first on `first`.
fn weekdays_on(rule: &Rule, first: Date, days: i32) -> Rule {
    let mut moved = rule.clone();
    moved.weekdays =
        rule.weekdays.iter().map(|day| NthWeekday { weekday: day.weekday.wrapping_add(days), ..*day }).collect();
    // The day its weeks start on says which of its days fall in one week, all of them moved.
    let counts_weeks = rule.frequency == Frequency::Weekly && (rule.interval > 1 || !rule.positions.is_empty());
    if counts_weeks && rule.weekdays != [NthWeekday::every(first.weekday())] {
        moved.week_start = rule.week_start.wrapping_add(days);
    }
    moved
}

/// `rule`, monthly or yearly, naming the day it takes from the series' `first`.
fn naming_its_day(rule: &Rule, first: Date) -> Rule {
    let mut named = rule.clone();
    let has_days = !(rule.weekdays.is_empty() && rule.month_days.is_empty());
    if !has_days {
        named.month_days = vec![first.day()];
    }
    if !has_days && rule.frequency == Frequency::Yearly && rule.months.is_empty() {
        named.months = vec![first.month()];
    }
    named
}

/// The first day `rule` picks from the month that starts on `month` on.
fn picked_from(rule: &Rule, month: Date) -> Option<Date> {
    rule.picked_dates(month).next()
}

/// The first day of the month `months` months after that of `day`.
fn add_months(day: Date, months: i32) -> Date {
    day.first_of_month().saturating_add(Span::new().months(months))
}

fn months_between(from: Date, to: Date) -> i32 {
    (i32::from(to.year()) - i32::from(from.year())) * 12 + i32::from(to.month()) - i32::from(from.month())
}

fn days_between(from: Date, to: Date) -> i32 {
    to.since(from).map_or(0, |span| span.get_days())
}

/// `recurrence`, each line as `rewrite` gives it, or as written where it gives none.
fn rewritten(recurrence: &Recurrence, rewrite: impl Fn(&str) -> Option<String>) -> Recurrence {
    let lines = recurrence.lines.iter().map(|line| rewrite(line).unwrap_or_else(|| line.clone()));
    Recurrence { lines: lines.collect() }
}

#[cfg(test)]
mod tests;
