//! What a sentence has said of when, piece by piece, and when the event happens by all of it.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use super::When;
use super::clock::{Clock, DAY, Hint, Part};
use super::day::{Day, Every, in_week, run};
use crate::repeat::ending_with;
use crate::rule::{Ends, Rule};
use crate::time::{add_days, instant, minutes_after};

/// A part of the sentence that says when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Piece {
    /// A day, and the part of it when that is said with it: "tomorrow", "Friday morning", "tonight".
    Day(Day, Option<Part>),
    /// From one day to another.
    Days(Day, Day),
    /// The last day of what repeats, or the day and the time it ends.
    Until(Day, Option<Clock>),
    /// How often it comes again, and in which part of the day: "every Monday", "every morning".
    Every(Every, Option<Part>),
    /// A part of the day alone: "in the morning".
    Part(Part),
    Time(Time),
    /// How long, in minutes.
    Length(i32),
    AllDay,
}

impl Piece {
    /// Whether hours alone after it ("Friday 9-10") are its times.
    pub(super) fn names_a_day(self) -> bool {
        matches!(self, Self::Day(..) | Self::Days(..) | Self::Every(..))
    }
}

/// The time the words give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Time {
    At(Clock),
    /// From one time to another.
    Span(Clock, Clock),
    /// So many minutes from now: "in 2 hours".
    Soon(i32),
}

/// What the sentence has said of when, so far.
#[derive(Debug)]
pub(super) struct Said {
    today: Date,
    day: Option<Day>,
    /// The last day, of a run of them from `day`.
    last_day: Option<Day>,
    every: Option<Every>,
    /// The last day it comes again by.
    until: Option<Day>,
    part: Option<Part>,
    time: Option<Time>,
    length: Option<i32>,
    all_day: bool,
}

impl Said {
    /// Nothing yet, as of `today`.
    pub(super) fn new(today: Date) -> Self {
        Self {
            today,
            day: None,
            last_day: None,
            every: None,
            until: None,
            part: None,
            time: None,
            length: None,
            all_day: false,
        }
    }

    /// Takes `piece` in, unless the sentence has said that already: then the words stay in the
    /// title.
    pub(super) fn take(&mut self, piece: Piece) -> bool {
        match piece {
            Piece::Day(day, part) => return self.take_day(day, part),
            Piece::Days(first, last) if self.day.is_none() && run(first, last, self.today).is_some() => {
                (self.day, self.last_day) = (Some(first), Some(last));
            }
            Piece::Until(last, end) => return self.take_end(last, end),
            Piece::Every(every, part) if self.every.is_none() => {
                self.every = Some(every);
                self.part = self.part.or(part);
            }
            Piece::Part(part) if self.part.is_none() => self.part = Some(part),
            Piece::Time(time) if self.time.is_none() => self.time = Some(time),
            Piece::Length(minutes) if self.length.is_none() => self.length = Some(minutes),
            Piece::AllDay if !self.all_day => self.all_day = true,
            _ => return false,
        }
        true
    }

    /// Places what is of one day at `clock`, unless the sentence has said a time of it.
    pub(super) fn usually_at(&mut self, clock: Clock) {
        if self.time.is_none() && self.part.is_none() && self.last_day.is_none() {
            self.time = Some(Time::At(clock));
        }
    }

    /// Takes in the `last` day of what repeats, or the day and the time `end` of what began at a time
    /// of a day.
    fn take_end(&mut self, last: Day, end: Option<Clock>) -> bool {
        match (end, self.day, self.last_day, self.time) {
            (None, ..) if self.every.is_some() && self.until.is_none() => self.until = Some(last),
            (Some(end), Some(day), None, Some(Time::At(start)))
                if self.every.is_none() && run(day, last, self.today).is_some() =>
            {
                (self.last_day, self.time) = (Some(last), Some(Time::Span(start, end)));
            }
            _ => return false,
        }
        true
    }

    /// Takes a day in. A weekday said beside the date it falls on ("Mon 14 Dec") says nothing more.
    fn take_day(&mut self, day: Day, part: Option<Part>) -> bool {
        let falls_on = |date: Day, weekday| date.on(self.today).is_some_and(|date| date.weekday() == weekday);
        match (self.day, day) {
            (None, Day::Weekday { weekday, .. })
                if self
                    .every
                    .is_some_and(|every| every.weekdays.contains(&true) && !every.weekdays[in_week(weekday)]) =>
            {
                return false;
            }
            (None, _) if day.on(self.today).is_some() => self.day = Some(day),
            (Some(Day::Weekday { weekday, next_week: false }), date @ (Day::Date { .. } | Day::OfMonth { .. }))
                if self.last_day.is_none() && falls_on(date, weekday) =>
            {
                self.day = Some(date);
            }
            (Some(date @ (Day::Date { .. } | Day::OfMonth { .. })), Day::Weekday { weekday, next_week: false })
                if falls_on(date, weekday) => {}
            _ => return false,
        }
        self.part = self.part.or(part);
        true
    }

    /// When the event happens, as of `now` in `zone`, and the rule it comes again by when it does;
    /// `hint` is what its title tells of a time without a half.
    pub(super) fn when(&self, hint: Option<Hint>, now: Timestamp, zone: &TimeZone) -> (When, Option<Rule>) {
        let local = zone.to_datetime(now);
        let clocks = self.clocks(hint);
        let passed = clocks.is_some_and(|(from, _)| i32::from(local.hour()) * 60 + i32::from(local.minute()) >= from);
        let (first, last) = self.days(passed);
        // "Every Monday from Dec 21 to Jan 25": days further apart than it takes to come again are
        // those it comes again within.
        let within = self.every.filter(|every| last >= add_days(first, every.round())).map(|_| last);
        let last = if within.is_some() { first } else { last };
        let rule = self.every.map(|every| {
            let until = self.until.and_then(|until| until.on(if until.is_from_today() { self.today } else { first }));
            let until = until.map(|until| until.max(first)).or(within);
            // The night of a day it comes again on goes on into the next.
            let nights = clocks.map_or(0, |(from, _)| from / DAY);
            let ends = until.map_or(Ends::Never, |day| {
                let day = add_days(day, nights);
                ending_with(day, clocks.is_none(), zone)
            });
            Rule { ends, ..every.later(nights).rule(add_days(first, nights)) }
        });
        // Minutes into a day, on its clocks.
        let at = |day: Date, minutes: i32| {
            let midnight = day.to_datetime(jiff::civil::Time::midnight());
            instant(midnight.saturating_add(SignedDuration::from_mins(minutes.into())), zone)
        };
        let when = match (clocks, self.time, self.length) {
            (Some((from, to)), _, length) => {
                let start = at(first, from);
                match (to, length) {
                    // Over a run of days, the end is on the last one's own clock.
                    (Some(to), _) if last > first => When::Between(start, at(last, to % DAY).max(start)),
                    (Some(to), _) => When::Between(start, at(first, to)),
                    // Whole days on the clock, and hours as they pass.
                    (None, Some(length)) if length % DAY == 0 => When::Between(start, at(first, from + length)),
                    (None, Some(length)) => When::Between(start, minutes_after(start, length)),
                    (None, None) if last > first => When::Between(start, at(add_days(last, 1), 0)),
                    (None, None) => When::From(start),
                }
            }
            (None, Some(Time::Soon(minutes)), length) if !self.all_day => {
                // From the minute it is.
                let now = Timestamp::from_second(now.as_second().div_euclid(60) * 60).unwrap_or(now);
                let start = minutes_after(now, minutes);
                match length {
                    Some(length) => When::Between(start, minutes_after(start, length)),
                    None => When::From(start),
                }
            }
            (None, _, Some(length)) if length % DAY == 0 && last == first => {
                When::Days { start: first, end: add_days(first, length / DAY) }
            }
            (None, _, Some(minutes)) if !self.all_day && last == first => When::For { day: first, minutes },
            _ if self.all_day || self.day.is_some() || self.every.is_some() => {
                When::Days { start: first, end: add_days(last, 1) }
            }
            _ => When::Unsaid,
        };
        (when, rule)
    }

    /// When it starts, and ends when that was said, in minutes into its first and its last day;
    /// None when nothing said of a time of day.
    fn clocks(&self, hint: Option<Hint>) -> Option<(i32, Option<i32>)> {
        if self.all_day {
            return None;
        }
        let told = |clock: Clock| hint.filter(|_| self.part.is_none()).map_or(clock, |hint| clock.told_by(hint));
        match (self.time, self.part) {
            (Some(Time::At(clock)), part) => Some((told(clock).minutes(part), None)),
            (Some(Time::Span(start, end)), part) => {
                let (from, to) = Clock::span(if end.is_sure() { start } else { told(start) }, end, part);
                Some((from, Some(to)))
            }
            (Some(Time::Soon(_)), _) | (None, None) => None,
            (None, Some(part)) => Some((part.usual(), None)),
        }
    }

    /// Its first and last days. One whose time has `passed` today is tomorrow's, or, of a weekday
    /// or a day of the month, the next one's.
    fn days(&self, passed: bool) -> (Date, Date) {
        let tomorrow = add_days(self.today, 1);
        let earliest = if passed { tomorrow } else { self.today };
        if let (Some(first), Some(last)) = (self.day, self.last_day)
            && let Some(run) = run(first, last, self.today)
        {
            return run;
        }
        let day = match self.day {
            Some(day @ (Day::Weekday { next_week: false, .. } | Day::OfMonth { .. })) => day.on(earliest),
            Some(day) => day.on(self.today),
            None => None,
        };
        let day = day.unwrap_or(earliest);
        let day = self.every.map_or(day, |every| every.first_from(day));
        (day, day)
    }
}
