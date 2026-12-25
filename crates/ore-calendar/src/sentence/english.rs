//! When, in English: "tomorrow morning", "next Fri", "Dec 15 – 17", "15th of December 2027",
//! "2026-12-15", "3pm", "at 9:30", "noon", "for 2 hours", "every Mon and Wed", "all day". Every
//! word stands whole: "sat" in "satellite" says nothing.

use jiff::civil::Weekday;

use super::clock::{Clock, DAY, Half, Hint, Part};
use super::day::{Day, Every};
use super::said::{Piece, Time};
use super::scan::At;
use super::{listed, span};
use crate::rule::Frequency;

/// The weekdays by their names.
const WEEKDAYS: [(&str, Weekday); 7] = [
    ("monday", Weekday::Monday),
    ("tuesday", Weekday::Tuesday),
    ("wednesday", Weekday::Wednesday),
    ("thursday", Weekday::Thursday),
    ("friday", Weekday::Friday),
    ("saturday", Weekday::Saturday),
    ("sunday", Weekday::Sunday),
];

/// The weekdays shortened, which are words of their own too ("sat", "wed"): read alone only after
/// "on", "this" or "next", or before a time or a date.
const SHORT_WEEKDAYS: [(&str, Weekday); 10] = [
    ("mon", Weekday::Monday),
    ("tues", Weekday::Tuesday),
    ("tue", Weekday::Tuesday),
    ("wed", Weekday::Wednesday),
    ("thurs", Weekday::Thursday),
    ("thur", Weekday::Thursday),
    ("thu", Weekday::Thursday),
    ("fri", Weekday::Friday),
    ("sat", Weekday::Saturday),
    ("sun", Weekday::Sunday),
];

/// The months by their names, then shortened.
const MONTHS: [(&str, u32); 24] = [
    ("january", 1),
    ("february", 2),
    ("march", 3),
    ("april", 4),
    ("may", 5),
    ("june", 6),
    ("july", 7),
    ("august", 8),
    ("september", 9),
    ("october", 10),
    ("november", 11),
    ("december", 12),
    ("jan", 1),
    ("feb", 2),
    ("mar", 3),
    ("apr", 4),
    ("jun", 6),
    ("jul", 7),
    ("aug", 8),
    ("sept", 9),
    ("sep", 9),
    ("oct", 10),
    ("nov", 11),
    ("dec", 12),
];

/// Days from today.
const DAYS_AFTER: [(&str, i32); 6] =
    [("the day after tomorrow", 2), ("day after tomorrow", 2), ("tomorrow", 1), ("tmrw", 1), ("tmr", 1), ("today", 0)];

/// Before a day, saying no more of it.
const BEFORE_A_DAY: [&str; 4] = ["on ", "by ", "from ", "starting "];

/// Before a weekday: whether it is the one in the week after this.
const WHICH_WEEKDAY: [(&str, bool); 2] = [("next ", true), ("this ", false)];

/// Days with a name of their own, which their weekday alone doesn't tell.
const NAMED_DAYS: [(&str, ()); 7] = [
    ("black friday", ()),
    ("cyber monday", ()),
    ("ash wednesday", ()),
    ("palm sunday", ()),
    ("good friday", ()),
    ("easter sunday", ()),
    ("easter monday", ()),
];

/// Words of a title that tell which half of the day it is in.
const TOLD_BY: [(&str, Hint); 6] = [
    ("breakfast", Hint { half: Half::Am, last: 11 }),
    ("morning", Hint { half: Half::Am, last: 11 }),
    ("dinner", Hint { half: Half::Pm, last: 9 }),
    ("supper", Hint { half: Half::Pm, last: 9 }),
    ("evening", Hint { half: Half::Pm, last: 11 }),
    ("night", Hint { half: Half::Pm, last: 11 }),
];

/// Before a day the event isn't on, or a time it isn't at: "last Friday", "until 5pm".
const NOT_WHEN: [(&str, bool); 6] =
    [("last ", false), ("since ", true), ("until ", true), ("till ", true), ("before ", true), ("after ", false)];

/// Which weekday of a month it is: a day only its month tells.
const PLACES: [(&str, ()); 6] =
    [("first ", ()), ("second ", ()), ("third ", ()), ("fourth ", ()), ("fifth ", ()), ("last ", ())];

/// The parts of the day.
const PARTS: [(&str, Part); 4] =
    [("morning", Part::Morning), ("afternoon", Part::Afternoon), ("evening", Part::Evening), ("night", Part::Evening)];

/// Units an event comes again by.
const FREQUENCIES: [(&str, Frequency); 8] = [
    ("days", Frequency::Daily),
    ("day", Frequency::Daily),
    ("weeks", Frequency::Weekly),
    ("week", Frequency::Weekly),
    ("months", Frequency::Monthly),
    ("month", Frequency::Monthly),
    ("years", Frequency::Yearly),
    ("year", Frequency::Yearly),
];

/// Between the days of a run, and between the weekdays of one an event comes again on.
const TO: [(&str, ()); 7] =
    [("-", ()), ("–", ()), ("—", ()), ("to ", ()), ("until ", ()), ("through ", ()), ("thru ", ())];

/// After a number of days: "1st", "2nd", "3rd", "15th".
const ORDINALS: [(&str, ()); 4] = [("st", ()), ("nd", ()), ("rd", ()), ("th", ())];

/// The halves of the day.
const HALVES: [(&str, Half); 4] = [("a.m.", Half::Am), ("p.m.", Half::Pm), ("am", Half::Am), ("pm", Half::Pm)];

/// The halves of the day in one letter, right after the hour: "3p". An "a" is as often a room's, a
/// gate's or a seat's, so it says a time only where one must be ("at 9a", "9:30a").
const HALF_LETTERS: [(&str, Half); 2] = [("a", Half::Am), ("p", Half::Pm)];

/// After an hour, saying it is one.
const O_CLOCK: [(&str, ()); 3] = [("o'clock", ()), ("o’clock", ()), ("oclock", ())];

/// Times by their names.
const NAMED_TIMES: [(&str, u32); 3] = [("noon", 12), ("midday", 12), ("midnight", 0)];

/// Before a time of day: whether an hour alone after it is one ("at 3", but not "by 3").
const BEFORE_A_TIME: [(&str, bool); 6] =
    [("at ", true), ("from ", true), ("@", true), ("by ", false), ("after ", false), ("around ", false)];

/// Units of time, in minutes.
const UNITS: [(&str, u32); 10] = [
    ("hours", 60),
    ("hour", 60),
    ("hrs", 60),
    ("hr", 60),
    ("minutes", 1),
    ("minute", 1),
    ("mins", 1),
    ("min", 1),
    ("days", 24 * 60),
    ("day", 24 * 60),
];

/// Units in one letter, right after the number: "2h" and "30m", as "50 m" is a distance.
const UNIT_LETTERS: [(&str, u32); 2] = [("h", 60), ("m", 1)];

/// Lengths of time by their names, in minutes.
const LENGTHS: [(&str, i32); 4] =
    [("half an hour", 30), ("an hour and a half", 90), ("an hour", 60), ("a day", 24 * 60)];

/// A day, how often, "tonight", how long, or "all day", at `at`.
pub(super) fn piece(at: At) -> Option<(At, Piece)> {
    if !at.starts_word() {
        return None;
    }
    let all_day = || {
        let (past, ()) = at.one_of(&[("all day", ()), ("all-day", ())])?;
        Some((past.whole()?, Piece::AllDay))
    };
    let length = || {
        let (past, minutes) = duration(at.word("for ")?.spaced())?;
        Some((past, Piece::Length(minutes)))
    };
    every(at).or_else(|| days(at)).or_else(|| part(at)).or_else(|| soon(at)).or_else(length).or_else(all_day)
}

/// Which half of the day a word of the `title` puts a time in.
pub(super) fn told_by(title: &str) -> Option<Hint> {
    let mut words = title.split(|c: char| !c.is_alphanumeric());
    words.find_map(|word| TOLD_BY.iter().find(|(tells, _)| *tells == word)).map(|(_, hint)| *hint)
}

/// Past words that name a day or a time the event isn't at: "last Friday", "until 5pm", "before
/// Dec 20", "the first Monday". They say what it is about, and stay in the title.
pub(super) fn passed_over(at: At) -> Option<At> {
    if !at.starts_word() {
        return None;
    }
    let not_when = || {
        let (past, or_time) = at.one_of(&NOT_WHEN)?;
        let past = past.spaced();
        let time = || clock(past, false).filter(|_| or_time).map(|(past, _)| past);
        day(past, true).map(|(past, _)| past).or_else(time)
    };
    let named_day = || Some(at.one_of(&NAMED_DAYS)?.0);
    let nth_weekday = || {
        let numbered = || at.number()?.0.one_of(&ORDINALS)?.0.space();
        let past = at.one_of(&PLACES).map(|(past, ())| past.spaced()).or_else(numbered)?;
        weekday_name(past).map(|(past, _)| past)
    };
    not_when().or_else(nth_weekday).or_else(named_day)
}

/// A day or a run of them at `at`, with the part of the day it is said with.
fn days(at: At) -> Option<(At, Piece)> {
    let start = at.maybe(&BEFORE_A_DAY).spaced();
    if let Some((past, first, last)) = month_run(start) {
        return Some((past, Piece::Days(first, last)));
    }
    let (past, first) = day(start, start.i > at.i)?;
    let run = || {
        let (after, ()) = past.spaced().one_of(&TO)?;
        // "Friday to Monday" alone is as often a move from one to the other.
        let is_run = at.word("from ").is_some()
            || matches!(first, Day::Date { .. })
            || past.spaced().letter().is_some_and(|c| !c.is_alphabetic());
        let after = after.spaced();
        let (after, last) = month_date(after).or_else(|| weekday_name(after).map(this_week)).filter(|_| is_run)?;
        Some((after, Piece::Days(first, last)))
    };
    run().or_else(|| {
        let (past, part) = part_after(past);
        Some((past, Piece::Day(first, part)))
    })
}

/// Past the part of the day said after a day ("tomorrow morning"), and which it is.
fn part_after(at: At) -> (At, Option<Part>) {
    let part = || {
        let (past, part) = at.space()?.one_of(&PARTS)?;
        Some((past.whole()?, Some(part)))
    };
    part().unwrap_or((at, None))
}

/// "tonight", "this evening"; "in the morning", "at night".
fn part(at: At) -> Option<(At, Piece)> {
    if let Some(past) = at.word("tonight").and_then(At::whole) {
        return Some((past, Piece::Day(Day::After(0), Some(Part::Evening))));
    }
    if let Some((past, part)) = at.word("this ").and_then(|at| at.spaced().one_of(&PARTS)) {
        return Some((past.whole()?, Piece::Day(Day::After(0), Some(part))));
    }
    let night = || Some((at.word("at night")?, Part::Evening));
    let (past, part) = at.word("in the ").and_then(|at| at.one_of(&PARTS[..3])).or_else(night)?;
    Some((past.whole()?, Piece::Part(part)))
}

/// "in 2 hours", "in half an hour": so long from now.
fn soon(at: At) -> Option<(At, Piece)> {
    let (past, minutes) = duration(at.word("in ")?.spaced()).filter(|(_, minutes)| *minutes < DAY)?;
    Some((past, Piece::Time(Time::Soon(minutes))))
}

/// How often: "every day", "every 2 weeks", "every other Friday", "every Mon, Wed and Fri", "every
/// weekday", "every morning".
fn every(at: At) -> Option<(At, Piece)> {
    let at = at.word("every ")?;
    let counted = || at.spaced().number().filter(|(_, count)| *count > 0);
    let other = || Some((at.spaced().word("other ")?, 2));
    let (at, interval) = counted().or_else(other).unwrap_or((at, 1));
    let at = at.spaced();
    if let Some((past, part)) = at.one_of(&PARTS).filter(|(past, _)| past.ends_word() && interval == 1) {
        // "Every morning and evening" is two events.
        let is_alone = past.word(" and ").is_none();
        return is_alone.then_some((past, Piece::Every(Every::new(Frequency::Daily, 1), Some(part))));
    }
    let workweek = || Some((at.word("weekday").and_then(At::whole)?, Every::WORKWEEK));
    let on_weekdays = || workweek().or_else(|| weekdays(at)).map(|(past, on)| (past, Every::week_on(on, interval)));
    let by_unit = || {
        let (past, frequency) = at.one_of(&FREQUENCIES)?;
        Some((past.whole()?, Every::new(frequency, interval)))
    };
    let (past, every) = on_weekdays().or_else(by_unit)?;
    let (past, part) = part_after(past);
    Some((past, Piece::Every(every, part)))
}

/// Weekdays listed: "monday", "mon, wed and fri", "mon-fri", "tue/thu".
fn weekdays(at: At) -> Option<(At, [bool; 7])> {
    listed(at, weekday_name, &TO, |at| at.maybe(&[",", "/", "&"]).spaced().maybe(&["and "]))
}

/// A day at `at`: one from today, a weekday or a date; a weekday shortened, or a day of the month
/// ("the 5th"), too where it is `cued`.
pub(super) fn day(at: At, cued: bool) -> Option<(At, Day)> {
    if !at.starts_word() {
        return None;
    }
    let after = || {
        let (past, days) = at.one_of(&DAYS_AFTER)?;
        Some((past.whole()?, Day::After(days)))
    };
    let of_month = || {
        let the = at.word("the ").map(At::spaced);
        // What it is a day of is its cue: "1st of every month".
        let of_a_month = || of_a_month(the.unwrap_or(at));
        let (past, day) = the.filter(|_| cued).and_then(nth).or_else(of_a_month)?;
        Some((past, Day::of_month(day, None)?))
    };
    let dated = || month_date(at).or_else(|| iso(at)).or_else(|| slashed(at));
    after().or_else(|| in_days(at)).or_else(|| weekday(at, cued)).or_else(dated).or_else(of_month)
}

/// "18th" at `at`, where it numbers no other thing ("5th floor").
fn nth(at: At) -> Option<(At, u32)> {
    let (past, day) = at.number()?;
    let past = past.one_of(&ORDINALS)?.0.whole()?;
    let next = past.spaced();
    let stands = !next.letter().is_some_and(char::is_alphanumeric)
        || clock(next, false).is_some()
        || part_after(past).1.is_some()
        || every(next).is_some();
    stands.then_some((past, day))
}

/// "5th of the month", or the "5th" of "5th of every month": how often it comes again is read next.
fn of_a_month(at: At) -> Option<(At, u32)> {
    let (past, day) = at.number()?;
    let past = past.one_of(&ORDINALS)?.0.whole()?;
    let of = past.spaced().word("of ")?.spaced();
    let this = || of.word("the month").and_then(At::whole);
    let each = || {
        let (_, piece) = every(of)?;
        matches!(piece, Piece::Every(Every { frequency: Frequency::Monthly, .. }, _)).then_some(past)
    };
    Some((this().or_else(each)?, day))
}

/// "in 3 days", "in 2 weeks".
fn in_days(at: At) -> Option<(At, Day)> {
    let (past, count) = at.word("in ")?.spaced().number()?;
    let (past, days) = past.space()?.one_of(&[("days", 1), ("day", 1), ("weeks", 7), ("week", 7)])?;
    Some((past.whole()?, Day::After(i32::try_from(count * days).ok()?)))
}

/// A weekday's name at `at`, whole or shortened.
fn weekday_name(at: At) -> Option<(At, Weekday)> {
    let whole = |names| at.one_of::<Weekday>(names).filter(|(past, _)| past.ends_word());
    whole(&WEEKDAYS).or_else(|| whole(&SHORT_WEEKDAYS))
}

/// The next of a weekday read.
fn this_week((past, weekday): (At<'_>, Weekday)) -> (At<'_>, Day) {
    (past, Day::Weekday { weekday, next_week: false })
}

/// "friday", "next fri", "this tuesday", "friday the 13th"; "wed" where it is `cued`, or a time or a
/// date after it is its cue.
fn weekday(at: At, cued: bool) -> Option<(At, Day)> {
    let which = at.one_of(&WHICH_WEEKDAY).map(|(past, next_week)| (past.spaced(), next_week));
    let (name_at, next_week) = which.unwrap_or((at, false));
    let (past, weekday) = weekday_name(name_at)?;
    let next = past.maybe(&[","]).spaced();
    if let Some((past, day)) = nth(next.maybe(&["the "]).spaced()).filter(|_| which.is_none()) {
        return Some((past, Day::of_month(day, Some(weekday))?));
    }
    let cue_after = || {
        let to_another = || weekday_name(past.spaced().one_of(&TO)?.0.spaced());
        clock(next, false).is_some()
            || span(next, true).is_some()
            || month_date(next).is_some()
            || part_after(past).1.is_some()
            || to_another().is_some()
    };
    let cued = cued || which.is_some() || name_at.one_of(&WEEKDAYS).is_some() || cue_after();
    cued.then_some((past, Day::Weekday { weekday, next_week }))
}

/// A month by its name at `at`.
fn month(at: At) -> Option<(At, u32)> {
    at.one_of(&MONTHS).filter(|(past, _)| past.ends_word() || past.letter() == Some('.'))
}

/// A day of the month at `at`, "15" or "15th".
fn day_of_month(at: At) -> Option<(At, u32)> {
    let (past, day) = at.number()?;
    let past = past.one_of(&ORDINALS).map_or(past, |(past, ())| past);
    Some((past.whole()?, day))
}

/// Past the second day of a run in one month, "– 17", and which it is.
fn to_day(at: At) -> Option<(At, u32)> {
    let (past, ()) = at.spaced().one_of(&TO)?;
    let (past, day) = day_of_month(past.spaced())?;
    Some((past.ends_number()?, day))
}

/// A year after a date, ", 2027" or " 2027", when one is there.
fn year(at: At) -> (At, Option<i16>) {
    let year = || {
        let (past, year) = at.word(",").or_else(|| at.space())?.spaced().number()?;
        Some((past.whole()?, Some(super::day::year(year)?)))
    };
    year().unwrap_or((at, None))
}

/// "dec 15", "december 15th, 2027", "15 dec", "the 15th of december 2027".
fn month_date(at: At) -> Option<(At, Day)> {
    let month_first = || {
        let (past, month) = month(at)?;
        let (past, day) = day_of_month(past.maybe(&["."]).space()?)?;
        Some((past, month, day))
    };
    let day_first = || {
        let (past, day) = day_of_month(at.maybe(&["the "]).spaced())?;
        let (past, month) = month(past.space()?.maybe(&["of "]).spaced())?;
        Some((past.maybe(&["."]), month, day))
    };
    let (past, month, day) = month_first().or_else(day_first)?;
    let (past, year) = self::year(past);
    Some((past, Day::date(month, day, year)?))
}

/// "dec 15-17", "december 15th to 17th, 2027", "15-17 dec": a run of days in one month.
fn month_run(at: At) -> Option<(At, Day, Day)> {
    let month_first = || {
        let (past, month) = month(at)?;
        let (past, first) = day_of_month(past.maybe(&["."]).space()?)?;
        let (past, last) = to_day(past)?;
        Some((past, month, first, last))
    };
    let day_first = || {
        let (past, first) = day_of_month(at.maybe(&["the "]).spaced())?;
        let (past, last) = to_day(past)?;
        let (past, month) = month(past.space()?.maybe(&["of "]).spaced())?;
        Some((past.maybe(&["."]), month, first, last))
    };
    let (past, month, first, last) = month_first().or_else(day_first).filter(|(.., first, last)| first < last)?;
    let (past, year) = self::year(past);
    Some((past, Day::date(month, first, year)?, Day::date(month, last, year)?))
}

/// "2026-12-15".
fn iso(at: At) -> Option<(At, Day)> {
    let (past, year) = at.number()?;
    let (past, month) = past.word("-")?.number()?;
    let (past, day) = past.word("-")?.number()?;
    Some((past.whole()?, Day::date(month, day, Some(super::day::year(year)?))?))
}

/// "15/12/2026" and "12/15/2026": a number past 12 is the day. "3/4/2026" is two days, and stays.
fn slashed(at: At) -> Option<(At, Day)> {
    let (past, first, second, year) = at.slashed()?;
    let (day, month) = match (first > 12, second > 12) {
        (true, false) => (first, second),
        (false, true) => (second, first),
        _ if first == second => (first, second),
        _ => return None,
    };
    Some((past, Day::date(month, day, Some(super::day::year(year?)?))?))
}

/// A time of day at `at`: "3pm", "3:30 p.m.", "15:00", "noon"; "at 3" or "from 3", and a bare "3"
/// too where `bare`.
pub(super) fn clock(at: At, bare: bool) -> Option<(At, Clock)> {
    if !at.starts_word() {
        return None;
    }
    let (at, bare) = at.one_of(&BEFORE_A_TIME).map_or((at, bare), |(past, hour)| (past.spaced(), bare || hour));
    named(at).or_else(|| digits(at, bare))
}

/// "noon", "midnight".
fn named(at: At) -> Option<(At, Clock)> {
    let (past, hour) = at.one_of(&NAMED_TIMES)?;
    Some((past.whole()?, Clock::new(hour, 0, Half::Day)?))
}

/// A time in digits at `at`, with its half of the day, its minutes or "o’clock"; a bare hour too
/// where `bare`.
fn digits(at: At, bare: bool) -> Option<(At, Clock)> {
    let (hour_past, hour) = at.number()?;
    let colon = hour_past.word(":").and_then(At::minutes);
    // "3.30pm", as Britain writes it; "3.30" alone is as well a price.
    let point = || hour_past.word(".").and_then(At::minutes).filter(|(past, _)| half(*past, true).is_some());
    let minutes = colon.or_else(point);
    let (past, minute) = minutes.unwrap_or((hour_past, 0));
    if let Some((past, half)) = half(past, bare || minutes.is_some()) {
        return Some((past, Clock::new(hour, minute, half)?));
    }
    if minutes.is_some() {
        let day = hour == 0 || hour > 12 || at.rest().starts_with('0');
        return Some((past.whole()?, Clock::new(hour, minute, if day { Half::Day } else { Half::Guess })?));
    }
    let o_clock = || past.spaced().one_of(&O_CLOCK)?.0.whole();
    let past = o_clock().or_else(|| past.whole().filter(|_| bare).and_then(At::ends_number))?;
    Some((past, Clock::new(hour, 0, if hour > 12 { Half::Day } else { Half::Guess })?))
}

/// The half of the day said right after a time; an "a" alone only where a time `must` be.
fn half(at: At, must: bool) -> Option<(At, Half)> {
    let written = || at.spaced().one_of(&HALVES).filter(|(past, _)| past.ends_word());
    let letter = || at.one_of(&HALF_LETTERS).filter(|(past, half)| past.ends_word() && (must || *half == Half::Pm));
    written().or_else(letter)
}

/// So much time, in minutes: "2 hours", "1.5h", "1 hour 30 minutes", "1h30", "half an hour".
fn duration(at: At) -> Option<(At, i32)> {
    if let Some((past, minutes)) = at.one_of(&LENGTHS) {
        return Some((past.whole()?, minutes));
    }
    let hours_alone = || {
        let (past, hours) = at.number()?;
        let (past, minutes) = past.word("h")?.minutes()?;
        Some((past.whole()?, i32::try_from(hours * 60 + minutes).ok()?))
    };
    let (past, minutes) = hours_alone().or_else(|| amount(at))?;
    let more = || amount(past.spaced().maybe(&["and "]).spaced()).filter(|(_, more)| minutes % 60 == 0 && *more < 60);
    let (past, more) = more().unwrap_or((past, 0));
    (minutes > 0).then_some((past, minutes + more))
}

/// One number of one unit: "2 hours", "1.5h", "30 min".
fn amount(at: At) -> Option<(At, i32)> {
    let (past, whole) = at.number()?;
    let tenth = past.word(".").and_then(At::number).filter(|(_, tenth)| *tenth < 10);
    let (past, tenth) = tenth.unwrap_or((past, 0));
    let (past, unit) =
        past.one_of(&UNIT_LETTERS).filter(|(past, _)| past.ends_word()).or_else(|| past.spaced().one_of(&UNITS))?;
    Some((past.whole()?, i32::try_from(whole * unit + tenth * unit / 10).ok()?))
}
