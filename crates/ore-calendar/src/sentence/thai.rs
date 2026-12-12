//! When, in Thai: "พรุ่งนี้", "วันศุกร์หน้า", "15 ธ.ค. 2569", "บ่าย 2", "10 โมงเช้า", "2 ทุ่มครึ่ง",
//! "ตี 5", "เที่ยง", "14:30 น.", "2 ชั่วโมง", "ทั้งวัน". Thai runs its words together, so these are
//! read wherever they stand, numbers in Arabic or Thai digits or in words.

use jiff::civil::Weekday;

use super::scan::At;
use super::{Clock, Day, Half, Piece};

/// Numbers in words, up to twelve, as hours are told.
const NUMBERS: [(&str, u32); 12] = [
    ("สิบเอ็ด", 11),
    ("สิบสอง", 12),
    ("สิบ", 10),
    ("หนึ่ง", 1),
    ("สอง", 2),
    ("สาม", 3),
    ("สี่", 4),
    ("ห้า", 5),
    ("หก", 6),
    ("เจ็ด", 7),
    ("แปด", 8),
    ("เก้า", 9),
];

/// The weekdays. "อาทิตย์" alone is a week, so Sunday is read after "วัน" alone.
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

/// The months by their names, then shortened.
const MONTHS: [(&str, u32); 24] = [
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
    ("ม.ค.", 1),
    ("ก.พ.", 2),
    ("มี.ค.", 3),
    ("เม.ย.", 4),
    ("พ.ค.", 5),
    ("มิ.ย.", 6),
    ("ก.ค.", 7),
    ("ส.ค.", 8),
    ("ก.ย.", 9),
    ("ต.ค.", 10),
    ("พ.ย.", 11),
    ("ธ.ค.", 12),
];

/// Days from today.
const DAYS_AFTER: [(&str, i32); 4] = [("วันนี้", 0), ("พรุ่งนี้", 1), ("มะรืนนี้", 2), ("มะรืน", 2)];

/// After a weekday: whether it is the one in the week after this.
const WEEKDAY_AFTER: [(&str, bool); 2] = [("หน้า", true), ("นี้", false)];

/// The Buddhist era's years run 543 ahead.
const BUDDHIST_ERA: u32 = 543;

/// A day, "คืนนี้", how long, or "ทั้งวัน", at `at`.
pub(super) fn piece(at: At) -> Option<(At, Piece)> {
    let other = || {
        let (past, piece) = at.one_of(&[("คืนนี้", Piece::Tonight), ("เย็นนี้", Piece::Tonight), ("ทั้งวัน", Piece::AllDay)])?;
        Some((past, piece))
    };
    day(at).map(|(past, day)| (past, Piece::Day(day))).or_else(other).or_else(|| length(at))
}

/// A number at `at`, in digits or in words.
fn count(at: At) -> Option<(At, u32)> {
    at.number().or_else(|| at.one_of(&NUMBERS))
}

/// A day at `at`: one from today, a weekday or a date.
fn day(at: At) -> Option<(At, Day)> {
    let after = || at.one_of(&DAYS_AFTER).map(|(past, days)| (past, Day::After(days)));
    let in_days = || {
        let (past, days) = count(at.word("อีก")?.spaced())?;
        let past = past.spaced().word("วัน")?;
        Some((past, Day::After(i32::try_from(days).ok()?)))
    };
    after().or_else(in_days).or_else(|| weekday(at)).or_else(|| date(at))
}

/// "วันศุกร์", "ศุกร์นี้", "วันจันทร์หน้า".
fn weekday(at: At) -> Option<(At, Day)> {
    let named = at.word("วัน").map(At::spaced);
    let (past, weekday) = named.unwrap_or(at).one_of(&WEEKDAYS)?;
    if weekday == Weekday::Sunday && named.is_none() {
        return None;
    }
    let after = past.spaced().one_of(&WEEKDAY_AFTER);
    let (past, next_week) = after.unwrap_or((past, false));
    Some((past, Day::Weekday { weekday, next_week }))
}

/// "15 ธ.ค.", "วันที่ 15 ธันวาคม 2569".
fn date(at: At) -> Option<(At, Day)> {
    let at = at.word("วันที่").map_or(at, At::spaced);
    let (past, day) = at.number()?;
    let (past, month) = past.spaced().one_of(&MONTHS)?;
    let year = || {
        let (past, year) = past.spaced().maybe("พ.ศ.").spaced().number()?;
        (year >= 1000).then(|| (past, if year > 2400 { year - BUDDHIST_ERA } else { year }))
    };
    let (past, year) = year().map_or((past, None), |(past, year)| (past, Some(year)));
    Some((past, Day::date(month, day, year)?))
}

/// A time of day at `at`, "ตอน" or "เวลา" before it or not: "เที่ยง", "บ่าย 2", "10 โมงเช้า",
/// "5 โมงเย็น", "2 ทุ่ม", "ตี 3", "14:30 น.", "10.30 น.", each half past with "ครึ่ง".
pub(super) fn clock(at: At) -> Option<(At, Clock)> {
    let at = at.one_of(&[("ตอน", ()), ("เวลา", ())]).map_or(at, |(past, ())| past.spaced());
    let (past, hour, minute) = named(at).or_else(|| afternoon(at)).or_else(|| counted(at))?;
    // "ครึ่งชั่วโมง" after a time is how long it is, not half past.
    let half = past.spaced().word("ครึ่ง").filter(|half| minute == 0 && half.word("ชั่วโมง").is_none());
    let (past, minute) = half.map_or((past, minute), |past| (past, 30));
    Some((past, Clock::new(hour, minute, Half::Day)?))
}

/// "เที่ยงคืน", "เที่ยง", "ตี 2".
fn named(at: At) -> Option<(At, u32, u32)> {
    let noon = || at.one_of(&[("เที่ยงคืน", 0), ("เที่ยงวัน", 12), ("เที่ยงตรง", 12), ("เที่ยง", 12)]);
    let night = || {
        let (past, hour) = count(at.word("ตี")?.spaced())?;
        (1..=6).contains(&hour).then_some((past, hour))
    };
    let (past, hour) = noon().or_else(night)?;
    Some((past, hour, 0))
}

/// "บ่ายโมง", "บ่าย 2", "บ่ายสองโมง".
fn afternoon(at: At) -> Option<(At, u32, u32)> {
    let past = at.word("บ่าย")?.spaced();
    if let Some(past) = past.word("โมง") {
        return Some((past, 13, 0));
    }
    let (past, hour) = count(past)?;
    let past = past.spaced().maybe("โมง");
    (1..=5).contains(&hour).then_some((past, hour + 12, 0))
}

/// An hour counted, and what follows it: "2 ทุ่ม", "5 โมงเย็น", "10 โมงเช้า", "9 โมง", "14:30 น.",
/// "10.30 น.", "14 น.". Digits without "น." are read as English reads them ("14:30", "3pm").
fn counted(at: At) -> Option<(At, u32, u32)> {
    let (past, hour) = count(at)?;
    let spaced = past.spaced();
    if let Some(past) = spaced.word("ทุ่ม") {
        return (1..=5).contains(&hour).then_some((past, hour + 18, 0));
    }
    if let Some(past) = spaced.word("โมงเย็น") {
        return (1..=6).contains(&hour).then_some((past, hour + 12, 0));
    }
    if let Some(past) = spaced.word("โมงเช้า") {
        return (5..=11).contains(&hour).then_some((past, hour, 0));
    }
    if let Some(past) = spaced.word("โมง") {
        let afternoon = if (1..=6).contains(&hour) { 12 } else { 0 };
        return (1..=12).contains(&hour).then_some((past, hour + afternoon, 0));
    }
    if let Some((past, minute)) = past.word(":").or_else(|| past.word(".")).and_then(At::number) {
        return Some((o_clock(past)?, hour, minute));
    }
    Some((o_clock(past)?, hour, 0))
}

/// Past "น." after a time, when it is there.
fn o_clock(at: At) -> Option<At> {
    at.spaced().word("น.")
}

/// How long, "นาน" or "เป็นเวลา" before it or not: "2 ชั่วโมง", "ชั่วโมงครึ่ง", "ครึ่งชั่วโมง",
/// "45 นาที".
fn length(at: At) -> Option<(At, Piece)> {
    let at = at.one_of(&[("นาน", ()), ("เป็นเวลา", ())]).map_or(at, |(past, ())| past.spaced());
    if let Some(past) = at.word("ครึ่งชั่วโมง") {
        return Some((past, Piece::Length(30)));
    }
    let counted = count(at);
    let spaced = counted.map_or(at, |(past, _)| past.spaced());
    let (past, minutes) = if let Some(past) = spaced.word("ชั่วโมง") {
        let hours = counted.map_or(1, |(_, hours)| hours);
        let half = past.spaced().word("ครึ่ง");
        (half.unwrap_or(past), hours * 60 + if half.is_some() { 30 } else { 0 })
    } else {
        (spaced.word("นาที")?, counted?.1)
    };
    let minutes = i32::try_from(minutes).ok().filter(|minutes| *minutes > 0)?;
    Some((past, Piece::Length(minutes)))
}
