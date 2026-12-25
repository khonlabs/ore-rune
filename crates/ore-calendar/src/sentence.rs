//! A new event in a sentence, as Apple Calendar's Quick Event and Google Calendar's quick add read
//! one: "Lunch with Mai tomorrow at noon", "Standup every Mon 9:30-9:45am", "ประชุมทีม พรุ่งนี้ บ่าย 2".
//! The words that say when it happens, how long and how often are taken out, in English or in Thai,
//! and the rest is its title.
//!
//! A day alone makes it a whole day; a time alone puts it today, or tomorrow once that time has
//! passed; a length alone keeps the time a new event takes on that day; nothing said of when leaves
//! it to the time a new event takes on today. A time without am or pm reads as the part of the day
//! said with it ("tomorrow evening at 8", "tonight at 2"), else as its title tells ("Dinner at 8"),
//! else as the afternoon from 1 to 7. A weekday is the next one, today among them until the time
//! passes, and "next Friday" the Friday of next week (Monday to Sunday). A date without its year is
//! the next one to come. What comes again ends by the last day said of it ("every Monday until Jan 25").
//!
//! What only looks like a time stays in the title: a number alone ("Room 3", "1:1 with Mika"), an
//! address, and a day or a time the event isn't at ("Report on last Friday", "Prepare before 5pm").

use jiff::Timestamp;
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;

use crate::draft::{Draft, new_event_start, usual_time};
use crate::event::{Event, Series};
use crate::intent::new_event;
use crate::recurrence::Recurrence;
use crate::rule::{Frequency, Rule};
use crate::store::CalendarStore;
use crate::time::{EventTime, minutes_after};

mod clock;
mod day;
mod english;
mod said;
mod scan;
mod thai;

use clock::{Clock, Hint};
use day::{Day, Every, in_week};
use said::{Piece, Said, Time};
use scan::At;

/// What a sentence says of a new event: its title, when it happens, and how it comes again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sentence {
    pub title: String,
    pub when: When,
    /// The rule it repeats by; None when it happens once.
    pub repeats: Option<Rule>,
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
    /// So many minutes on a day, from the time a new event takes on it.
    For { day: Date, minutes: i32 },
}

impl Sentence {
    /// What `words` say of a new event, as of `now` in `zone`.
    pub fn read(words: &str, now: Timestamp, zone: &TimeZone) -> Self {
        let lower = words.to_ascii_lowercase();
        let mut said = Said::new(zone.to_datetime(now).date());
        let mut title = String::new();
        let mut kept_from = 0;
        let mut after_a_day = false;
        let mut at = At::new(&lower);
        while let Some(letter) = at.letter() {
            if letter.is_whitespace() {
                at = at.next();
                continue;
            }
            let of_every = of_every(at);
            let passed_over = passed_over(at).or_else(|| of_every.filter(is_of_a_day).map(|(past, _)| past));
            let said_first = until(at).or_else(|| of_every.filter(|_| after_a_day));
            let read = said_first.filter(|&(_, piece)| said.take(piece)).or_else(|| {
                let read = piece(at, after_a_day).filter(|_| passed_over.is_none());
                read.filter(|&(_, piece)| said.take(piece))
            });
            if let Some((past, piece)) = read {
                after_a_day = piece.names_a_day();
                go_on(&mut title, &words[kept_from..at.i]);
                kept_from = past.i;
                at = past;
            } else {
                after_a_day &= letter == ',';
                at = passed_over.unwrap_or(at.next());
            }
        }
        go_on(&mut title, &words[kept_from..]);
        if let Some(noon) = thai::at_noon(&title) {
            said.usually_at(noon);
        }
        let (when, repeats) = said.when(told_by(&title.to_ascii_lowercase()), now, zone);
        Self { title: tidy(&title), when, repeats }
    }

    /// When the event happens on the calendar new events go on, `now` in `zone` placing what the
    /// sentence leaves unsaid ([`new_event_start`], as long as that account's events usually are);
    /// None without a calendar to put it on.
    pub fn time(&self, store: &CalendarStore, now: Timestamp, zone: &TimeZone) -> Option<EventTime> {
        let between = |start, end| store.default_calendar().map(|_| EventTime::timed(start, end, zone.iana_name()));
        match self.when {
            When::Unsaid => usual_time(store, new_event_start(zone.to_datetime(now).date(), now, zone), zone),
            When::From(start) => usual_time(store, start, zone),
            When::Days { start, end } => store.default_calendar().map(|_| EventTime::AllDay { start, end }),
            When::Between(start, end) => between(start, end),
            When::For { day, minutes } => {
                let start = new_event_start(day, now, zone);
                between(start, minutes_after(start, minutes))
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
        let event = new_event(store.default_calendar()?, self.time(store, now, zone)?, random);
        let series = self.repeats.as_ref().map_or(Series::Single, |rule| Series::Recurring(Recurrence::of(rule)));
        Some(Draft::new(Event { title: self.title.clone(), series, ..event }))
    }
}

/// Past the words at `at` that hold a day or a time which isn't when the event is: an address, a
/// day or a time it only speaks of.
fn passed_over(at: At) -> Option<At> {
    at.address().or_else(|| english::passed_over(at)).or_else(|| thai::passed_over(at))
}

/// How often a day comes again, said as what it is a day of: "the 1st of every month", "5 ธ.ค. ของทุกปี".
fn of_every(at: At) -> Option<(At, Piece)> {
    let past = at.word("of ").filter(|_| at.starts_word()).or_else(|| at.word("ของ"))?.spaced();
    let (past, piece) = english::piece(past).or_else(|| thai::piece(past))?;
    matches!(piece, Piece::Every(..)).then_some((past, piece))
}

/// Whether what [`of_every`] read leaves the day out unless it comes before it: "the first Monday of
/// every month", "วันสุดท้ายของทุกเดือน".
fn is_of_a_day(&(_, piece): &(At, Piece)) -> bool {
    matches!(piece, Piece::Every(Every { frequency: Frequency::Monthly | Frequency::Yearly, .. }, _))
}

/// The last day of what repeats, or the day and the time one that began at another ends: "until Dec
/// 31", "to Dec 17 5pm". Of nothing else does it say when, and [`Said::take`] turns it down.
fn until(at: At) -> Option<(At, Piece)> {
    let to = at.maybe(&["จน"]).one_of(&UNTIL).filter(|_| at.starts_word())?.0.spaced();
    let (past, day) = day(to)?;
    let and_time =
        || clock(past.maybe(&[","]).spaced(), false).map(|(past, clock)| (past, Piece::Until(day, Some(clock))));
    Some(and_time().unwrap_or((past, Piece::Until(day, None))))
}

/// What the words at `at` say of when, in English or in Thai, and where they end; `after_a_day`
/// when only a day comes before them.
fn piece(at: At, after_a_day: bool) -> Option<(At, Piece)> {
    // Days first: "15-17 Dec" are days, though "15-17" may be hours.
    let days = || english::piece(at).or_else(|| thai::piece(at));
    let hours = || span(at, after_a_day).or_else(|| clock(at, false).map(|(past, clock)| (past, Time::At(clock))));
    let time = || hours().or_else(|| thai::pointed(at, after_a_day));
    days().or_else(|| time().map(|(past, time)| (past, Piece::Time(time))))
}

/// A day at `at` that says it is one, in English or in Thai.
fn day(at: At) -> Option<(At, Day)> {
    english::day(at, false).or_else(|| thai::day(at))
}

/// A time of day at `at`, in English or Thai; a bare hour ("3") too where `bare`.
fn clock(at: At, bare: bool) -> Option<(At, Clock)> {
    // Thai first: its hours are told by the words after them ("4 โมงเย็น"), which English would leave.
    thai::clock(at).or_else(|| english::clock(at, bare))
}

/// The words between the two times of a span.
const UNTIL: [(&str, ()); 7] =
    [("-", ()), ("–", ()), ("—", ()), ("to ", ()), ("until ", ()), ("till ", ()), ("ถึง", ())];

/// The words between two times said to be a span's by the word before them.
const AND: [(&str, ()); 6] = [("and ", ()), ("และ", ()), ("กับ", ()), ("-", ()), ("–", ()), ("ถึง", ())];

/// From one time to another ("3-4pm", "10:00 – 11:30", "บ่าย 2 ถึง 4 โมงเย็น", "between 3 and 4").
/// Bare hours on both sides ("2-3") say no time unless "at", "from" or a day comes first.
fn span(at: At, after_a_day: bool) -> Option<(At, Time)> {
    if let Some((past, start, end)) = thai::span(at) {
        return Some((past, Time::Span(start, end)));
    }
    let between = at.one_of(&[("between ", ()), ("ระหว่าง", ())]).filter(|_| at.starts_word());
    let from = between.map_or(at, |(past, ())| past.spaced());
    let (past, start) = clock(from, true)?;
    let (to, ()) = match between {
        Some(_) => past.spaced().one_of(&AND)?,
        None => past.spaced().maybe(&["จน"]).one_of(&UNTIL)?,
    };
    let to = to.spaced();
    let (past, end) = clock(to, true)?;
    // "10-12-2026" is a date, and "10pm - 1 Jan" ends on one.
    let goes_on = past.word("-").is_some_and(|past| past.number().is_some()) || day(to).is_some();
    let is_said = || after_a_day || between.is_some() || clock(at, false).is_some() || clock(to, false).is_some();
    (!goes_on && is_said()).then_some((past, Time::Span(start, end)))
}

/// The weekdays listed at `at`, each read by `name`: from one to another where a word of `to` stands
/// between them, else each on its own, past what `apart` takes from between two.
fn listed<'a>(
    at: At<'a>,
    name: impl Fn(At<'a>) -> Option<(At<'a>, Weekday)>,
    to: &[(&str, ())],
    apart: impl Fn(At<'a>) -> At<'a>,
) -> Option<(At<'a>, [bool; 7])> {
    let mut on = [false; 7];
    let (mut past, mut last) = name(at)?;
    on[in_week(last)] = true;
    loop {
        let run = past.spaced().one_of(to).map(|(past, ())| past);
        let next = run.unwrap_or_else(|| apart(past.spaced())).spaced();
        let Some((end, weekday)) = name(next) else { return Some((past, on)) };
        while run.is_some() && last != weekday {
            last = last.next();
            on[in_week(last)] = true;
        }
        (past, last) = (end, weekday);
        on[in_week(last)] = true;
    }
}

/// Which half of the day the title's own words put a time in: "Dinner at 8", "Morning run at 6".
fn told_by(title: &str) -> Option<Hint> {
    english::told_by(title).or_else(|| thai::told_by(title))
}

/// Brackets a time can stand in.
const BRACKETS: [(char, char); 2] = [('(', ')'), ('[', ']')];

/// Takes `words` into the `title`, where when the event happens was taken out before them: a space
/// in its place, with neither the comma or dash that followed it, or came before it at the end of
/// brackets, nor brackets that held it alone.
fn go_on(title: &mut String, words: &str) {
    if title.is_empty() {
        title.push_str(words);
        return;
    }
    let is_loose = |c: char| c.is_whitespace() || ",;:-–—·".contains(c);
    let mut words = words.trim_start_matches(is_loose);
    let closes = BRACKETS.iter().any(|&(_, closes)| words.starts_with(closes));
    title.truncate(if closes { title.trim_end_matches(is_loose) } else { title.trim_end() }.len());
    if BRACKETS.iter().any(|&(opens, closes)| title.ends_with(opens) && words.starts_with(closes)) {
        title.pop();
        words = &words[1..];
    }
    let in_brackets = BRACKETS.iter().any(|&(opens, closes)| title.ends_with(opens) || words.starts_with(closes));
    if !in_brackets {
        title.push(' ');
    }
    title.push_str(words);
}

/// The title: the words left, one space between them, without the commas and dashes that stood
/// between them and the time.
fn tidy(title: &str) -> String {
    let words = title.split_whitespace().collect::<Vec<_>>().join(" ");
    words.trim_matches(|c: char| c.is_whitespace() || ",;:-–—·@".contains(c)).to_owned()
}

#[cfg(test)]
mod tests;
