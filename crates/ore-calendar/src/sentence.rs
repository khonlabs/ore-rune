//! A new event in a sentence, as Apple Calendar's Quick Event and Google Calendar's quick add read
//! one: "Lunch with Mai tomorrow at noon", "Standup Mon 9:30-9:45am", "ประชุมทีม พรุ่งนี้ บ่าย 2".
//! The words that say when it happens are taken out, in English or in Thai, and the rest is its
//! title.
//!
//! A day alone makes it a whole day; a time alone puts it today, or tomorrow once that time has
//! passed; nothing said of when leaves it to the time a new event takes on today. A time without
//! am or pm reads as the afternoon from 1 to 7, and "tonight" reads any such time as the evening
//! (19:00 when no time is given). A weekday is the next one, today among them, and "next Friday"
//! the Friday of next week (Monday to Sunday). A date without its year is the next one to come.

use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::draft::{Draft, new_event_start, usual_time};
use crate::store::CalendarStore;
use crate::time::{EventTime, add_days, instant};

mod english;
mod scan;
mod thai;

use scan::At;

/// What a sentence says of a new event: its title, and when it happens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sentence {
    pub title: String,
    pub when: When,
}

/// When a sentence says an event happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// It says nothing of when.
    Unsaid,
    /// Whole days, `end` the day after the last.
    Days { start: Date, end: Date },
    /// From a moment, as long as new events usually are.
    From(Timestamp),
    /// From one moment to another.
    Between(Timestamp, Timestamp),
}

impl Sentence {
    /// What `words` say of a new event, as of `now` in `zone`.
    pub fn read(words: &str, now: Timestamp, zone: &TimeZone) -> Self {
        let lower = words.to_ascii_lowercase();
        let mut said = Said::default();
        let mut title = String::new();
        let mut kept_from = 0;
        let mut at = At::new(&lower, 0);
        while !at.is_end() {
            match piece(at) {
                Some((past, piece)) if said.take(piece) => {
                    title.push_str(&words[kept_from..at.i]);
                    title.push(' ');
                    kept_from = past.i;
                    at = past;
                }
                _ => at = at.next(),
            }
        }
        title.push_str(&words[kept_from..]);
        Self { title: tidy(&title), when: said.when(now, zone) }
    }

    /// When the event happens on the calendar new events go on, `now` in `zone` placing what the
    /// sentence leaves unsaid ([`new_event_start`], as long as that account's events usually are);
    /// None without a calendar to put it on.
    pub fn time(&self, store: &CalendarStore, now: Timestamp, zone: &TimeZone) -> Option<EventTime> {
        match self.when {
            When::Unsaid => usual_time(store, new_event_start(zone.to_datetime(now).date(), now, zone), zone),
            When::From(start) => usual_time(store, start, zone),
            When::Days { start, end } => store.default_calendar().map(|_| EventTime::AllDay { start, end }),
            When::Between(start, end) => {
                store.default_calendar().map(|_| EventTime::timed(start, end, zone.iana_name()))
            }
        }
    }

    /// A draft of the event on the calendar new events go on, at [`Sentence::time`]; None without
    /// a calendar to put it on.
    pub fn draft(
        &self,
        store: &CalendarStore,
        now: Timestamp,
        zone: &TimeZone,
        random: &mut impl FnMut() -> u128,
    ) -> Option<Draft> {
        let mut draft = Draft::new_at(store, self.time(store, now, zone)?, random)?;
        draft.set_title(self.title.clone());
        Some(draft)
    }
}

/// A day the words name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Day {
    /// So many days after today: today, tomorrow, in 3 days.
    After(i32),
    /// The next of a weekday, today among them; or, `next_week`, that weekday in the week after
    /// this one.
    Weekday { weekday: Weekday, next_week: bool },
    /// A date: the next one to come when no year is given.
    Date { month: i8, day: i8, year: Option<i16> },
}

impl Day {
    /// The date it names, as of `today`.
    fn on(self, today: Date) -> Option<Date> {
        let offset = |weekday: Weekday| i32::from(weekday.to_monday_zero_offset());
        match self {
            Self::After(days) => Some(add_days(today, days)),
            Self::Weekday { weekday, next_week: false } => {
                Some(add_days(today, (offset(weekday) - offset(today.weekday())).rem_euclid(7)))
            }
            Self::Weekday { weekday, next_week: true } => {
                Some(add_days(today, 7 + offset(weekday) - offset(today.weekday())))
            }
            Self::Date { month, day, year: Some(year) } => Date::new(year, month, day).ok(),
            // A leap day waits for the next leap year.
            Self::Date { month, day, year: None } => (today.year()..=today.year().saturating_add(8))
                .filter_map(|year| Date::new(year, month, day).ok())
                .find(|date| *date >= today),
        }
    }

    /// A date, when `month` and `day` make one in some year (`year` when given).
    fn date(month: u32, day: u32, year: Option<u32>) -> Option<Self> {
        let (month, day) = (i8::try_from(month).ok()?, i8::try_from(day).ok()?);
        let year = year.map(i16::try_from).transpose().ok()?;
        Date::new(year.unwrap_or(2024), month, day).ok()?;
        Some(Self::Date { month, day, year })
    }
}

/// A time of day the words name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Clock {
    hour: i8,
    minute: i8,
    half: Half,
}

/// Which half of the day a time is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Half {
    Am,
    Pm,
    /// On the 24-hour clock already.
    Day,
    /// Not said: the afternoon from 1 to 7, the morning from 8 to 11.
    Guess,
}

impl Clock {
    /// 19:00, as "tonight" reads with no time given.
    const EVENING: Self = Self { hour: 19, minute: 0, half: Half::Day };

    /// `hour`:`minute` in `half`, when they make a time.
    fn new(hour: u32, minute: u32, half: Half) -> Option<Self> {
        let most = if matches!(half, Half::Day) { 23 } else { 12 };
        let valid = hour <= most && minute < 60 && !(matches!(half, Half::Am | Half::Pm) && hour == 0);
        valid.then_some(Self { hour: hour as i8, minute: minute as i8, half })
    }

    /// Minutes into the day, a guessed hour read as the evening where `evening`.
    fn minutes(self, evening: bool) -> i32 {
        let hour = match self.half {
            Half::Am => self.hour % 12,
            Half::Pm => self.hour % 12 + 12,
            Half::Day => self.hour,
            Half::Guess if (1..12).contains(&self.hour) && (evening || self.hour <= 7) => self.hour + 12,
            Half::Guess => self.hour,
        };
        i32::from(hour) * 60 + i32::from(self.minute)
    }

    /// Minutes into the day on the 12-hour clock: what is left once its half is taken away.
    fn twelve(self) -> i32 {
        i32::from(self.hour % 12) * 60 + i32::from(self.minute)
    }

    /// The minutes into the day of `start` and of `end`, which comes after it, the next day when it
    /// must. A guessed start takes the end's half when it comes before it there ("3-4pm", and
    /// "11-1pm" from 11:00), and a guessed end the first half that comes after the start.
    fn span(start: Self, end: Self, evening: bool) -> (i32, i32) {
        let end_said = (end.half != Half::Guess).then(|| end.minutes(false));
        let start = match end_said {
            Some(end) if start.half == Half::Guess => {
                let afternoon = if end >= 12 * 60 { 12 * 60 } else { 0 };
                let same = start.twelve() + afternoon;
                if same < end { same } else { start.twelve() + 12 * 60 - afternoon }
            }
            _ => start.minutes(evening),
        };
        let end = end_said.unwrap_or_else(|| {
            let twelve = end.twelve();
            [twelve, twelve + 12 * 60].into_iter().find(|&end| end > start).unwrap_or(twelve + 24 * 60)
        });
        (start, if end <= start { end + 24 * 60 } else { end })
    }
}

/// A part of the sentence that says when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Piece {
    Day(Day),
    /// Today, in the evening.
    Tonight,
    Clock(Clock),
    /// From one time to another.
    Span(Clock, Clock),
    /// How long, in minutes.
    Length(i32),
    AllDay,
}

/// What the sentence has said of when, so far.
#[derive(Debug, Default)]
struct Said {
    day: Option<Day>,
    evening: bool,
    start: Option<Clock>,
    end: Option<Clock>,
    length: Option<i32>,
    all_day: bool,
}

impl Said {
    /// Takes `piece` in, unless the sentence has said that already: then the words stay in the
    /// title.
    fn take(&mut self, piece: Piece) -> bool {
        match piece {
            Piece::Day(day) if self.day.is_none() => self.day = Some(day),
            Piece::Tonight if self.day.is_none() => {
                self.day = Some(Day::After(0));
                self.evening = true;
            }
            Piece::Clock(clock) if self.start.is_none() => self.start = Some(clock),
            Piece::Span(start, end) if self.start.is_none() => (self.start, self.end) = (Some(start), Some(end)),
            Piece::Length(minutes) if self.length.is_none() => self.length = Some(minutes),
            Piece::AllDay if !self.all_day => self.all_day = true,
            _ => return false,
        }
        true
    }

    /// When the event happens, as of `now` in `zone`.
    fn when(&self, now: Timestamp, zone: &TimeZone) -> When {
        let local = zone.to_datetime(now);
        let today = local.date();
        let day = self.day.and_then(|day| day.on(today));
        let start = self.start.or(self.evening.then_some(Clock::EVENING));
        let start = match start {
            Some(start) if !self.all_day => start,
            _ if self.all_day || day.is_some() => {
                let first = day.unwrap_or(today);
                return When::Days { start: first, end: add_days(first, 1) };
            }
            _ => return When::Unsaid,
        };
        let (from, to) = match self.end {
            Some(end) => {
                let (from, to) = Clock::span(start, end, self.evening);
                (from, Some(to))
            }
            None => {
                let from = start.minutes(self.evening);
                (from, self.length.map(|length| from + length))
            }
        };
        let passed = i32::from(local.hour()) * 60 + i32::from(local.minute()) >= from;
        let day = day.unwrap_or(if passed { add_days(today, 1) } else { today });
        let at = |minutes: i32| {
            let midnight = day.to_datetime(Time::midnight());
            let local = midnight.checked_add(SignedDuration::from_mins(minutes.into())).unwrap_or(midnight);
            instant(local, zone)
        };
        match to {
            Some(to) => When::Between(at(from), at(to)),
            None => When::From(at(from)),
        }
    }
}

/// What the words at `at` say of when, in English or in Thai, and where they end.
fn piece(at: At) -> Option<(At, Piece)> {
    span(at)
        .or_else(|| clock(at, false).map(|(past, clock)| (past, Piece::Clock(clock))))
        .or_else(|| english::piece(at).or_else(|| thai::piece(at)))
}

/// A time of day at `at`, in English or Thai; a bare hour ("3") too where `bare`.
fn clock(at: At, bare: bool) -> Option<(At, Clock)> {
    // Thai first: its hours are told by the words after them ("4 โมงเย็น"), which English would leave.
    thai::clock(at).or_else(|| english::clock(at, bare))
}

/// The words between the two times of a span.
const UNTIL: [(&str, ()); 7] =
    [("-", ()), ("–", ()), ("—", ()), ("to ", ()), ("until ", ()), ("till ", ()), ("ถึง", ())];

/// From one time to another ("3-4pm", "10:00 – 11:30", "บ่าย 2 ถึง 4 โมงเย็น"). Bare hours on both
/// sides ("2-3") say no time unless "at" or "from" comes first.
fn span(at: At) -> Option<(At, Piece)> {
    let (past, start) = clock(at, true)?;
    let (past, ()) = past.spaced().maybe("จน").one_of(&UNTIL)?;
    let (past, end) = clock(past.spaced(), true)?;
    let said = clock(at, false).is_some() || end.half != Half::Guess;
    said.then_some((past, Piece::Span(start, end)))
}

/// The title: the words left, one space between them, without the commas and dashes that stood
/// between them and the time.
fn tidy(title: &str) -> String {
    let words = title.split_whitespace().collect::<Vec<_>>().join(" ");
    words.trim_matches(|c: char| c.is_whitespace() || ",;:-–—·@".contains(c)).to_owned()
}

#[cfg(test)]
mod tests;
