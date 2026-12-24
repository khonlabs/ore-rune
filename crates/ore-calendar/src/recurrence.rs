//! A series' recurrence as calendars keep it: RFC 5545 `RRULE`, `EXRULE`, `RDATE` and `EXDATE`
//! lines. The lines are kept as written, and written back untouched unless the person changes the
//! recurrence, so nothing Ore can't read is lost; [`Recurrence::starts`] places the instances of
//! what it can.

use std::collections::HashSet;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::ical::{Moment, Property};
use crate::rule::{Ends, Rule};
use crate::time::{InstanceStart, Window, add_days, instant, zone_named};

mod moved;
mod series;

pub use moved::SeriesMove;
use series::{Series, whole_day};

/// Room either side of a window for an all-day instance, whose day is read in the person's zone
/// and not the series'.
const TO_SPARE: SignedDuration = SignedDuration::from_hours(24);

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

    /// The recurrence read for a series first at `first`, counting in `zone`: ready to say where its
    /// instances are in any stretch of time.
    ///
    /// `first` is its first instance unless its rule ends sooner, as Google Calendar leaves a series
    /// with none left.
    pub fn instances(&self, first: InstanceStart, zone: &TimeZone) -> Instances {
        let series = Series::new(first, zone);
        let parsed = self.parsed(series.is_all_day(), zone);
        // A series with no rule has its first instance, and the dates added.
        let alone = parsed.rules.is_empty().then_some(first);
        let given = alone.into_iter().chain(parsed.additions.iter().map(|&date| series.named_by(date))).collect();
        let left_out = parsed.exclusions.iter().map(|&date| series.named_by(date)).collect();
        Instances { rules: parsed.rules, exclusion_rules: parsed.exclusion_rules, given, left_out, series }
    }

    /// [`Instances::starts`], for a series placed this once.
    pub fn starts(
        &self,
        first: InstanceStart,
        zone: &TimeZone,
        length: SignedDuration,
        window: Window,
    ) -> Vec<InstanceStart> {
        self.instances(first, zone).starts(length, window)
    }

    /// When the last instance starts, to tell a series that is over; None when it repeats forever or
    /// holds a line Ore can't read.
    pub fn last_start(&self, first: InstanceStart, zone: &TimeZone) -> Option<Timestamp> {
        let parsed = self.parsed(matches!(first, InstanceStart::Day(_)), zone);
        if !parsed.unreadable.is_empty() || parsed.rules.iter().any(|rule| rule.ends == Ends::Never) {
            return None;
        }
        let ever = Window::new(Timestamp::MIN, Timestamp::MAX);
        let last = self.starts(first, zone, SignedDuration::ZERO, ever).last().copied();
        Some(last.unwrap_or(first).first_moment(zone))
    }

    /// Whether a series first at `first` that repeats so has an instance at `start`, counted in `zone`.
    pub(crate) fn makes(&self, first: InstanceStart, start: InstanceStart, zone: &TimeZone) -> bool {
        let moment = start.first_moment(zone);
        let around = Window::new(moment, just_after(moment));
        self.starts(first, zone, SignedDuration::ZERO, around).contains(&start)
    }

    /// Where the instance someone found at `at` is in a series first at `first`: there while the
    /// series has one there, else at the time it has now, on that day.
    pub(crate) fn found_at(&self, first: InstanceStart, at: InstanceStart, zone: &TimeZone) -> InstanceStart {
        let series = Series::new(first, zone);
        if self.makes(first, at, zone) { at } else { series.on(series.day_of(at)) }
    }

    /// The series split at `at`, one of its instances after its first: the lines that end it before
    /// `at`, and the lines that carry it on from there as a new series. A rule ending after a count
    /// keeps, in each part, the instances that fall in it; one with a last day or none ends with the
    /// last day before and goes on as it was. A rule that has ended by `at` stays with the first
    /// part: a split never lengthens a series. `RDATE` dates go with the part they fall in; `EXDATE`
    /// and `EXRULE` lines go with both.
    ///
    /// None when `at` is the series' first instance or before it, when a rule can't be read, or when
    /// nothing of the series is left from `at` on. No lines carry it on when none would make the
    /// same instances: `at` is a date added to the series, which its rule passes by, or is put off
    /// by the clocks to an hour of its own, or the rule of the dates left out counts from the first.
    pub fn split(
        &self,
        at: InstanceStart,
        first: InstanceStart,
        zone: &TimeZone,
    ) -> Option<(Recurrence, Option<Recurrence>)> {
        let series = Series::new(first, zone);
        let is_later = match (first, at) {
            (InstanceStart::Day(first), InstanceStart::Day(day)) => day > first,
            (InstanceStart::At(first), InstanceStart::At(moment)) => moment > first,
            _ => false,
        };
        if !is_later {
            return None;
        }
        let day = series.day_of(at);
        let last_before = series.ending_with(if series.on(day) < at { day } else { add_days(day, -1) });
        let (mut ending, mut following) = (Vec::new(), Vec::new());
        let mut goes_on_alike = true;
        for line in &self.lines {
            match kind_of(line) {
                LineKind::Rule => {
                    let rule = rule_of(line)?;
                    let Some(next) = series.next_from(&rule, at) else {
                        // Ended before the split: nothing of it goes on.
                        ending.push(line.clone());
                        continue;
                    };
                    goes_on_alike &= next == at && series.is_on_time(at);
                    let (ends, goes_on) = match rule.ends {
                        Ends::After(count) => {
                            let before = rule.dates(series.first_day()).take_while(|&day| series.on(day) < at).count();
                            let before = u32::try_from(before).unwrap_or(u32::MAX);
                            (Ends::After(before), Ends::After(count.saturating_sub(before)))
                        }
                        ends @ (Ends::Never | Ends::On(_)) => (last_before, ends),
                    };
                    ending.push(rule_line(&Rule { ends, ..rule.clone() }));
                    following.push(rule_line(&Rule { ends: goes_on, ..rule }));
                }
                LineKind::Dates => {
                    let Some(values) = date_list(line, series.is_all_day(), zone) else {
                        // Dates Ore can't place stay where they were.
                        ending.push(line.clone());
                        continue;
                    };
                    let head = &line[..line.len() - values_text(line).len()];
                    let (before, after): (Vec<_>, Vec<_>) =
                        values.into_iter().partition(|(_, date)| series.named_by(*date) < at);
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
                    let counts_anew = |rule: Rule| rule.counts_from_its_start() || !series.is_on_time(at);
                    goes_on_alike &= !rule_of(line).is_some_and(counts_anew);
                    ending.push(line.clone());
                    following.push(line.clone());
                }
            }
        }
        let is_left = following.iter().any(|line| matches!(kind_of(line), LineKind::Rule | LineKind::Dates));
        let following = goes_on_alike.then_some(Recurrence { lines: following });
        is_left.then_some((Recurrence { lines: ending }, following))
    }

    /// The same recurrence with `rule` for its rule: the dates it leaves out or adds stay, so a
    /// series' deleted instances don't come back when its repeat is chosen again.
    pub fn replacing_rule(&self, rule: &Rule) -> Recurrence {
        let others = self.lines.iter().filter(|line| kind_of(line) != LineKind::Rule).cloned();
        Recurrence { lines: std::iter::once(rule_line(rule)).chain(others).collect() }
    }
}

/// A series' recurrence read ([`Recurrence::instances`]).
#[derive(Clone, Debug)]
pub struct Instances {
    series: Series,
    rules: Vec<Rule>,
    exclusion_rules: Vec<Rule>,
    /// Those no rule makes: the dates added, and the first of a series with no rule.
    given: Vec<InstanceStart>,
    /// The dates left out.
    left_out: HashSet<InstanceStart>,
}

impl Instances {
    /// The zone the series counts in.
    pub fn zone(&self) -> &TimeZone {
        &self.series.zone
    }

    /// Where the series' instances start, in order: those that may still be under way at the
    /// window's start (starting up to `length` before it) to those that start before its end, with
    /// a day to spare either side for the zones all-day instances are read in. The caller checks
    /// each against the window exactly.
    pub fn starts(&self, length: SignedDuration, window: Window) -> Vec<InstanceStart> {
        let Self { series, rules, exclusion_rules, given, left_out } = self;
        let within = Window::new(
            window.start.saturating_sub(length.saturating_add(TO_SPARE)).unwrap_or(window.start),
            window.end.saturating_add(TO_SPARE).unwrap_or(window.end),
        );
        let ruled = rules.iter().flat_map(|rule| series.placed(rule, rule.dates(series.first_day()), within));
        let given = given.iter().copied().filter(|start| within.contains(start.first_moment(&series.zone)));
        let mut starts: Vec<InstanceStart> = ruled.chain(given).collect();
        starts.sort_unstable();
        starts.dedup();
        starts.retain(|start| !left_out.contains(start));
        if let Some(last) = starts.last().filter(|_| !exclusion_rules.is_empty()) {
            let among = Window { end: just_after(last.first_moment(&series.zone)), ..within };
            let taken_out = |rule| series.placed(rule, rule.picked_dates(series.first_day()), among);
            let taken_out: HashSet<InstanceStart> = exclusion_rules.iter().flat_map(taken_out).collect();
            starts.retain(|start| !taken_out.contains(start));
        }
        starts
    }
}

/// The second after `at`.
fn just_after(at: Timestamp) -> Timestamp {
    at.saturating_add(SignedDuration::from_secs(1)).unwrap_or(at)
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
                Moment::At(at) if all_day => InstanceStart::Day(whole_day(at, &value_zone)),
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
