//! When the event happens, as the editor changes it: all day or at a time, its start and end as
//! the person's clock shows them, and how it repeats.

use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use super::Draft;
use crate::describe::describe;
use crate::event::Series;
use crate::layout::days_of;
use crate::recurrence::Recurrence;
use crate::repeat::{self, CustomRepeat, Repeat};
use crate::rule::Rule;
use crate::time::{EventTime, add_days, instant, zone_named};

/// How an event repeats, as an editor offers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Repeating {
    /// It happens once.
    Never,
    Preset(Repeat),
    /// Some other way, in words; or in a way Ore can't show, kept as it is.
    Custom(String),
}

/// What a repeat Ore can't read is called: it stays as it is unless another is chosen.
const UNREADABLE: &str = "Repeats in a way Ore can’t show. It’s kept as it is.";

/// The time of day an event of whole days starts at when it is given a time, having had none.
const WORKING_DAY_STARTS: Time = Time::constant(9, 0, 0, 0);

/// When a new event made on `day` starts, in `zone`: today at the next half hour (from 23:30,
/// now), any other day at 09:00.
pub fn new_event_start(day: Date, now: Timestamp, zone: &TimeZone) -> Timestamp {
    let local = zone.to_datetime(now);
    if day != local.date() {
        return instant(day.to_datetime(WORKING_DAY_STARTS), zone);
    }
    let minute = i64::from(local.hour()) * 60 + i64::from(local.minute());
    let next = (minute / 30 + 1) * 30;
    // The next half hour is tomorrow's: now, to the minute.
    let minutes = if next < 24 * 60 { next } else { minute };
    instant(day.to_datetime(Time::midnight()).saturating_add(SignedDuration::from_mins(minutes)), zone)
}

impl Draft {
    /// The start as the editor shows it on the clocks of `zone`: an all-day event's first day.
    pub fn starts(&self, zone: &TimeZone) -> DateTime {
        match &self.event.time {
            EventTime::AllDay { start, .. } => start.to_datetime(Time::midnight()),
            EventTime::Timed { start, .. } => zone.to_datetime(*start),
        }
    }

    /// The end as the editor shows it on the clocks of `zone`: an all-day event's last day, which
    /// its time holds as the day after.
    pub fn ends(&self, zone: &TimeZone) -> DateTime {
        match &self.event.time {
            EventTime::AllDay { start, end } => (*start).max(add_days(*end, -1)).to_datetime(Time::midnight()),
            EventTime::Timed { end, .. } => zone.to_datetime(*end),
        }
    }

    /// Makes the event all-day, over the days it touches on the clocks of `zone`; or gives it a time
    /// again on the days it covers ([`over_days`]): the times of day it had, else 09:00 to 10:00.
    pub fn set_all_day(&mut self, all_day: bool, zone: &TimeZone) {
        if all_day == self.event.time.is_all_day() {
            return;
        }
        let (first, last) = days_of(&self.event.time, zone);
        let time = if all_day {
            self.timed = Some(self.event.time.clone());
            EventTime::AllDay { start: first, end: add_days(last, 1) }
        } else {
            let had = self.timed.clone().unwrap_or_else(|| {
                let start = instant(first.to_datetime(WORKING_DAY_STARTS), zone);
                let end = start.saturating_add(SignedDuration::from_hours(1)).unwrap_or(start);
                EventTime::timed(start, end, zone.iana_name())
            });
            over_days(had, first, last, zone)
        };
        self.set_time(time, zone);
    }

    /// Moves the start to `at` on the clocks of `zone`, keeping the event's length: an all-day
    /// event's start to the day of `at`, over as many days as before.
    pub fn set_start(&mut self, at: DateTime, zone: &TimeZone) {
        let time = match &self.event.time {
            EventTime::AllDay { start, end } => {
                let days = end.since(*start).map_or(1, |span| span.get_days()).max(1);
                EventTime::AllDay { start: at.date(), end: add_days(at.date(), days) }
            }
            EventTime::Timed { start, end, zone: start_zone, end_zone } => {
                let moved = instant(at, zone);
                EventTime::Timed {
                    start: moved,
                    end: moved.saturating_add(end.duration_since(*start)).unwrap_or(moved),
                    zone: start_zone.clone(),
                    end_zone: end_zone.clone(),
                }
            }
        };
        self.set_time(time, zone);
    }

    /// Moves the end to `at` on the clocks of `zone`, never before the start: an all-day event's
    /// last day to the day of `at`. An event with a time ends at the first such time of day after
    /// its start where `at` comes before it, and where only the time of day of one shorter than a
    /// day changed: one from 23:00 set to end at 01:00 ends the day after, and at 23:30 the same
    /// evening again.
    pub fn set_end(&mut self, at: DateTime, zone: &TimeZone) {
        let shown = self.ends(zone);
        self.event.time = match &self.event.time {
            EventTime::AllDay { start, .. } => {
                EventTime::AllDay { start: *start, end: add_days(at.date().max(*start), 1) }
            }
            EventTime::Timed { start, end, zone: start_zone, end_zone } => {
                let within_a_day = end.duration_since(*start) < SignedDuration::from_hours(24);
                let first = first_after(at.time(), zone.to_datetime(*start));
                let to = if at < first || (within_a_day && at.date() == shown.date()) { first } else { at };
                EventTime::Timed {
                    start: *start,
                    end: instant(to, zone).max(*start),
                    zone: start_zone.clone(),
                    end_zone: end_zone.clone(),
                }
            }
        };
    }

    /// The event's own zone when its clock reads otherwise than `zone`'s at its start: the times
    /// shown are on the person's clock, and this says the event was written on another.
    pub fn other_zone(&self, zone: &TimeZone) -> Option<&str> {
        let EventTime::Timed { start, zone: Some(name), .. } = &self.event.time else { return None };
        let own = zone_named(name)?;
        (own.to_offset(*start) != zone.to_offset(*start)).then_some(name.as_str())
    }

    /// The day the event, or its series, starts on, on the clock it counts on (its own, else
    /// `zone`'s): what its repeats are read from.
    pub fn first_day(&self, zone: &TimeZone) -> Date {
        match &self.event.time {
            EventTime::AllDay { start, .. } => *start,
            EventTime::Timed { start, .. } => self.series_zone(zone).to_datetime(*start).date(),
        }
    }

    /// How the event repeats; None for one instance of a series, which repeats as its series does.
    pub fn repeating(&self, zone: &TimeZone) -> Option<Repeating> {
        match &self.event.series {
            Series::Instance { .. } => None,
            Series::Single => Some(Repeating::Never),
            Series::Recurring(recurrence) => {
                let series_zone = self.series_zone(zone);
                let first = self.first_day(zone);
                let parsed = recurrence.parsed(self.event.time.is_all_day(), &series_zone);
                Some(match parsed.editable_rule() {
                    Some(rule) => match Repeat::of(rule, first) {
                        Some(repeat) => Repeating::Preset(repeat),
                        None => Repeating::Custom(describe(rule, first, &series_zone)),
                    },
                    None => Repeating::Custom(UNREADABLE.to_owned()),
                })
            }
        }
    }

    /// Makes the event repeat as `repeat` says from its first day, or happen once.
    pub fn set_repeat(&mut self, repeat: Option<Repeat>, zone: &TimeZone) {
        let rule = repeat.map(|repeat| repeat.rule(self.first_day(zone)));
        self.set_rule(rule, zone);
    }

    /// The repeat of the person's own a sheet opens on: the series' rule, or weekly on the first
    /// day's weekday in weeks that start on `week_start`, the day the person's do.
    pub fn custom_repeat(&self, week_start: Weekday, zone: &TimeZone) -> CustomRepeat {
        let rule = match &self.event.series {
            Series::Recurring(recurrence) => self.editable_rule(recurrence, zone),
            Series::Single | Series::Instance { .. } => None,
        };
        CustomRepeat::of(rule.as_ref(), self.first_day(zone), week_start, &self.series_zone(zone))
    }

    /// Makes the event repeat as the person's own `custom` says from its first day.
    pub fn set_custom_repeat(&mut self, custom: &CustomRepeat, zone: &TimeZone) {
        let rule = custom.rule(self.first_day(zone), self.event.time.is_all_day(), &self.series_zone(zone));
        self.set_rule(Some(rule), zone);
    }

    /// Makes the event repeat by `rule`, or happen once. The rule it has already changes nothing; a
    /// series whose rule could be shown keeps the dates it leaves out, and one instance of a series
    /// can't choose.
    fn set_rule(&mut self, rule: Option<Rule>, zone: &TimeZone) {
        self.event.series = match (&self.event.series, rule) {
            (Series::Instance { .. }, _) | (Series::Single, None) => return,
            (Series::Recurring(_), None) => Series::Single,
            (Series::Single, Some(rule)) => Series::Recurring(Recurrence::of(&rule)),
            (Series::Recurring(recurrence), Some(rule)) => match self.editable_rule(recurrence, zone) {
                Some(current) if current == rule => return,
                Some(_) => Series::Recurring(recurrence.replacing_rule(&rule)),
                None => Series::Recurring(Recurrence::of(&rule)),
            },
        };
    }

    /// Changes the time, and a repeat chosen in this editor with it when the first day moves: weekly
    /// on the new weekday, monthly on the new date ([`repeat::following`]), its last day no sooner
    /// than the new first day, and a day or a moment as the event is ([`repeat::ending_no_sooner_than`]). A
    /// repeat the series already had stays as it is: moving one of its events keeps it, and the
    /// store moves the day it repeats on with its time.
    pub(super) fn set_time(&mut self, time: EventTime, zone: &TimeZone) {
        let old = self.first_day(zone);
        self.event.time = time;
        let chosen_here = self.is_new() || self.event.series != self.original.series;
        let Series::Recurring(recurrence) = &self.event.series else { return };
        if !chosen_here {
            return;
        }
        if let Some(rule) = self.editable_rule(recurrence, zone) {
            let first = self.first_day(zone);
            let following = repeat::following(&rule, old, first);
            let all_day = self.event.time.is_all_day();
            let following = repeat::ending_no_sooner_than(following, first, all_day, &self.series_zone(zone));
            self.event.series = Series::Recurring(recurrence.replacing_rule(&following));
        }
    }

    /// The one plain rule of `recurrence` an editor can change, read on the event's clock.
    fn editable_rule(&self, recurrence: &Recurrence, zone: &TimeZone) -> Option<Rule> {
        recurrence.parsed(self.event.time.is_all_day(), &self.series_zone(zone)).editable_rule().cloned()
    }

    /// The clock the event counts its days on: its own zone, else `zone`.
    fn series_zone(&self, zone: &TimeZone) -> TimeZone {
        self.event.time.zone().unwrap_or_else(|| zone.clone())
    }
}

/// `time`, one with a time of day, over the days `first` to `last` on the clocks of `zone`: moved as
/// many days as its first day moves, on its own clock, which may be a day ahead or behind; as long
/// as it was, and as many days longer or shorter as they are more or fewer than it covered. One
/// that would end before it starts keeps its length instead.
fn over_days(time: EventTime, first: Date, last: Date, zone: &TimeZone) -> EventTime {
    let EventTime::Timed { start, end, zone: start_zone, end_zone } = &time else { return time };
    let clock = time.zone().unwrap_or_else(|| zone.clone());
    let on = |at: Timestamp, days: i32| match days {
        // The same moment, though the clocks show its time twice that night.
        0 => at,
        days => {
            let local = clock.to_datetime(at);
            instant(add_days(local.date(), days).to_datetime(local.time()), &clock)
        }
    };
    let (had_first, had_last) = days_of(&time, zone);
    let moved = on(*start, days_between(had_first, first));
    let ends = moved.saturating_add(end.duration_since(*start)).unwrap_or(moved);
    let stretched = on(ends, days_between(first, last) - days_between(had_first, had_last));
    EventTime::Timed {
        start: moved,
        end: if stretched < moved { ends } else { stretched },
        zone: start_zone.clone(),
        end_zone: end_zone.clone(),
    }
}

/// The days from `from` to `to`, negative when `to` comes first.
fn days_between(from: Date, to: Date) -> i32 {
    from.until(to).map_or(0, |span| span.get_days())
}

/// The first moment at or after `start`, to the minute, at the time of day `time`.
fn first_after(time: Time, start: DateTime) -> DateTime {
    let to_the_minute = |time: Time| (time.hour(), time.minute());
    let days = i32::from(to_the_minute(time) < to_the_minute(start.time()));
    add_days(start.date(), days).to_datetime(time)
}

#[cfg(test)]
mod tests;
