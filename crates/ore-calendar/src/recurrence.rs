//! A series' recurrence as calendars keep it: RFC 5545 `RRULE`, `EXRULE`, `RDATE` and `EXDATE`
//! lines. The lines are kept as written, and written back untouched unless the person changes the
//! recurrence, so nothing Ore can't read is lost; [`Recurrence::starts`] places the instances of
//! what it can.

use std::collections::{BTreeSet, HashSet};

use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::ical::{Moment, Property};
use crate::repeat;
use crate::rule::{Dates, Ends, Rule, Until};
use crate::time::{InstanceStart, Window, add_days, instant, zone_named};

/// A series' recurrence lines.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Recurrence {
    /// As written: `RRULE:FREQ=WEEKLY;BYDAY=MO`, `EXDATE;TZID=Asia/Bangkok:20261207T090000`.
    pub lines: Vec<String>,
}

/// The lines of a recurrence read, dates and times without a zone read in the series'.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub rules: Vec<Rule>,
    pub exclusion_rules: Vec<Rule>,
    pub additions: Vec<InstanceStart>,
    pub exclusions: Vec<InstanceStart>,
    /// Lines Ore can't read: an `RDATE` of periods, a rule that repeats within a day, a malformed
    /// one. A series with no rule it can read shows its first instance alone.
    pub unreadable: Vec<String>,
}

impl Parsed {
    /// The one plain rule an editor can show and change, when that's all the series has.
    pub fn editable_rule(&self) -> Option<&Rule> {
        let plain = self.exclusion_rules.is_empty() && self.additions.is_empty() && self.unreadable.is_empty();
        match self.rules.as_slice() {
            [rule] if plain => Some(rule),
            _ => None,
        }
    }
}

/// The kind of a recurrence line, by its name.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LineKind {
    Rule,
    ExclusionRule,
    Dates,
    ExclusionDates,
    Other,
}

fn kind_of(line: &str) -> LineKind {
    let name = line.split([':', ';']).next().unwrap_or_default();
    match name.to_ascii_uppercase().as_str() {
        "RRULE" => LineKind::Rule,
        "EXRULE" => LineKind::ExclusionRule,
        "RDATE" => LineKind::Dates,
        "EXDATE" => LineKind::ExclusionDates,
        _ => LineKind::Other,
    }
}

/// The rule of an `RRULE` or `EXRULE` line.
fn rule_of(line: &str) -> Option<Rule> {
    line.split_once(':')?.1.parse().ok()
}

/// How a series counts: from its first instance, by the day or by the clock of its zone.
struct Series<'a> {
    all_day: bool,
    start: DateTime,
    zone: &'a TimeZone,
}

impl<'a> Series<'a> {
    fn new(first: InstanceStart, zone: &'a TimeZone) -> Self {
        match first {
            InstanceStart::Day(day) => Self { all_day: true, start: day.to_datetime(Time::midnight()), zone },
            InstanceStart::At(at) => Self { all_day: false, start: zone.to_datetime(at), zone },
        }
    }

    /// The wall-clock times `rule` repeats the series at, from those on or after `from` (or from
    /// its start) to those before `before`.
    fn walk(&self, rule: &Rule, from: Option<DateTime>, before: DateTime) -> Vec<DateTime> {
        self.times(rule, rule.dates(self.start.date()), from, before)
    }

    /// The wall-clock times an exclusion rule takes out, from `from` to before `before`: only those
    /// it picks, the series' start among them only if it does.
    fn walk_excluded(&self, rule: &Rule, from: DateTime, before: DateTime) -> Vec<DateTime> {
        self.times(rule, rule.picked_dates(self.start.date()), Some(from), before)
    }

    fn times(&self, rule: &Rule, dates: Dates<'_>, from: Option<DateTime>, before: DateTime) -> Vec<DateTime> {
        let last = match rule.ends {
            Ends::On(until) => Some(self.last_by(until)),
            Ends::Never | Ends::After(_) => None,
        };
        let dates = match from {
            Some(from) => dates.skip_to(from.date()),
            None => dates,
        };
        dates
            .map(|date| date.to_datetime(self.start.time()))
            .take_while(|&at| at < before && last.is_none_or(|last| at <= last))
            .filter(|&at| from.is_none_or(|from| at >= from))
            .collect()
    }

    /// The last wall-clock time an instance may start at by `until`: a day's last second.
    fn last_by(&self, until: Until) -> DateTime {
        match until {
            Until::Date(day) => day.to_datetime(Time::constant(23, 59, 59, 0)),
            Until::At(at) => self.zone.to_datetime(at),
            Until::Local(at) => at,
        }
    }

    /// The instance that starts at `local`.
    fn instance(&self, local: DateTime) -> InstanceStart {
        if self.all_day { InstanceStart::Day(local.date()) } else { InstanceStart::At(instant(local, self.zone)) }
    }

    /// The first moment of `instance`.
    fn moment(&self, instance: InstanceStart) -> Timestamp {
        instance.first_moment(self.zone)
    }

    /// A date given alone for a timed series names its instance that day, at the series' time.
    fn placed(&self, instance: InstanceStart) -> InstanceStart {
        match instance {
            InstanceStart::Day(day) if !self.all_day => self.instance(day.to_datetime(self.start.time())),
            other => other,
        }
    }
}

impl Recurrence {
    /// A recurrence of `rule` alone.
    pub fn of(rule: &Rule) -> Self {
        Self { lines: vec![rule_line(rule)] }
    }

    /// The lines read, for a series that is all-day or not, counting in `zone`.
    pub fn parsed(&self, all_day: bool, zone: &TimeZone) -> Parsed {
        let mut parsed = Parsed::default();
        for line in &self.lines {
            let read =
                match kind_of(line) {
                    LineKind::Rule => rule_of(line).map(|rule| parsed.rules.push(rule)),
                    LineKind::ExclusionRule => rule_of(line).map(|rule| parsed.exclusion_rules.push(rule)),
                    LineKind::Dates => date_list(line, all_day, zone)
                        .map(|dates| parsed.additions.extend(dates.into_iter().map(|d| d.1))),
                    LineKind::ExclusionDates => date_list(line, all_day, zone)
                        .map(|dates| parsed.exclusions.extend(dates.into_iter().map(|d| d.1))),
                    LineKind::Other => None,
                };
            if read.is_none() {
                parsed.unreadable.push(line.clone());
            }
        }
        parsed
    }

    /// Where the series' instances start, in order: those that may still be under way at the
    /// window's start (starting up to `length` before it) to those that start before its end, with
    /// a day to spare either side for the zones all-day instances are read in. The caller checks
    /// each against the window exactly.
    ///
    /// `first` is the series' start, always its first instance; `zone` is the one it counts in.
    pub fn starts(
        &self,
        first: InstanceStart,
        zone: &TimeZone,
        length: SignedDuration,
        window: Window,
    ) -> Vec<InstanceStart> {
        let series = Series::new(first, zone);
        let parsed = self.parsed(series.all_day, zone);
        let lower =
            window.start.saturating_sub(length.saturating_add(SignedDuration::from_hours(24))).unwrap_or(window.start);
        let upper = window.end.saturating_add(SignedDuration::from_hours(24)).unwrap_or(window.end);
        let (from, before) = (zone.to_datetime(lower), zone.to_datetime(upper));
        let excluded: HashSet<InstanceStart> = parsed.exclusions.iter().copied().collect();
        // A date alone in an EXDATE of a timed series takes out that day's instance.
        let excluded_days: HashSet<Date> = parsed
            .exclusions
            .iter()
            .filter_map(|exclusion| match exclusion {
                InstanceStart::Day(day) if !series.all_day => Some(*day),
                _ => None,
            })
            .collect();
        let keep = |local: &DateTime| !excluded_days.contains(&local.date());

        let mut starts: Vec<InstanceStart> = match (parsed.rules.as_slice(), parsed.exclusion_rules.is_empty()) {
            // One rule or none: its instances come in order already.
            ([], true) => Vec::from_iter((series.start >= from && series.start < before).then_some(series.start)),
            ([rule], true) => series.walk(rule, Some(from), before),
            (rules, _) => {
                let mut locals: BTreeSet<DateTime> = if rules.is_empty() {
                    BTreeSet::from([series.start])
                } else {
                    rules.iter().flat_map(|rule| series.walk(rule, Some(from), before)).collect()
                };
                for rule in &parsed.exclusion_rules {
                    for local in series.walk_excluded(rule, from, before) {
                        locals.remove(&local);
                    }
                }
                locals.into_iter().collect()
            }
        }
        .into_iter()
        .filter(keep)
        .map(|local| series.instance(local))
        .filter(|instance| !excluded.contains(instance))
        .collect();

        let additions: Vec<InstanceStart> = parsed
            .additions
            .iter()
            .map(|&addition| series.placed(addition))
            .filter(|&addition| {
                let begins = series.moment(addition);
                begins >= lower && begins < upper && !excluded.contains(&addition)
            })
            .collect();
        if !additions.is_empty() {
            starts.extend(additions);
            starts.sort_unstable();
            starts.dedup();
        }
        starts
    }

    /// The latest moment an instance can start, to find the series by date without placing its
    /// instances; None when it repeats forever or holds a line Ore can't read.
    pub fn last_start(&self, first: InstanceStart, zone: &TimeZone) -> Option<Timestamp> {
        let series = Series::new(first, zone);
        let parsed = self.parsed(series.all_day, zone);
        if !parsed.unreadable.is_empty() {
            return None;
        }
        let mut latest = series.moment(first);
        for rule in &parsed.rules {
            let last = match rule.ends {
                Ends::Never => return None,
                Ends::On(until) => series.last_by(until),
                Ends::After(_) => *series.walk(rule, None, DateTime::MAX).last().unwrap_or(&series.start),
            };
            let last = if series.all_day {
                // The end of an all-day instance's day.
                add_days(last.date(), 1).to_datetime(Time::midnight())
            } else {
                last
            };
            latest = latest.max(instant(last, zone));
        }
        for &addition in &parsed.additions {
            latest = latest.max(series.moment(series.placed(addition)));
        }
        Some(latest)
    }

    /// The series split at `at`, one of its instances after its first: the lines that end it just
    /// before `at`, and the lines that carry it on from `at` as a new series. A rule ending after a
    /// count keeps, in each part, the instances that fall in it; one with a last day or none ends
    /// before `at` and goes on as it was. A rule that has ended by `at` stays with the first part:
    /// a split never lengthens a series. `RDATE` dates go with the part they fall in; `EXDATE` and
    /// `EXRULE` lines go with both.
    ///
    /// None when `at` is the series' first instance or before it, when a rule can't be read, or
    /// when nothing of the series is left from `at` on.
    pub fn split(&self, at: InstanceStart, first: InstanceStart, zone: &TimeZone) -> Option<(Recurrence, Recurrence)> {
        let series = Series::new(first, zone);
        let (split, end_before) = match (first, at) {
            (InstanceStart::Day(first), InstanceStart::Day(day)) if day > first => {
                (day.to_datetime(Time::midnight()), Until::Date(add_days(day, -1)))
            }
            (InstanceStart::At(first), InstanceStart::At(moment)) if moment > first => {
                let before = moment.saturating_sub(SignedDuration::from_secs(1)).unwrap_or(moment);
                (zone.to_datetime(moment), Until::At(before))
            }
            _ => return None,
        };
        let is_before = |instance: InstanceStart| match instance {
            InstanceStart::Day(day) => day < split.date(),
            InstanceStart::At(moment) => zone.to_datetime(moment) < split,
        };
        let (mut ending, mut following) = (Vec::new(), Vec::new());
        for line in &self.lines {
            match kind_of(line) {
                LineKind::Rule => {
                    let mut rule = rule_of(line)?;
                    match rule.ends {
                        Ends::After(count) => {
                            let before = series.walk(&rule, None, split).len();
                            let before = u32::try_from(before).unwrap_or(u32::MAX).min(count);
                            if before < count {
                                following.push(rule_line(&Rule { ends: Ends::After(count - before), ..rule.clone() }));
                                rule.ends = Ends::After(before);
                            }
                        }
                        // Ended before the split: nothing of it goes on.
                        Ends::On(until) if series.last_by(until) < split => {}
                        Ends::On(_) | Ends::Never => {
                            following.push(rule_line(&rule));
                            rule.ends = Ends::On(end_before);
                        }
                    }
                    ending.push(rule_line(&rule));
                }
                LineKind::Dates => {
                    let Some(values) = date_list(line, series.all_day, zone) else {
                        // Dates Ore can't place stay where they were.
                        ending.push(line.clone());
                        continue;
                    };
                    let head = &line[..line.len() - values_text(line).len()];
                    let (before, after): (Vec<_>, Vec<_>) =
                        values.into_iter().partition(|(_, start)| is_before(*start));
                    let joined = |values: Vec<(String, InstanceStart)>| {
                        let texts: Vec<String> = values.into_iter().map(|(text, _)| text).collect();
                        format!("{head}{}", texts.join(","))
                    };
                    if !before.is_empty() {
                        ending.push(joined(before));
                    }
                    if !after.is_empty() {
                        following.push(joined(after));
                    }
                }
                LineKind::ExclusionRule | LineKind::ExclusionDates | LineKind::Other => {
                    ending.push(line.clone());
                    following.push(line.clone());
                }
            }
        }
        let continues = following.iter().any(|line| matches!(kind_of(line), LineKind::Rule | LineKind::Dates));
        continues.then_some((Recurrence { lines: ending }, Recurrence { lines: following }))
    }

    /// The same recurrence with `rule` for its rule: the dates it leaves out or adds stay, so a
    /// series' deleted instances don't come back when its repeat is chosen again.
    pub fn replacing_rule(&self, rule: &Rule) -> Recurrence {
        let others = self.lines.iter().filter(|line| kind_of(line) != LineKind::Rule).cloned();
        Recurrence { lines: std::iter::once(rule_line(rule)).chain(others).collect() }
    }

    /// The recurrence of a series whose first day moved from `old` to `new`: a rule that takes its
    /// day from the first day moves with it ([`repeat::following`]), weekly on that weekday alone
    /// or monthly on its date or its weekday's place, so a series moved a day on still repeats
    /// where it went. Any other line stays as written.
    pub fn moving_first_day(&self, old: Date, new: Date) -> Recurrence {
        let lines = self.lines.iter().map(|line| {
            let moved = (old != new && kind_of(line) == LineKind::Rule)
                .then(|| rule_of(line))
                .flatten()
                .and_then(|rule| Some(repeat::following(&rule, old, new)).filter(|moved| *moved != rule));
            match moved {
                Some(rule) => rule_line(&rule),
                None => line.clone(),
            }
        });
        Recurrence { lines: lines.collect() }
    }
}

/// `rule` as a recurrence line.
fn rule_line(rule: &Rule) -> String {
    format!("RRULE:{rule}")
}

/// The value part of a line: what follows its name and parameters.
fn values_text(line: &str) -> &str {
    Property::read(line).map_or("", |property| &line[line.len() - property.value.len()..])
}

/// The values of an `RDATE` or `EXDATE` line, each as written with the instance it names:
/// `EXDATE;TZID=America/New_York:20261026T090000,20261102T090000`, `EXDATE;VALUE=DATE:20261026`,
/// `EXDATE:20261026T130000Z`. None for a line Ore can't read, such as one of periods.
fn date_list(line: &str, all_day: bool, zone: &TimeZone) -> Option<Vec<(String, InstanceStart)>> {
    let property = Property::read(line).ok()?;
    if property
        .param_value("VALUE")
        .is_some_and(|kind| !["DATE", "DATE-TIME"].iter().any(|k| kind.eq_ignore_ascii_case(k)))
    {
        return None;
    }
    let value_zone = property.param_value("TZID").and_then(zone_named).unwrap_or_else(|| zone.clone());
    property
        .value
        .split(',')
        .map(|text| {
            let value = Property { value: text.trim().to_owned(), ..property.clone() };
            let start = match value.moment()? {
                Moment::Date(day) => InstanceStart::Day(day),
                Moment::At(at) if all_day => InstanceStart::Day(value_zone.to_datetime(at).date()),
                Moment::At(at) => InstanceStart::At(at),
                Moment::Local { at, .. } if all_day => InstanceStart::Day(at.date()),
                Moment::Local { at, .. } => InstanceStart::At(instant(at, &value_zone)),
            };
            Some((text.to_owned(), start))
        })
        .collect()
}

#[cfg(test)]
mod tests;
