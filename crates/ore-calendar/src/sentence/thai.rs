//! When, in Thai: "พรุ่งนี้เช้า", "วันศุกร์หน้า", "15 – 17 ธ.ค. 2569", "ทุกวันจันทร์", "บ่าย 2",
//! "10 โมงเช้า", "2 ทุ่มครึ่ง", "ตี 5", "เที่ยง", "9.00-12.00 น.", "2 ชั่วโมง", "ทั้งวัน". Thai runs its
//! words together, so these are read wherever they stand, numbers in Arabic or Thai digits or in
//! words; a weekday without "วัน" before it only where it stands alone, as its name is a planet's and
//! part of people's.

use jiff::civil::Weekday;

use super::clock::{Clock, Half, Hint, Part};
use super::day::{Day, Every};
use super::listed;
use super::said::{Piece, Time};
use super::scan::At;
use crate::rule::Frequency;

/// The digits in words.
const DIGITS: [(&str, u32); 9] =
    [("หนึ่ง", 1), ("สอง", 2), ("สาม", 3), ("สี่", 4), ("ห้า", 5), ("หก", 6), ("เจ็ด", 7), ("แปด", 8), ("เก้า", 9)];

/// The weekdays. "อาทิตย์" is also a week, so it is Sunday only after "วัน" or beside another.
const WEEKDAYS: [(&str, Weekday); 9] = [
    ("จันทร์", Weekday::Monday),
    ("อังคาร", Weekday::Tuesday),
    ("พุธ", Weekday::Wednesday),
    ("พฤหัสบดี", Weekday::Thursday),
    ("พฤหัสฯ", Weekday::Thursday),
    ("พฤหัส", Weekday::Thursday),
    ("ศุกร์", Weekday::Friday),
    ("เสาร์", Weekday::Saturday),
    ("อาทิตย์", Weekday::Sunday),
];

/// The months by their names, then as they are spoken, then shortened, the last point of which is
/// often left out.
const MONTHS: [(&str, u32); 36] = [
    ("มกราคม", 1),
    ("กุมภาพันธ์", 2),
    ("มีนาคม", 3),
    ("เมษายน", 4),
    ("พฤษภาคม", 5),
    ("มิถุนายน", 6),
    ("กรกฎาคม", 7),
    ("สิงหาคม", 8),
    ("กันยายน", 9),
    ("ตุลาคม", 10),
    ("พฤศจิกายน", 11),
    ("ธันวาคม", 12),
    ("มกรา", 1),
    ("กุมภา", 2),
    ("มีนา", 3),
    ("เมษา", 4),
    ("พฤษภา", 5),
    ("มิถุนา", 6),
    ("กรกฎา", 7),
    ("สิงหา", 8),
    ("กันยา", 9),
    ("ตุลา", 10),
    ("พฤศจิกา", 11),
    ("ธันวา", 12),
    ("ม.ค", 1),
    ("ก.พ", 2),
    ("มี.ค", 3),
    ("เม.ย", 4),
    ("พ.ค", 5),
    ("มิ.ย", 6),
    ("ก.ค", 7),
    ("ส.ค", 8),
    ("ก.ย", 9),
    ("ต.ค", 10),
    ("พ.ย", 11),
    ("ธ.ค", 12),
];

/// The months shortened without their points, which begin other words too ("พยาบาล").
const MONTHS_WITHOUT_POINTS: [(&str, u32); 12] = [
    ("มค", 1),
    ("กพ", 2),
    ("มีค", 3),
    ("เมย", 4),
    ("พค", 5),
    ("มิย", 6),
    ("กค", 7),
    ("สค", 8),
    ("กย", 9),
    ("ตค", 10),
    ("พย", 11),
    ("ธค", 12),
];

/// Days from today.
const DAYS_AFTER: [(&str, i32); 4] = [("วันนี้", 0), ("พรุ่งนี้", 1), ("มะรืนนี้", 2), ("มะรืน", 2)];

/// Before a day, saying no more of it.
const BEFORE_A_DAY: [&str; 4] = ["ภายใน", "ใน", "เริ่ม", "ตั้งแต่"];

/// After a weekday: whether it is the one in the week after this.
const WHICH_WEEKDAY: [(&str, bool); 2] = [("หน้า", true), ("นี้", false)];

/// After a weekday of a week gone by.
const GONE_BY: [(&str, ()); 2] = [("ที่แล้ว", ()), ("ที่ผ่านมา", ())];

/// Words that hold those above, and say nothing of when: the moon, to load, these days, half a day, a
/// fridge, to give back, and meals, which are what the event is. Whether "นี้" after one makes the end of
/// it today's: "ข้าวเย็นนี้", "อาบน้ำเย็นนี้" and "ไปคืนนี้" are this evening's.
const OTHER_WORDS: [(&str, bool); 34] = [
    ("พระจันทร์", false),
    ("พระอาทิตย์", false),
    ("บรรทุก", false),
    ("ทุกวันนี้", false),
    ("ตะวัน", false),
    ("ควัน", false),
    ("กลางวัน", false),
    ("ครึ่งวัน", false),
    ("รายวัน", false),
    ("ข้าวเช้า", true),
    ("ข้าวเย็น", true),
    ("มื้อเช้า", false),
    ("มื้อเย็น", false),
    ("มื้อค่ำ", false),
    ("อาหารเช้า", false),
    ("อาหารเย็น", false),
    ("อาหารค่ำ", false),
    ("ตู้เย็น", true),
    ("ห้องเย็น", true),
    ("แช่เย็น", true),
    ("น้ำเย็น", true),
    ("กาแฟเย็น", true),
    ("ชาเย็น", true),
    ("ไปคืน", true),
    ("มาคืน", true),
    ("เอาคืน", true),
    ("ส่งคืน", true),
    ("ขอคืน", true),
    ("รับคืน", true),
    ("จ่ายคืน", true),
    ("ใช้คืน", true),
    ("เงินคืน", true),
    ("ของคืน", true),
    ("รถคืน", true),
];

/// Meals at noon, unless the words say another time.
const LUNCHES: [(&str, ()); 3] = [("ข้าวเที่ยง", ()), ("มื้อเที่ยง", ()), ("อาหารเที่ยง", ())];

/// Words of a title that tell which half of the day it is in.
const TOLD_BY: [(&str, Hint); 6] = [
    ("เช้า", Hint { half: Half::Am, last: 11 }),
    ("ข้าวเย็น", Hint { half: Half::Pm, last: 9 }),
    ("มื้อเย็น", Hint { half: Half::Pm, last: 9 }),
    ("มื้อค่ำ", Hint { half: Half::Pm, last: 9 }),
    ("อาหารเย็น", Hint { half: Half::Pm, last: 9 }),
    ("อาหารค่ำ", Hint { half: Half::Pm, last: 9 }),
];

/// Before a day the event isn't on, or a time it isn't at: "ก่อนเที่ยง", "จนถึงวันศุกร์"; whether a time
/// is as well as a day. "ถึง" alone is also to arrive, on that day and at that time.
const NOT_WHEN: [(&str, bool); 4] = [("ก่อน", true), ("หลัง", false), ("จนถึง", true), ("เมื่อ", true)];

/// The parts of the day, and whether the word is part of others when Thai goes on after it
/// ("เย็นตาโฟ", "คืนหนังสือ").
const PARTS: [(&str, (Part, bool)); 6] = [
    ("เช้า", (Part::Morning, false)),
    ("บ่าย", (Part::Afternoon, false)),
    ("ค่ำ", (Part::Evening, false)),
    ("กลางคืน", (Part::Evening, false)),
    ("เย็น", (Part::Evening, true)),
    ("คืน", (Part::Evening, true)),
];

/// Before a part of the day, or a time of it.
const DURING: [&str; 2] = ["ตอน", "ช่วง"];

/// Before a time of day.
const BEFORE_A_TIME: [&str; 4] = ["ตอน", "ช่วง", "เวลา", "ตั้งแต่"];

/// Words that go on after a time, and are nothing it counts.
const AFTER_A_TIME: [(&str, ()); 4] = [("กับ", ()), ("ที่", ()), ("ทุก", ()), ("ตอน", ())];

/// Units an event comes again by.
const FREQUENCIES: [(&str, Frequency); 5] = [
    ("วัน", Frequency::Daily),
    ("สัปดาห์", Frequency::Weekly),
    ("อาทิตย์", Frequency::Weekly),
    ("เดือน", Frequency::Monthly),
    ("ปี", Frequency::Yearly),
];

/// Between the first and the last of a run.
const TO: [(&str, ()); 5] = [("-", ()), ("–", ()), ("—", ()), ("จนถึง", ()), ("ถึง", ())];

/// A day, how often, "คืนนี้", so long from now, how long, or "ทั้งวัน", at `at`.
pub(super) fn piece(at: At) -> Option<(At, Piece)> {
    let soon = || {
        let (past, minutes) = duration(at.word("อีก")?.spaced())?;
        Some((past, Piece::Time(Time::Soon(minutes))))
    };
    let length = || {
        let from = at.maybe(&["นาน", "เป็นเวลา"]).spaced();
        // "ชั่วโมงเรียน" is a class: an hour is counted, or said to be how long.
        let said = from.i > at.i || from.word("ชั่วโมง").is_none_or(|past| past.spaced().word("ครึ่ง").is_some());
        duration(from).filter(|_| said).map(|(past, minutes)| (past, Piece::Length(minutes)))
    };
    let all_day = || Some((at.word("ทั้งวัน")?, Piece::AllDay));
    every(at).or_else(|| days(at)).or_else(|| part(at)).or_else(soon).or_else(length).or_else(all_day)
}

/// Which half of the day a word of the `title` puts a time in.
pub(super) fn told_by(title: &str) -> Option<Hint> {
    TOLD_BY.iter().find(|(tells, _)| title.contains(tells)).map(|(_, hint)| *hint)
}

/// Noon, for a `title` that names a meal had then.
pub(super) fn at_noon(title: &str) -> Option<Clock> {
    LUNCHES.iter().any(|(lunch, ())| title.contains(lunch)).then(|| Clock::new(12, 0, Half::Day)).flatten()
}

/// Past words that name a day or a time the event isn't at: "ก่อนเที่ยง", "จนถึงวันศุกร์",
/// "วันจันทร์ที่แล้ว", "วันศุกร์ที่ 2 ของเดือน", "ทุก 8 ชั่วโมง". They say what it is about, and stay in the
/// title.
pub(super) fn passed_over(at: At) -> Option<At> {
    let not_when = || {
        let (past, or_time) = at.one_of(&NOT_WHEN)?;
        let past = past.spaced();
        let time = || clock(past).filter(|_| or_time).map(|(past, _)| past);
        day(past).map(|(past, _)| past).or_else(time)
    };
    let gone_by = || Some(weekday_name(at)?.0.spaced().one_of(&GONE_BY)?.0);
    let of_a_month = || {
        let (past, _) = weekday_name(at.maybe(&["ทุก"]))?;
        let first = || past.spaced().one_of(&[("แรก", ()), ("สุดท้าย", ())]).map(|(past, ())| past);
        let numbered = || past.spaced().word("ที่")?.spaced().number()?.0.spaced().word("ของ");
        first().or_else(numbered)
    };
    // No event comes again within a day.
    let within_a_day = || Some(duration(at.word("ทุก")?.spaced())?.0);
    let other_word = || {
        let (past, ends_today) = at.one_of(&OTHER_WORDS)?;
        (!ends_today || past.word("นี้").is_none()).then_some(past)
    };
    // "กินข้าวเที่ยงคืน" is to eat at midnight.
    let lunch = || at.one_of(&LUNCHES).map(|(past, ())| past).filter(|past| past.word("คืน").is_none());
    other_word().or_else(lunch).or_else(not_when).or_else(gone_by).or_else(of_a_month).or_else(within_a_day)
}

/// Past what comes before a time of day at `at`, if anything does. "หลัง" is after it where it starts
/// a word of its own or the time runs on from it, as it is also one's back ("นวดหลัง 5 โมง").
fn before_a_time(at: At) -> At {
    let after = || at.word("หลัง").filter(|past| at.starts_thai() || past.spaced().i == past.i);
    after().unwrap_or_else(|| at.maybe(&BEFORE_A_TIME)).spaced()
}

/// A number at `at`, in digits or in words up to ninety-nine.
fn count(at: At) -> Option<(At, u32)> {
    let ones = |at: At<'_>, tens: u32| {
        let ones = at.one_of(&DIGITS).or_else(|| Some((at.word("เอ็ด")?, 1)));
        ones.map(|(past, ones)| (past.i, tens + ones))
    };
    let in_words = || {
        let tens = at.word("ยี่").map(|past| (past, 2)).or_else(|| at.one_of(&DIGITS));
        let tens = tens.and_then(|(past, tens)| Some((past.word("สิบ")?, tens * 10)));
        let Some((past, tens)) = tens.or_else(|| Some((at.word("สิบ")?, 10))) else { return at.one_of(&DIGITS) };
        Some(ones(past, tens).map_or((past, tens), |(end, count)| (past.on_to(end), count)))
    };
    at.number().filter(|_| at.starts_number()).or_else(in_words)
}

/// A day or a run of them at `at`, with the part of the day it is said with, before it or after.
fn days(at: At) -> Option<(At, Piece)> {
    let start = at.maybe(&BEFORE_A_DAY).spaced();
    if let Some((past, first, last)) = run(start) {
        return Some((past, Piece::Days(first, last)));
    }
    if let Some((past, day)) = day(start) {
        let (past, part) = part_after(past);
        return Some((past, Piece::Day(day, part)));
    }
    // "เย็นวันศุกร์", "คืนพรุ่งนี้".
    let (past, (part, _)) = start.maybe(&DURING).one_of(&PARTS)?;
    let (past, day) = day(past)?;
    Some((past, Piece::Day(day, Some(part))))
}

/// From one day to another: "15 – 17 ธ.ค.", "30 ธ.ค. ถึง 2 ม.ค.", "เสาร์-อาทิตย์นี้".
fn run(at: At) -> Option<(At, Day, Day)> {
    let to = |at: At<'_>| at.spaced().one_of(&TO).map(|(past, ())| past.spaced().i);
    let in_a_month = || {
        let (past, first) = at.maybe(&["วันที่"]).spaced().number().filter(|_| at.starts_number())?;
        let (past, last) = past.on_to(to(past)?).number()?;
        let (past, month, year) = month(past)?;
        (first < last).then_some(())?;
        Some((past, Day::date(month, first, year)?, Day::date(month, last, year)?))
    };
    let of_dates = || {
        let (past, first) = date(at)?;
        let (past, last) = date(past.on_to(to(past)?))?;
        Some((past, first, last))
    };
    let of_weekdays = || {
        let (past, first) = weekday_name(at)?;
        // "เสาร์อาทิตย์" is said in one breath.
        let weekend = past.word("อาทิตย์").filter(|_| first == Weekday::Saturday).map(|past| (past, Weekday::Sunday));
        let (past, last) = weekend.or_else(|| weekday_name(past.on_to(to(past)?)))?;
        let which = past.spaced().one_of(&WHICH_WEEKDAY);
        let (past, next_week) = which.unwrap_or((past, false));
        (which.is_some() || past.ends_thai()).then_some(())?;
        Some((past, Day::Weekday { weekday: first, next_week }, Day::Weekday { weekday: last, next_week: false }))
    };
    in_a_month().or_else(of_dates).or_else(of_weekdays)
}

/// Past the part of the day said after a day ("พรุ่งนี้เช้า", "วันศุกร์ตอนเย็น"), and which it is.
fn part_after(at: At) -> (At, Option<Part>) {
    let part = || {
        let from = at.spaced();
        if clock(from).is_some() {
            return None;
        }
        let (past, (part, joins)) = from.maybe(&DURING).one_of(&PARTS)?;
        let past = past.maybe(&["นี้"]);
        let stands = !joins || past.ends_thai() || clock(past).is_some();
        stands.then_some((past, Some(part)))
    };
    part().unwrap_or((at, None))
}

/// "คืนนี้", "เช้านี้"; "ตอนเย็น", "ช่วงบ่าย".
fn part(at: At) -> Option<(At, Piece)> {
    let from = at.maybe(&DURING);
    let (past, (part, _)) = from.one_of(&PARTS)?;
    if let Some(past) = past.word("นี้") {
        return Some((past, Piece::Day(Day::After(0), Some(part))));
    }
    (from.i > at.i && clock(at).is_none()).then_some((past, Piece::Part(part)))
}

/// How often: "ทุกวัน", "ทุก ๆ 2 สัปดาห์", "ทุกวันจันทร์ พุธ ศุกร์", "ทุกวันจันทร์-ศุกร์", "ทุกวันทำงาน",
/// "ทุกเช้า", "ทุกเช้าวันจันทร์". "ทุกวันที่ 5" is every month's fifth, a day [`days`] reads beside it.
fn every(at: At) -> Option<(At, Piece)> {
    let at = at.word("ทุก")?;
    let at = at.spaced().word("ๆ").unwrap_or(at);
    let (at, interval) = count(at.spaced()).filter(|(_, count)| *count > 0).unwrap_or((at, 1));
    let at = at.spaced();
    if let Some((past, (part, _))) = at.one_of(&PARTS) {
        // "ทุกเช้าเย็น" is two events.
        if past.one_of(&PARTS).is_some() {
            return None;
        }
        let on_weekdays = weekdays(past).map(|(past, on)| (past, Every::week_on(on, interval)));
        let (past, every) = on_weekdays.unwrap_or((past, Every::new(Frequency::Daily, interval)));
        return Some((past, Piece::Every(every, Some(part))));
    }
    // The day itself is left to be read as one.
    if day_of_month(at).is_some() {
        return Some((at, Piece::Every(Every::new(Frequency::Monthly, interval), None)));
    }
    let workweek = || Some((at.one_of(&[("วันทำงาน", ()), ("วันธรรมดา", ())])?.0, Every::WORKWEEK));
    let on_weekdays = || workweek().or_else(|| weekdays(at)).map(|(past, on)| (past, Every::week_on(on, interval)));
    let by_unit = || at.one_of(&FREQUENCIES).map(|(past, frequency)| (past, Every::new(frequency, interval)));
    let (past, every) = on_weekdays().or_else(by_unit)?;
    let (past, part) = part_after(past);
    Some((past, Piece::Every(every, part)))
}

/// Weekdays listed: "วันจันทร์", "วันจันทร์และวันพุธ", "จันทร์ พุธ ศุกร์", "วันจันทร์-ศุกร์".
fn weekdays(at: At) -> Option<(At, [bool; 7])> {
    // "ทุกอาทิตย์" is every week.
    if at.word("อาทิตย์").is_some() {
        return None;
    }
    listed(at, weekday_name, &TO, |at| at.maybe(&[",", "/", "และ", "กับ"]))
}

/// A day at `at`: one from today, a weekday or a date.
pub(super) fn day(at: At) -> Option<(At, Day)> {
    let after = || {
        let past = at.maybe(&["วัน"]);
        let (past, days) = at.one_of(&DAYS_AFTER).or_else(|| past.one_of(&DAYS_AFTER))?;
        Some((past, Day::After(days)))
    };
    let in_days = || {
        let (past, days) = count(at.word("อีก")?.spaced())?;
        let (past, each) = past.spaced().one_of(&[("วัน", 1), ("สัปดาห์", 7), ("อาทิตย์", 7)])?;
        Some((past, Day::After(i32::try_from(days * each).ok()?)))
    };
    after().or_else(in_days).or_else(|| weekday(at)).or_else(|| date(at)).or_else(|| day_of_month(at))
}

/// A weekday's name at `at`, "วัน" before it or not.
fn weekday_name(at: At) -> Option<(At, Weekday)> {
    at.maybe(&["วัน"]).spaced().one_of(&WEEKDAYS)
}

/// "วันศุกร์", "ศุกร์นี้", "วันจันทร์หน้า"; or the date it is said with, "วันจันทร์ที่ 14 ธันวาคม".
fn weekday(at: At) -> Option<(At, Day)> {
    let (past, weekday) = weekday_name(at)?;
    let said_a_day = at.word("วัน").is_some();
    let dated = || {
        let at = past.spaced().word("ที่")?.spaced();
        date(at).or_else(|| numbered_day(at, Some(weekday)))
    };
    if let Some(dated) = dated().filter(|_| said_a_day) {
        return Some(dated);
    }
    let which = past.spaced().one_of(&WHICH_WEEKDAY);
    let stands = said_a_day || (weekday != Weekday::Sunday && at.starts_thai() && past.ends_thai());
    if !stands && (which.is_none() || weekday == Weekday::Sunday) {
        return None;
    }
    let (past, next_week) = which.unwrap_or((past, false));
    Some((past, Day::Weekday { weekday, next_week }))
}

/// "15 ธ.ค.", "วันที่ 15 ธันวาคม 2569", "15/12/2569", "วันที่ 15/12".
fn date(at: At) -> Option<(At, Day)> {
    let from = at.maybe(&["วันที่"]).spaced();
    let by_name = || {
        let (past, day) = from.number().filter(|_| from.starts_number())?;
        let (past, month, year) = month(past)?;
        Some((past, Day::date(month, day, year)?))
    };
    // The day comes first in Thai. Two numbers alone are as well a fraction, or a house's.
    let in_numbers = || {
        let (past, day, month, year) = from.slashed().filter(|(.., year)| from.i > at.i || year.is_some())?;
        let year = match year {
            Some(year) => Some(super::day::year(if (60..=99).contains(&year) { year + 2500 } else { year })?),
            None => None,
        };
        Some((past, Day::date(month, day, year)?))
    };
    by_name().or_else(|| in_numbers().filter(|_| at.is_in_thai))
}

/// A month at `at`, and the year after it when it is there: "ธ.ค. 2569", "ธันวาคม พ.ศ. 2569", or in
/// two digits, "ธ.ค. 69".
fn month(at: At) -> Option<(At, u32, Option<i16>)> {
    let without_points = || at.spaced().one_of(&MONTHS_WITHOUT_POINTS).filter(|(past, _)| past.ends_thai());
    let (past, month) = at.spaced().one_of(&MONTHS).or_else(without_points)?;
    let past = past.maybe(&["."]);
    let year = || {
        let from = past.spaced().maybe(&["พ.ศ.", "ค.ศ.", "ปี"]).spaced();
        let (after, number) = from.number()?;
        let next = after.spaced();
        let time = || clock(next).is_some() || span(next).is_some() || pointed(next, true).is_some();
        let ends = || next.letter().is_none() || next.one_of(&TO).is_some() || time();
        let short = (60..=99).contains(&number) && ends();
        Some((after, super::day::year(if short { number + 2500 } else { number })?))
    };
    Some(year().map_or((past, month, None), |(past, year)| (past, month, Some(year))))
}

/// "วันที่ 5": the next of a day of the month.
fn day_of_month(at: At) -> Option<(At, Day)> {
    numbered_day(at.word("วันที่")?.spaced(), None)
}

/// "5", "5 นี้" or "5 ของเดือน" after what says it is a day, on `weekday` when that is said too.
fn numbered_day(at: At, weekday: Option<Weekday>) -> Option<(At, Day)> {
    let (past, day) = at.number()?;
    let past = past.ends_number()?;
    let of_which = past.spaced().one_of(&[("นี้", ()), ("ของเดือน", ())]).map(|(past, ())| past);
    // "ของทุกเดือน" goes on to say how often.
    let of_every = || past.spaced().word("ของ").filter(|past| past.word("ทุก").is_some());
    Some((of_which.or_else(of_every).unwrap_or(past), Day::of_month(day, weekday)?))
}

/// Two times that share what follows the second: "9.00-12.00 น.", "2-4 ทุ่ม".
pub(super) fn span(at: At) -> Option<(At, Clock, Clock)> {
    let from = before_a_time(at);
    if !from.starts_number() {
        return None;
    }
    let to = |at: At<'_>| at.spaced().one_of(&TO).map(|(past, ())| past.spaced().i);
    let clocks = || {
        let (past, hour) = from.number()?;
        let (past, minute) = past.word(".").or_else(|| past.word(":"))?.minutes()?;
        let past = o_clock(past).unwrap_or(past);
        let end = past.on_to(to(past)?);
        let (past, end) = counted(end).filter(|_| end.number().is_some())?;
        Some((past, Clock::new(hour, minute, Half::Day)?, end))
    };
    let in_the_evening = || {
        let (past, first) = count(from)?;
        let (past, last) = count(past.on_to(to(past)?))?;
        let past = past.spaced().word("ทุ่ม")?;
        let (half_past, minute) = past.spaced().word("ครึ่ง").map_or((past, 0), |past| (past, 30));
        let clock = |hour, minute| Clock::new(hour, minute, Half::Day).filter(|_| (19..=23).contains(&hour));
        Some((half_past, clock(first + 18, 0)?, clock(last + 18, minute)?))
    };
    clocks().or_else(in_the_evening)
}

/// "10.30" or "10.00-11.30", as Thailand writes times: as well a price, so one only `after_a_day` or
/// "เวลา", and with no word after it to count.
pub(super) fn pointed(at: At, after_a_day: bool) -> Option<(At, Time)> {
    let from = at.maybe(&["เวลา"]).spaced();
    if !at.is_in_thai || !(after_a_day || from.i > at.i) || !from.starts_word() {
        return None;
    }
    let one = |at: At<'_>| {
        let (past, hour) = at.number()?;
        let (past, minute) = past.word(".")?.minutes()?;
        Some((past.i, Clock::new(hour, minute, Half::Day)?))
    };
    let (end, start) = one(from)?;
    let past = from.on_to(end);
    let to =
        || one(past.spaced().one_of(&TO)?.0.spaced()).map(|(end, clock)| (past.on_to(end), Time::Span(start, clock)));
    let (past, time) = to().unwrap_or((past, Time::At(start)));
    let counts = past.spaced().letter().is_some_and(char::is_alphanumeric);
    (!counts).then_some((past.ends_number()?, time))
}

/// A time of day at `at`, "ตอน" or "เวลา" before it or not: "เที่ยง", "บ่าย 2", "10 โมงเช้า",
/// "5 โมงเย็น", "2 ทุ่ม", "ตี 3", "14:30 น.", "10.30 น.", each half past with "ครึ่ง".
pub(super) fn clock(at: At) -> Option<(At, Clock)> {
    let at = before_a_time(at);
    named(at).or_else(|| afternoon(at)).or_else(|| counted(at))
}

/// `hour` in `half` at `past`, half past with "ครึ่ง". "ครึ่งชั่วโมง" after a time is how long it is.
fn on_the_hour(past: At, hour: u32, half: Half) -> Option<(At, Clock)> {
    let half_past = past.spaced().word("ครึ่ง").filter(|past| past.word("ชั่วโมง").is_none());
    let (past, minute) = half_past.map_or((past.maybe(&["ตรง"]), 0), |past| (past, 30));
    Some((past, Clock::new(hour, minute, half)?))
}

/// `hour` in `half` at `past` "โมง" or "ทุ่ม": minutes past with "30 นาที" or "30" alone, else as
/// [`on_the_hour`].
fn past_the_hour(past: At, hour: u32, half: Half) -> Option<(At, Clock)> {
    let minutes = || {
        let (past, minute) = count(past.spaced())?;
        Some((past.spaced().word("นาที")?, Clock::new(hour, minute, half)?))
    };
    // Two digits, with no word after them to count and no day they begin: "10 โมง 15 คน" and
    // "10 โมง 15-17 ธ.ค." are at ten.
    let digits = || {
        let (past, minute) = past.spaced().minutes()?;
        let after = past.spaced();
        let ends = match after.one_of(&TO) {
            Some((to, ())) => to.spaced().number().is_none() || clock(to.spaced()).is_some(),
            None => {
                let goes_on = after.one_of(&AFTER_A_TIME).is_some() || day(after).is_some();
                goes_on || !after.letter().is_some_and(char::is_alphanumeric)
            }
        };
        Some((past.ends_number().filter(|_| ends)?, Clock::new(hour, minute, half)?))
    };
    minutes().or_else(digits).or_else(|| on_the_hour(past, hour, half))
}

/// "เที่ยงคืน", "เที่ยง", "ตี 2", "ทุ่มครึ่ง", "ทุ่มหนึ่ง".
fn named(at: At) -> Option<(At, Clock)> {
    if let Some(noon) = at.word("เที่ยง") {
        // The day in "เที่ยงคืนนี้" and "เที่ยงวันศุกร์" is said after the time.
        return match noon.word("คืน") {
            Some(past) if past.word("นี้").is_none() => on_the_hour(past, 0, Half::Day),
            Some(_) => on_the_hour(noon, 0, Half::Day),
            None if day(noon).is_some() => on_the_hour(noon, 12, Half::Day),
            None => on_the_hour(noon.maybe(&["วัน"]), 12, Half::Day),
        };
    }
    if let Some(past) = at.word("ทุ่ม") {
        // "ทุ่มหนึ่ง" is one of them, as "ทุ่มนึง" is spoken.
        let one = past.word("หนึ่ง").or_else(|| past.word("นึง"));
        let is_said = one.is_some() || past.word("ครึ่ง").is_some() || past.word("ตรง").is_some();
        return is_said.then(|| on_the_hour(one.unwrap_or(past), 19, Half::Day)).flatten();
    }
    let (past, hour) = count(at.word("ตี")?.spaced()).filter(|(_, hour)| (1..=6).contains(hour))?;
    on_the_hour(past, hour, Half::Day)
}

/// "บ่ายโมง", "บ่าย 2", "บ่ายสองโมงครึ่ง", "บ่าย 2.30".
fn afternoon(at: At) -> Option<(At, Clock)> {
    let past = at.word("บ่าย")?.spaced();
    if let Some(past) = past.word("โมง") {
        return on_the_hour(past, 1, Half::Pm);
    }
    let count_at = past;
    let (past, hour) = count(count_at).filter(|(_, hour)| (1..=5).contains(hour))?;
    if let Some((past, minute)) = past.word(":").or_else(|| past.word(".")).and_then(At::minutes) {
        return Some((o_clock(past).unwrap_or(past), Clock::new(hour, minute, Half::Pm)?));
    }
    // "บ่าย 2 ชั่วโมง" is an afternoon, for so long.
    let is_hour = duration(count_at).is_none();
    match past.spaced().word("โมง") {
        Some(past) => past_the_hour(past, hour, Half::Pm),
        None => is_hour.then(|| on_the_hour(past, hour, Half::Pm)).flatten(),
    }
}

/// An hour counted, and what follows it: "2 ทุ่ม", "5 โมงเย็น", "10 โมงเช้า", "9 โมง", "14:30 น.",
/// "10.30 น.", "14 น.". Digits without "น." are read as English reads them ("14:30", "3pm").
fn counted(at: At) -> Option<(At, Clock)> {
    let (past, hour) = count(at)?;
    let spaced = past.spaced();
    let told = |past, hours: std::ops::RangeInclusive<u32>, half| {
        hours.contains(&hour).then(|| past_the_hour(past, hour, half)).flatten()
    };
    if let Some(past) = spaced.word("ทุ่ม") {
        return (1..=5).contains(&hour).then(|| past_the_hour(past, hour + 18, Half::Day)).flatten();
    }
    if let Some(past) = spaced.word("โมงเย็น") {
        return told(past, 1..=6, Half::Pm);
    }
    if let Some(past) = spaced.word("โมงเช้า") {
        return told(past, 5..=11, Half::Am);
    }
    if let Some(past) = spaced.word("โมง") {
        return match hour {
            1..=5 => told(past, 1..=5, Half::Pm),
            // Six in the evening, but for a morning said to be one.
            6 => told(past, 6..=6, Half::Guess),
            _ => told(past, 7..=12, Half::Day),
        };
    }
    let minutes = past.word(":").or_else(|| past.word(".")).and_then(At::minutes);
    let (past, minute) = minutes.unwrap_or((past, 0));
    Some((o_clock(past)?, Clock::new(hour, minute, Half::Day)?))
}

/// Past "น." or "นาฬิกา" after a time, when it is there. "น.ส." is Miss.
fn o_clock(at: At) -> Option<At> {
    let at = at.spaced();
    at.word("นาฬิกา").or_else(|| at.word("น.").filter(|past| past.word("ส.").is_none()))
}

/// So much time, in minutes: "2 ชั่วโมง", "ชั่วโมงครึ่ง", "1 ชั่วโมง 30 นาที", "ครึ่งชั่วโมง", "45 นาที".
fn duration(at: At) -> Option<(At, i32)> {
    if let Some(past) = at.word("ครึ่งชั่วโมง") {
        return Some((past, 30));
    }
    let minutes = |at: At<'_>| {
        let (past, minutes) = count(at)?;
        Some((past.spaced().word("นาที")?.i, minutes))
    };
    let hours = || {
        let (past, hours) = count(at).map_or((at, 1), |(past, hours)| (past.spaced(), hours));
        let past = past.word("ชั่วโมง").or_else(|| past.word("ชม."))?;
        if let Some(past) = past.spaced().word("ครึ่ง") {
            return Some((past, hours * 60 + 30));
        }
        let more = minutes(past.spaced()).filter(|(_, minutes)| *minutes < 60);
        Some(more.map_or((past, hours * 60), |(end, more)| (past.on_to(end), hours * 60 + more)))
    };
    let (past, length) = hours().or_else(|| minutes(at).map(|(end, minutes)| (at.on_to(end), minutes)))?;
    let length = i32::try_from(length).ok().filter(|length| *length > 0)?;
    Some((past, length))
}
