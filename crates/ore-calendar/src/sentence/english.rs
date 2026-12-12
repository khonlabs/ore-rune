//! When, in English: "tomorrow", "next Fri", "Dec 15", "15th of December 2027", "2026-12-15",
//! "3pm", "at 9:30", "noon", "for 2 hours", "all day". Every word stands whole: "sat" in
//! "satellite" says nothing.

use jiff::civil::Weekday;

use super::scan::At;
use super::{Clock, Day, Half, Piece};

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

/// The weekdays shortened, which are words of their own too ("sat", "wed"): read after "on",
/// "this" or "next", or before a time, alone.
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
const DAYS_AFTER: [(&str, i32); 5] =
    [("day after tomorrow", 2), ("tomorrow", 1), ("tmrw", 1), ("tmr", 1), ("today", 0)];

/// Before a weekday: whether it is the one in the week after this.
const WEEKDAY_BEFORE: [(&str, bool); 3] = [("next ", true), ("this ", false), ("on ", false)];

/// After a number of days: "1st", "2nd", "3rd", "15th".
const ORDINALS: [(&str, ()); 4] = [("st", ()), ("nd", ()), ("rd", ()), ("th", ())];

/// The halves of the day.
const HALVES: [(&str, Half); 6] =
    [("a.m.", Half::Am), ("p.m.", Half::Pm), ("am", Half::Am), ("pm", Half::Pm), ("a", Half::Am), ("p", Half::Pm)];

/// Times by their names.
const NAMED_TIMES: [(&str, u32); 3] = [("noon", 12), ("midday", 12), ("midnight", 0)];

/// Units of time, in minutes.
const UNITS: [(&str, u32); 10] = [
    ("hours", 60),
    ("hour", 60),
    ("hrs", 60),
    ("hr", 60),
    ("h", 60),
    ("minutes", 1),
    ("minute", 1),
    ("mins", 1),
    ("min", 1),
    ("m", 1),
];

/// A day, "tonight", how long, or "all day", at `at`.
pub(super) fn piece(at: At) -> Option<(At, Piece)> {
    if !at.starts_word() {
        return None;
    }
    let tonight = || {
        let (past, ()) = at.one_of(&[("tonight", ()), ("this evening", ())])?;
        Some((past.whole()?, Piece::Tonight))
    };
    let all_day = || {
        let (past, ()) = at.one_of(&[("all day", ()), ("all-day", ())])?;
        Some((past.whole()?, Piece::AllDay))
    };
    day(at).map(|(past, day)| (past, Piece::Day(day))).or_else(tonight).or_else(all_day).or_else(|| length(at))
}

/// A day at `at`: one from today, a weekday or a date, "on" before it or not.
fn day(at: At) -> Option<(At, Day)> {
    let after = || {
        let (past, days) = at.one_of(&DAYS_AFTER)?;
        Some((past.whole()?, Day::After(days)))
    };
    after().or_else(|| in_days(at)).or_else(|| weekday(at)).or_else(|| {
        let at = at.word("on ").map_or(at, At::spaced);
        month_first(at).or_else(|| day_first(at)).or_else(|| iso(at))
    })
}

/// "in 3 days", "in 2 weeks".
fn in_days(at: At) -> Option<(At, Day)> {
    let (past, count) = at.word("in ")?.spaced().number()?;
    let (past, days) = past.space()?.one_of(&[("days", 1), ("day", 1), ("weeks", 7), ("week", 7)])?;
    Some((past.whole()?, Day::After(i32::try_from(count * days).ok()?)))
}

/// "friday", "next fri", "this tuesday", "on wed".
fn weekday(at: At) -> Option<(At, Day)> {
    let before = at.one_of(&WEEKDAY_BEFORE).map(|(past, next_week)| (past.spaced(), next_week));
    let (name_at, next_week) = before.unwrap_or((at, false));
    let names = name_at.one_of(&WEEKDAYS).filter(|(past, _)| past.ends_word());
    let cued = |past: At| before.is_some() || clock(past.spaced(), false).is_some();
    let short = || name_at.one_of(&SHORT_WEEKDAYS).filter(|(past, _)| past.ends_word() && cued(*past));
    let (past, weekday) = names.or_else(short)?;
    Some((past, Day::Weekday { weekday, next_week }))
}

/// A month by its name at `at`.
fn month(at: At) -> Option<(At, u32)> {
    at.one_of(&MONTHS).filter(|(past, _)| past.ends_word() || past.rest().starts_with('.'))
}

/// A day of the month at `at`, "15" or "15th".
fn day_of_month(at: At) -> Option<(At, u32)> {
    let (past, day) = at.number()?;
    let past = past.one_of(&ORDINALS).map_or(past, |(past, ())| past);
    Some((past.whole()?, day))
}

/// A year after a date, ", 2027" or " 2027", when one is there.
fn year(at: At) -> (At, Option<u32>) {
    let year = || {
        let (past, year) = at.maybe(",").space()?.number()?;
        (year >= 1000).then_some((past.whole()?, Some(year)))
    };
    year().unwrap_or((at, None))
}

/// "dec 15", "december 15th, 2027".
fn month_first(at: At) -> Option<(At, Day)> {
    let (past, month) = month(at)?;
    let (past, day) = day_of_month(past.maybe(".").space()?)?;
    let (past, year) = self::year(past);
    Some((past, Day::date(month, day, year)?))
}

/// "15 dec", "15th of december 2027".
fn day_first(at: At) -> Option<(At, Day)> {
    let (past, day) = day_of_month(at)?;
    let (past, month) = month(past.space()?.word("of ").map_or(past.spaced(), At::spaced))?;
    let (past, year) = self::year(past.maybe("."));
    Some((past, Day::date(month, day, year)?))
}

/// "2026-12-15".
fn iso(at: At) -> Option<(At, Day)> {
    let (past, year) = at.number()?;
    let (past, month) = past.word("-")?.number()?;
    let (past, day) = past.word("-")?.number()?;
    (year >= 1000).then_some(())?;
    Some((past.whole()?, Day::date(month, day, Some(year))?))
}

/// A time of day at `at`: "3pm", "3:30 p.m.", "15:00", "noon"; "at 3" or "from 3", and a bare "3"
/// too where `bare`.
pub(super) fn clock(at: At, bare: bool) -> Option<(At, Clock)> {
    if !at.starts_word() {
        return None;
    }
    let prefixed = at.one_of(&[("at ", ()), ("from ", ()), ("@", ())]).map(|(past, ())| past.spaced());
    match prefixed {
        Some(past) => named(past).or_else(|| digits(past, true)),
        None => named(at).or_else(|| digits(at, bare)),
    }
}

/// "noon", "midnight".
fn named(at: At) -> Option<(At, Clock)> {
    let (past, hour) = at.one_of(&NAMED_TIMES)?;
    Some((past.whole()?, Clock::new(hour, 0, Half::Day)?))
}

/// A time in digits at `at`, with its half of the day or its minutes; a bare hour too where `bare`.
fn digits(at: At, bare: bool) -> Option<(At, Clock)> {
    let (past, hour) = at.number()?;
    let minutes = past.word(":").and_then(At::number);
    let (past, minute) = minutes.map_or((past, None), |(past, minute)| (past, Some(minute)));
    let half = past.spaced().one_of(&HALVES).filter(|(past, _)| past.ends_word());
    match (half, minute) {
        (Some((past, half)), minute) => Some((past, Clock::new(hour, minute.unwrap_or(0), half)?)),
        (None, Some(minute)) => {
            let day = hour == 0 || hour > 12 || at.rest().starts_with('0');
            Some((past.whole()?, Clock::new(hour, minute, if day { Half::Day } else { Half::Guess })?))
        }
        (None, None) if bare => {
            let half = if hour > 12 { Half::Day } else { Half::Guess };
            Some((past.whole()?, Clock::new(hour, 0, half)?))
        }
        (None, None) => None,
    }
}

/// How long: "for 2 hours", "for 45 min", "for 1.5h", "for an hour", "for half an hour".
fn length(at: At) -> Option<(At, Piece)> {
    let at = at.word("for ")?.spaced();
    let named = || {
        let (past, minutes) = at.one_of(&[("half an hour", 30), ("an hour", 60), ("a day", 24 * 60)])?;
        Some((past.whole()?, Piece::Length(minutes)))
    };
    named().or_else(|| {
        let (past, whole) = at.number()?;
        let tenth = past.word(".").and_then(At::number).filter(|(_, tenth)| *tenth < 10);
        let (past, tenth) = tenth.unwrap_or((past, 0));
        let (past, unit) = past.spaced().one_of(&UNITS)?;
        let minutes = i32::try_from(whole * unit + tenth * unit / 10).ok()?;
        (minutes > 0).then_some((past.whole()?, Piece::Length(minutes)))
    })
}
