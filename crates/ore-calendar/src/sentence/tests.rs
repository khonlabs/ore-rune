use jiff::Timestamp;
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;

use super::{Sentence, When};
use crate::time::instant;

/// Saturday 12 December 2026, 10:30 in Bangkok.
fn now() -> Timestamp {
    instant(date(2026, 12, 12).at(10, 30, 0, 0), &zone())
}

fn zone() -> TimeZone {
    TimeZone::get("Asia/Bangkok").unwrap()
}

fn read(words: &str) -> Sentence {
    Sentence::read(words, now(), &zone())
}

/// `day` at `hour`:`minute` in Bangkok.
fn at(day: Date, hour: i8, minute: i8) -> Timestamp {
    instant(day.at(hour, minute, 0, 0), &zone())
}

fn days(start: Date, end: Date) -> When {
    When::Days { start, end }
}

#[track_caller]
fn reads(words: &str, title: &str, when: When) {
    assert_eq!(read(words), Sentence { title: title.to_owned(), when }, "{words}");
}

#[test]
fn a_title_alone_says_nothing_of_when() {
    reads("Dentist", "Dentist", When::Unsaid);
    reads("  Call   Mai  ", "Call Mai", When::Unsaid);
    reads("", "", When::Unsaid);
}

#[test]
fn a_day_alone_is_a_whole_day() {
    reads("Holiday tomorrow", "Holiday", days(date(2026, 12, 13), date(2026, 12, 14)));
    reads("Dentist on Dec 15", "Dentist", days(date(2026, 12, 15), date(2026, 12, 16)));
    reads("Trip 2 January", "Trip", days(date(2027, 1, 2), date(2027, 1, 3)));
    reads("Party 15th of March 2028", "Party", days(date(2028, 3, 15), date(2028, 3, 16)));
    reads("Release 2027-02-01", "Release", days(date(2027, 2, 1), date(2027, 2, 2)));
    reads("Offsite in 3 days all day", "Offsite", days(date(2026, 12, 15), date(2026, 12, 16)));
    reads("Leave all day", "Leave", days(date(2026, 12, 12), date(2026, 12, 13)));
}

#[test]
fn a_date_without_its_year_is_the_next_to_come() {
    reads("Review Dec 1", "Review", days(date(2027, 12, 1), date(2027, 12, 2)));
    reads("Leap Feb 29", "Leap", days(date(2028, 2, 29), date(2028, 3, 1)));
    reads("Review Dec 12", "Review", days(date(2026, 12, 12), date(2026, 12, 13)));
}

#[test]
fn weekdays_are_the_next_today_among_them_and_next_is_next_weeks() {
    reads("Brunch Saturday", "Brunch", days(date(2026, 12, 12), date(2026, 12, 13)));
    reads("Gym friday", "Gym", days(date(2026, 12, 18), date(2026, 12, 19)));
    reads("Gym next fri", "Gym", days(date(2026, 12, 18), date(2026, 12, 19)));
    reads("Gym next Sunday", "Gym", days(date(2026, 12, 20), date(2026, 12, 21)));
    reads("Plan on mon", "Plan", days(date(2026, 12, 14), date(2026, 12, 15)));
}

#[test]
fn short_weekdays_and_months_need_their_cue() {
    reads("Sat exam prep", "Sat exam prep", When::Unsaid);
    reads("Watch the sun", "Watch the sun", When::Unsaid);
    reads("Wed 3pm", "", When::From(at(date(2026, 12, 16), 15, 0)));
    reads("Read on may", "Read on may", When::Unsaid);
    reads("Satellite launch", "Satellite launch", When::Unsaid);
}

#[test]
fn a_time_alone_is_today_or_tomorrow_once_it_has_passed() {
    let today = date(2026, 12, 12);
    let tomorrow = date(2026, 12, 13);
    reads("Lunch at noon", "Lunch", When::From(at(today, 12, 0)));
    reads("Call 3pm", "Call", When::From(at(today, 15, 0)));
    reads("Standup 9:30am", "Standup", When::From(at(tomorrow, 9, 30)));
    reads("Run at 6", "Run", When::From(at(today, 18, 0)));
    reads("Run at 8", "Run", When::From(at(tomorrow, 8, 0)));
    reads("Deploy 14:00", "Deploy", When::From(at(today, 14, 0)));
    reads("Night shift 22:15", "Night shift", When::From(at(today, 22, 15)));
    reads("Flight midnight", "Flight", When::From(at(tomorrow, 0, 0)));
}

#[test]
fn bare_numbers_stay_in_the_title() {
    reads("Room 3 sync", "Room 3 sync", When::Unsaid);
    reads("Team 2-3", "Team 2-3", When::Unsaid);
    reads("Call 555-1234", "Call 555-1234", When::Unsaid);
}

#[test]
fn a_day_and_a_time_together() {
    let tomorrow = date(2026, 12, 13);
    reads("Lunch with Mai tomorrow at noon", "Lunch with Mai", When::From(at(tomorrow, 12, 0)));
    reads("Dinner Fri 7pm", "Dinner", When::From(at(date(2026, 12, 18), 19, 0)));
    reads("Interview 9am on Dec 20", "Interview", When::From(at(date(2026, 12, 20), 9, 0)));
}

#[test]
fn spans_take_the_end_s_half_of_the_day() {
    let today = date(2026, 12, 12);
    reads("Review 3-4pm", "Review", When::Between(at(today, 15, 0), at(today, 16, 0)));
    reads("Lunch 11-1pm", "Lunch", When::Between(at(today, 11, 0), at(today, 13, 0)));
    reads("Workshop 11:00 – 12:30", "Workshop", When::Between(at(today, 11, 0), at(today, 12, 30)));
    reads(
        "Standup Mon 9:30-9:45am",
        "Standup",
        When::Between(at(date(2026, 12, 14), 9, 30), at(date(2026, 12, 14), 9, 45)),
    );
    reads("Shift from 9 to 5", "Shift", When::Between(at(date(2026, 12, 13), 9, 0), at(date(2026, 12, 13), 17, 0)));
    let late = When::Between(at(today, 22, 0), at(date(2026, 12, 13), 2, 0));
    reads("Party 10pm-2am", "Party", late);
}

#[test]
fn a_length_sets_the_end() {
    let today = date(2026, 12, 12);
    reads("Focus at 2pm for 2 hours", "Focus", When::Between(at(today, 14, 0), at(today, 16, 0)));
    reads("Call 4pm for 45 min", "Call", When::Between(at(today, 16, 0), at(today, 16, 45)));
    reads("Hike 1pm for 1.5h", "Hike", When::Between(at(today, 13, 0), at(today, 14, 30)));
    reads("Chat 5pm for half an hour", "Chat", When::Between(at(today, 17, 0), at(today, 17, 30)));
}

#[test]
fn tonight_reads_the_evening() {
    let today = date(2026, 12, 12);
    reads("Dinner tonight", "Dinner", When::From(at(today, 19, 0)));
    reads("Movie tonight at 9", "Movie", When::From(at(today, 21, 0)));
}

#[test]
fn what_is_said_twice_stays_in_the_title() {
    reads("Move Friday to Monday", "Move to Monday", days(date(2026, 12, 18), date(2026, 12, 19)));
}

#[test]
fn thai_days() {
    reads("ไปหาหมอพรุ่งนี้", "ไปหาหมอ", days(date(2026, 12, 13), date(2026, 12, 14)));
    reads("ส่งงาน มะรืนนี้", "ส่งงาน", days(date(2026, 12, 14), date(2026, 12, 15)));
    reads("ประชุม วันศุกร์", "ประชุม", days(date(2026, 12, 18), date(2026, 12, 19)));
    reads("ประชุม วันจันทร์หน้า", "ประชุม", days(date(2026, 12, 14), date(2026, 12, 15)));
    reads("ทำบุญ วันอาทิตย์", "ทำบุญ", days(date(2026, 12, 13), date(2026, 12, 14)));
    reads("สรุปงานอาทิตย์หน้า", "สรุปงานอาทิตย์หน้า", When::Unsaid);
    reads("สอบ 15 ธ.ค.", "สอบ", days(date(2026, 12, 15), date(2026, 12, 16)));
    reads("ปีใหม่ วันที่ 1 มกราคม 2570", "ปีใหม่", days(date(2027, 1, 1), date(2027, 1, 2)));
    reads("ลา อีก ๓ วัน ทั้งวัน", "ลา", days(date(2026, 12, 15), date(2026, 12, 16)));
}

#[test]
fn thai_times() {
    let today = date(2026, 12, 12);
    let tomorrow = date(2026, 12, 13);
    reads("ประชุมทีม พรุ่งนี้ บ่าย 2", "ประชุมทีม", When::From(at(tomorrow, 14, 0)));
    reads("กินข้าว เที่ยง", "กินข้าว", When::From(at(today, 12, 0)));
    reads("วิ่ง ตี 5", "วิ่ง", When::From(at(tomorrow, 5, 0)));
    reads("ดูหนัง 2 ทุ่มครึ่ง", "ดูหนัง", When::From(at(today, 20, 30)));
    reads("นัดลูกค้า 10 โมงเช้า พรุ่งนี้", "นัดลูกค้า", When::From(at(tomorrow, 10, 0)));
    reads("กาแฟ บ่ายโมง", "กาแฟ", When::From(at(today, 13, 0)));
    reads("เลิกงาน ห้าโมงเย็น", "เลิกงาน", When::From(at(today, 17, 0)));
    reads("ประชุม ตอน 14:30 น.", "ประชุม", When::From(at(today, 14, 30)));
    reads("โทรหาแม่ 19.15 น.", "โทรหาแม่", When::From(at(today, 19, 15)));
    reads("ปาร์ตี้คืนนี้", "ปาร์ตี้", When::From(at(today, 19, 0)));
}

#[test]
fn thai_spans_and_lengths() {
    let today = date(2026, 12, 12);
    reads("อบรม บ่าย 1 ถึง บ่าย 4", "อบรม", When::Between(at(today, 13, 0), at(today, 16, 0)));
    reads("ประชุม บ่าย 2 ถึง 4 โมงเย็น", "ประชุม", When::Between(at(today, 14, 0), at(today, 16, 0)));
    reads("ประชุม 2-4 โมงเย็น", "ประชุม", When::Between(at(today, 14, 0), at(today, 16, 0)));
    reads("สัมมนา 13:00-15:30", "สัมมนา", When::Between(at(today, 13, 0), at(today, 15, 30)));
    reads("ซ้อมดนตรี บ่าย 3 นาน 2 ชั่วโมง", "ซ้อมดนตรี", When::Between(at(today, 15, 0), at(today, 17, 0)));
    reads("คุยงาน บ่าย 2 ครึ่งชั่วโมง", "คุยงาน", When::Between(at(today, 14, 0), at(today, 14, 30)));
    reads("ยิม 5 โมงเย็น ชั่วโมงครึ่ง", "ยิม", When::Between(at(today, 17, 0), at(today, 18, 30)));
}
