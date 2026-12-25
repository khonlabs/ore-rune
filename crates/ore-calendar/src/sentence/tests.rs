use jiff::Timestamp;
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;

use super::{Sentence, When};
use crate::describe::describe;
use crate::draft::tests::store;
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
    assert_eq!(read(words), Sentence { title: title.to_owned(), when, repeats: None }, "{words}");
}

/// The same of an event that repeats from `first` on, how in words.
#[track_caller]
fn repeats(words: &str, title: &str, when: When, first: Date, how: &str) {
    let read = read(words);
    let repeats = read.repeats.map(|rule| describe(&rule, first, &zone()));
    assert_eq!((read.title.as_str(), read.when, repeats.as_deref()), (title, when, Some(how)), "{words}");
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
fn numbers_that_only_look_like_times_stay_in_the_title() {
    for words in [
        "1:1 with Mika",
        "Top 5 ideas",
        "Buy iPhone 15",
        "On call 24/7",
        "Eat 5 a day",
        "Room 3a",
        "Chapters 13-14",
        "Budget 3.30",
        "Version 2.10 release",
        "Call 02-123-4567",
        "Review Q3 2026",
        "Dentist 3/4/2026",
        "Meeting on the 3rd floor",
        "Interview, 2nd round",
        "Pills every morning and evening",
        "น.ส. มะลิ ห้อง 9 น.ส. ดาว",
        "ซื้อของ 5 ชิ้น",
        "ราคา 15.50 บาท",
        "บ้านเลขที่ 15/12",
        "กินยาทุก 8 ชั่วโมง",
        "กินยาทุกเช้าเย็น",
    ] {
        reads(words, words, When::Unsaid);
    }
    reads("1:1 with Mika 3pm", "1:1 with Mika", When::From(at(date(2026, 12, 12), 15, 0)));
}

#[test]
fn a_day_or_time_the_event_isn_t_at_stays_in_the_title() {
    let tomorrow = days(date(2026, 12, 13), date(2026, 12, 14));
    reads("Friday's demo", "Friday's demo", When::Unsaid);
    reads("Friday’s demo tomorrow", "Friday’s demo", tomorrow);
    reads("Report on last Friday tomorrow", "Report on last Friday", tomorrow);
    reads("Finish before 5pm tomorrow", "Finish before 5pm", tomorrow);
    reads("Plan the first Monday of May tomorrow", "Plan the first Monday of May", tomorrow);
    reads("Black Friday sale tomorrow", "Black Friday sale", tomorrow);
    reads("Open until Friday tomorrow", "Open until Friday", tomorrow);
    reads("สรุปวันศุกร์ที่แล้ว พรุ่งนี้", "สรุปวันศุกร์ที่แล้ว", tomorrow);
    reads("ส่งงานก่อนเที่ยง พรุ่งนี้", "ส่งงานก่อนเที่ยง", tomorrow);
    reads("วันไหว้พระจันทร์", "วันไหว้พระจันทร์", When::Unsaid);
    reads("คุยกับคุณจันทร์เพ็ญ พรุ่งนี้", "คุยกับคุณจันทร์เพ็ญ", tomorrow);
    reads("กินข้าวเย็นพรุ่งนี้", "กินข้าวเย็น", tomorrow);
    reads("บรรทุกวัน", "บรรทุกวัน", When::Unsaid);
    reads("ชีวิตทุกวันนี้", "ชีวิตทุกวันนี้", When::Unsaid);
}

#[test]
fn addresses_are_left_whole() {
    let link = "Watch https://example.com/2026-12-15/3pm";
    reads(link, link, When::Unsaid);
    reads("Mail 3pm@example.com tomorrow", "Mail 3pm@example.com", days(date(2026, 12, 13), date(2026, 12, 14)));
}

#[test]
fn the_title_keeps_nothing_of_where_the_time_stood() {
    let today = date(2026, 12, 12);
    let at_three = When::From(at(today, 15, 0));
    reads("Lunch (3pm)", "Lunch", at_three);
    reads("Lunch (3pm) with Mai", "Lunch with Mai", at_three);
    reads("Lunch (with Mai, 3pm)", "Lunch (with Mai)", at_three);
    reads("Lunch (3pm, with Mai)", "Lunch (with Mai)", at_three);
    reads("(3pm) Lunch", "Lunch", at_three);
    reads("Lunch 3pm @ Café Luna", "Lunch @ Café Luna", at_three);
    reads("Review - 3pm - budget", "Review - budget", at_three);
    reads("Call at 3 o’clock", "Call", at_three);
    reads("Dinner Dec 15, 3pm with Mai", "Dinner with Mai", When::From(at(date(2026, 12, 15), 15, 0)));
    reads("Send it by Friday", "Send it", days(date(2026, 12, 18), date(2026, 12, 19)));
    reads("Holiday the day after tomorrow", "Holiday", days(date(2026, 12, 14), date(2026, 12, 15)));
}

#[test]
fn a_weekday_said_with_its_date_is_one_day() {
    let monday = days(date(2026, 12, 14), date(2026, 12, 15));
    reads("Review Monday, December 14", "Review", monday);
    reads("Review Mon 14 Dec", "Review", monday);
    reads("Review Dec 14 (Monday)", "Review", monday);
    reads("ประชุม วันจันทร์ที่ 14 ธันวาคม 2569", "ประชุม", monday);
    reads("ประชุม วันจันทร์ที่ 14", "ประชุม", monday);
    reads("Mon, 3pm Gym", "Gym", When::From(at(date(2026, 12, 14), 15, 0)));
    let christmas = days(date(2026, 12, 25), date(2026, 12, 26));
    reads("Lunch Friday the 25th", "Lunch", christmas);
    reads("Lunch Friday 25th", "Lunch", christmas);
    reads("Lunch Friday 25 December", "Lunch", christmas);
    reads("ดูหนัง วันศุกร์ที่ 25", "ดูหนัง", christmas);
    // The next Friday that is one, not the next 13th.
    reads("Watch it Friday the 13th", "Watch it", days(date(2027, 8, 13), date(2027, 8, 14)));
    reads("Interview Friday 2nd round", "Interview 2nd round", days(date(2026, 12, 18), date(2026, 12, 19)));
    // One that falls on another day isn't it.
    reads("Review Dec 15 (Monday)", "Review (Monday)", days(date(2026, 12, 15), date(2026, 12, 16)));
}

#[test]
fn a_run_of_days() {
    let trip = days(date(2026, 12, 15), date(2026, 12, 18));
    reads("Trip Dec 15-17", "Trip", trip);
    reads("Trip 15 – 17 December 2026", "Trip", trip);
    reads("Trip Dec 15 to Dec 17", "Trip", trip);
    reads("ไปเที่ยว 15-17 ธ.ค.", "ไปเที่ยว", trip);
    reads("ไปเที่ยว 15 ธ.ค. ถึง 17 ธ.ค. 2569", "ไปเที่ยว", trip);
    let new_year = days(date(2026, 12, 30), date(2027, 1, 3));
    reads("Leave Dec 30 - Jan 2", "Leave", new_year);
    reads("Leave Dec 30 – Jan 2, 2027", "Leave", new_year);
    reads("ลา 30 ธ.ค. - 2 ม.ค. 2570", "ลา", new_year);
    reads("Camp from Friday to Sunday", "Camp", days(date(2026, 12, 18), date(2026, 12, 21)));
    reads("เข้าค่าย เสาร์-อาทิตย์หน้า", "เข้าค่าย", days(date(2026, 12, 19), date(2026, 12, 21)));
}

#[test]
fn a_year_is_of_either_era() {
    let day = days(date(2026, 12, 15), date(2026, 12, 16));
    reads("Exam Dec 15 2569", "Exam", day);
    reads("Exam 2569-12-15", "Exam", day);
    reads("สอบ 15 ธ.ค. 69", "สอบ", day);
    reads("สอบ 15 ธ.ค 2026", "สอบ", day);
    reads("สอบ 15 ธันวา พ.ศ. ๒๕๖๙", "สอบ", day);
    reads("สอบ 15 ธค 69", "สอบ", day);
    // A number that is no year is left.
    reads("Order Dec 15 1200 plates", "Order 1200 plates", day);
}

#[test]
fn a_date_in_numbers_is_read_where_they_show_which_is_the_day() {
    let day = days(date(2026, 12, 15), date(2026, 12, 16));
    reads("Exam 15/12/2026", "Exam", day);
    reads("Exam 12/15/2026", "Exam", day);
    reads("สอบ 15/12/2569", "สอบ", day);
    reads("สอบ 15/12/69", "สอบ", day);
    reads("สอบ วันที่ 15/12", "สอบ", day);
    // The day comes first in Thai.
    reads("สอบ 5/1/2570", "สอบ", days(date(2027, 1, 5), date(2027, 1, 6)));
}

#[test]
fn a_day_of_the_month_is_the_next() {
    let fifth = date(2027, 1, 5);
    reads("Pay rent on the 5th", "Pay rent", days(fifth, date(2027, 1, 6)));
    reads("Pay rent by the 5th at 9", "Pay rent", When::From(at(fifth, 9, 0)));
    reads("จ่ายค่าเช่า วันที่ 5", "จ่ายค่าเช่า", days(fifth, date(2027, 1, 6)));
}

#[test]
fn an_end_on_another_day_than_the_start() {
    let conference = When::Between(at(date(2026, 12, 15), 9, 0), at(date(2026, 12, 17), 17, 0));
    reads("Conference Dec 15 9am to Dec 17 5pm", "Conference", conference);
    reads("Conference Dec 15-17 9am-5pm", "Conference", conference);
    reads("สัมมนา 15 ธ.ค. 9 โมง ถึง 17 ธ.ค. 5 โมงเย็น", "สัมมนา", conference);
    let party = When::Between(at(date(2026, 12, 31), 22, 0), at(date(2027, 1, 1), 2, 0));
    reads("Party 31 Dec 10pm - 1 Jan 2am", "Party", party);
}

#[test]
fn the_title_tells_a_time_s_half_too() {
    let (today, tomorrow) = (date(2026, 12, 12), date(2026, 12, 13));
    reads("Dinner at 8", "Dinner", When::From(at(today, 20, 0)));
    reads("Dinner from 8 to 10", "Dinner", When::Between(at(today, 20, 0), at(today, 22, 0)));
    reads("Dinner prep at 10", "Dinner prep", When::From(at(tomorrow, 10, 0)));
    reads("Movie night at 9", "Movie night", When::From(at(today, 21, 0)));
    reads("Breakfast tomorrow at 7", "Breakfast", When::From(at(tomorrow, 7, 0)));
    reads("วิ่งเช้า 6 โมง", "วิ่งเช้า", When::From(at(tomorrow, 6, 0)));
    reads("กินข้าวเย็น 6 โมง", "กินข้าวเย็น", When::From(at(today, 18, 0)));
}

#[test]
fn the_part_of_the_day_said_with_it_tells_a_time_s_half() {
    let (today, tomorrow) = (date(2026, 12, 12), date(2026, 12, 13));
    reads("Movie tomorrow evening at 8", "Movie", When::From(at(tomorrow, 20, 0)));
    reads("Run tomorrow morning at 6", "Run", When::From(at(tomorrow, 6, 0)));
    reads("Run at 6 in the morning", "Run", When::From(at(tomorrow, 6, 0)));
    reads("Walk tomorrow morning", "Walk", When::From(at(tomorrow, 9, 0)));
    reads("Walk this afternoon", "Walk", When::From(at(today, 13, 0)));
    reads("วิ่ง พรุ่งนี้เช้า 6 โมง", "วิ่ง", When::From(at(tomorrow, 6, 0)));
    reads("วิ่ง พรุ่งนี้เช้า", "วิ่ง", When::From(at(tomorrow, 9, 0)));
    reads("กินข้าว เย็นวันศุกร์", "กินข้าว", When::From(at(date(2026, 12, 18), 19, 0)));
    reads("กินข้าว เย็นนี้ 6 โมง", "กินข้าว", When::From(at(today, 18, 0)));
    // What only begins with the word isn't it.
    reads("กิน เย็นตาโฟ พรุ่งนี้", "กิน เย็นตาโฟ", days(tomorrow, date(2026, 12, 14)));
}

#[test]
fn the_night_goes_on_past_midnight() {
    let tomorrow = date(2026, 12, 13);
    reads("Launch tonight at midnight", "Launch", When::From(at(tomorrow, 0, 0)));
    reads("Launch tonight at 2am", "Launch", When::From(at(tomorrow, 2, 0)));
    reads("Party tonight 11-1", "Party", When::Between(at(date(2026, 12, 12), 23, 0), at(tomorrow, 1, 0)));
    reads("ดูบอล คืนนี้ ตี 2", "ดูบอล", When::From(at(tomorrow, 2, 0)));
    reads("นับถอยหลัง เที่ยงคืนนี้", "นับถอยหลัง", When::From(at(tomorrow, 0, 0)));
}

#[test]
fn a_day_whose_time_has_passed_today_is_the_next_one() {
    reads("Brunch Saturday 9am", "Brunch", When::From(at(date(2026, 12, 19), 9, 0)));
    reads("Brunch Saturday 11am", "Brunch", When::From(at(date(2026, 12, 12), 11, 0)));
    reads("ประชุม วันเสาร์ 9 โมงเช้า", "ประชุม", When::From(at(date(2026, 12, 19), 9, 0)));
}

#[test]
fn a_length_without_a_time_keeps_the_usual_start() {
    let (today, tomorrow) = (date(2026, 12, 12), date(2026, 12, 13));
    reads("Focus for 2 hours", "Focus", When::For { day: today, minutes: 120 });
    reads("Focus tomorrow for 90 minutes", "Focus", When::For { day: tomorrow, minutes: 90 });
    reads("Conference tomorrow for 3 days", "Conference", days(tomorrow, date(2026, 12, 16)));
    reads("อ่านหนังสือ พรุ่งนี้ 2 ชั่วโมง", "อ่านหนังสือ", When::For { day: tomorrow, minutes: 120 });

    let store = store();
    let time = read("Focus tomorrow for 90 minutes").time(&store, now(), &zone()).unwrap();
    assert_eq!(time.window(&zone()).start, at(tomorrow, 9, 0));
    assert_eq!(time.window(&zone()).end, at(tomorrow, 10, 30));
}

#[test]
fn a_length_in_hours_and_minutes() {
    let today = date(2026, 12, 12);
    let to_half_past_three = When::Between(at(today, 14, 0), at(today, 15, 30));
    reads("Focus 2pm for 1 hour 30 minutes", "Focus", to_half_past_three);
    reads("Focus 2pm for 1h30", "Focus", to_half_past_three);
    reads("ประชุม บ่าย 2 นาน 1 ชั่วโมง 30 นาที", "ประชุม", to_half_past_three);
    reads("คุยงาน บ่าย 2 สามสิบนาที", "คุยงาน", When::Between(at(today, 14, 0), at(today, 14, 30)));
    reads("ปลูกต้นไม้ 100 ต้น for 100 trees", "ปลูกต้นไม้ 100 ต้น for 100 trees", When::Unsaid);
}

#[test]
fn hours_from_now() {
    let today = date(2026, 12, 12);
    reads("Call back in 2 hours", "Call back", When::From(at(today, 12, 30)));
    reads("Call back in half an hour", "Call back", When::From(at(today, 11, 0)));
    reads("โทรกลับ อีก 2 ชั่วโมง", "โทรกลับ", When::From(at(today, 12, 30)));
    reads("โทรกลับ อีกครึ่งชั่วโมง", "โทรกลับ", When::From(at(today, 11, 0)));
}

#[test]
fn what_comes_again() {
    let (saturday, monday) = (date(2026, 12, 12), date(2026, 12, 14));
    let day = |day| days(day, crate::time::add_days(day, 1));
    repeats("Gym every day", "Gym", day(saturday), saturday, "Daily");
    repeats("Gym every other day", "Gym", day(saturday), saturday, "Every 2 days");
    repeats("Standup every Monday at 9", "Standup", When::From(at(monday, 9, 0)), monday, "Weekly on Monday");
    repeats(
        "Standup every weekday 9:30-9:45am",
        "Standup",
        When::Between(at(monday, 9, 30), at(monday, 9, 45)),
        monday,
        "Every weekday",
    );
    repeats("Class every Mon and Wed", "Class", day(monday), monday, "Weekly on Monday and Wednesday");
    repeats("Run every morning", "Run", When::From(at(date(2026, 12, 13), 9, 0)), date(2026, 12, 13), "Daily");
    repeats("ประชุม ทุกวันจันทร์ 9 โมง", "ประชุม", When::From(at(monday, 9, 0)), monday, "Weekly on Monday");
    repeats("เรียน ทุกวันจันทร์และวันพุธ", "เรียน", day(monday), monday, "Weekly on Monday and Wednesday");
    repeats("ออกกำลัง ทุกวัน", "ออกกำลัง", day(saturday), saturday, "Daily");
    repeats("จ่ายค่าเช่า ทุกวันที่ 5", "จ่ายค่าเช่า", day(date(2027, 1, 5)), date(2027, 1, 5), "Monthly on day 5");
    let january = date(2027, 1, 5);
    repeats("Rent every month on the 5th", "Rent", day(january), january, "Monthly on day 5");
    repeats("ค่าเช่า วันที่ 5 ของทุกเดือน", "ค่าเช่า", day(january), january, "Monthly on day 5");
    repeats("ประชุม ทุก ๆ 2 สัปดาห์ วันจันทร์", "ประชุม", day(monday), monday, "Every 2 weeks on Monday");
    let friday = date(2026, 12, 18);
    repeats("ตีแบด ทุกเย็นวันศุกร์", "ตีแบด", When::From(at(friday, 19, 0)), friday, "Weekly on Friday");
    // The night of a Friday is the next day's once it is past midnight.
    let late = date(2026, 12, 19);
    repeats("DJ set every Friday night at 1am", "DJ set", When::From(at(late, 1, 0)), late, "Weekly on Saturday");
}

#[test]
fn a_day_of_what_comes_again_is_said_with_it() {
    let whole = |day| days(day, crate::time::add_days(day, 1));
    let new_year = date(2027, 1, 1);
    for words in
        ["Pay rent on the 1st of every month", "Pay rent 1st of every month", "Pay rent every month on the 1st"]
    {
        repeats(words, "Pay rent", whole(new_year), new_year, "Monthly on day 1");
    }
    reads("Pay rent on the 1st of the month", "Pay rent", whole(new_year));
    repeats("จ่ายค่าเช่า วันที่ 1 ของทุกเดือน", "จ่ายค่าเช่า", whole(new_year), new_year, "Monthly on day 1");
    let monday = date(2026, 12, 14);
    repeats("ประชุมวันจันทร์ของทุกสัปดาห์", "ประชุม", whole(monday), monday, "Weekly on Monday");
    let december = date(2027, 12, 5);
    let yearly = "Annually on 5 December";
    repeats("วันเกิดพ่อ 5 ธันวาของทุกปี", "วันเกิดพ่อ", whole(december), december, yearly);
    repeats("Dad’s birthday Dec 5 of every year", "Dad’s birthday", whole(december), december, yearly);
}

#[test]
fn a_day_of_every_month_ore_cannot_read_leaves_how_often_in_the_title() {
    for words in [
        "Report on the last day of every month",
        "Book club first Monday of every month",
        "สรุปยอดวันสุดท้ายของทุกเดือน",
        "ประชุมจันทร์แรกของทุกเดือน",
    ] {
        reads(words, words, When::Unsaid);
    }
}

#[test]
fn what_repeats_ends_when_it_is_said_to() {
    let monday = date(2026, 12, 14);
    let whole = |day| days(day, crate::time::add_days(day, 1));
    let until_new_year = "Weekly on Monday, until 31 December 2026";
    repeats("Standup every Monday until Dec 31", "Standup", whole(monday), monday, until_new_year);
    repeats("ประชุม ทุกวันจันทร์ จนถึง 31 ธ.ค.", "ประชุม", whole(monday), monday, until_new_year);
    let at_nine = When::From(at(monday, 9, 0));
    repeats("Standup every Monday at 9 until Dec 31", "Standup", at_nine, monday, until_new_year);
    let first = date(2026, 12, 21);
    let words = "Standup every Monday from Dec 21 to Jan 25";
    repeats(words, "Standup", whole(first), first, "Weekly on Monday, until 25 January 2027");
    // Days closer together than that are how long it is.
    let eve = date(2026, 12, 24);
    let retreat = days(eve, date(2026, 12, 27));
    repeats("Retreat every year Dec 24-26", "Retreat", retreat, eve, "Annually on 24 December");
}

#[test]
fn what_repeats_is_made_so() {
    let store = store();
    let draft = read("Standup every Monday at 9").draft(&store, now(), &zone(), &mut || 7).unwrap();
    assert_eq!(draft.event().title, "Standup");
    assert!(draft.event().is_recurring());
}

#[test]
fn any_words_at_all_can_be_read() {
    let parts = [
        "every ",
        "ทุก",
        "วัน",
        "จันทร์",
        "ที่ ",
        "15",
        "-",
        "17 ",
        "ธ.ค.",
        "dec ",
        " to ",
        "9",
        ":",
        "30",
        "pm",
        "(",
        ")",
        "บ่าย",
        "โมง",
        "ครึ่ง",
        "ชั่วโมง",
        "at ",
        "for ",
        "in ",
        "เที่ยง",
        "คืน",
        "นี้",
        "2569",
        "ก่อน",
        "the ",
        "last ",
        "monday",
        ",",
        " ",
        "🎉",
        "é",
        "İ",
        "\u{200b}",
        "์",
        "๙",
        "@",
        "9999",
        "half an hour",
        "until ",
        "/12",
        "/2569",
        "ๆ",
        "จนถึง",
        "dinner ",
        "th ",
    ];
    let mut seed = 7_u64;
    for _ in 0..4000 {
        let mut words = String::new();
        for _ in 0..8 {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            words.push_str(parts[(seed >> 33) as usize % parts.len()]);
        }
        let read = read(&words);
        if let When::Between(start, end) = read.when {
            assert!(start <= end, "{words}");
        }
        assert_eq!(read.title, read.title.trim(), "{words}");
    }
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
    let friday = date(2026, 12, 18);
    reads("Standup 11-11:30", "Standup", When::Between(at(today, 11, 0), at(today, 11, 30)));
    reads("Standup Friday 9-10", "Standup", When::Between(at(friday, 9, 0), at(friday, 10, 0)));
    reads("Swim between 3 and 4", "Swim", When::Between(at(today, 15, 0), at(today, 16, 0)));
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
    reads("ประชุม 9 โมง 30 นาที", "ประชุม", When::From(at(tomorrow, 9, 30)));
    reads("ประชุม พรุ่งนี้ 10.30", "ประชุม", When::From(at(tomorrow, 10, 30)));
    reads("นวดหลัง 5 โมงเย็น", "นวดหลัง", When::From(at(today, 17, 0)));
    reads("โทรหาแม่หลังเที่ยง", "โทรหาแม่", When::From(at(today, 12, 0)));
    reads("เครื่องถึง 5 โมงเย็น", "เครื่องถึง", When::From(at(today, 17, 0)));
    reads("นัดหมอ เที่ยงวันศุกร์", "นัดหมอ", When::From(at(date(2026, 12, 18), 12, 0)));
    reads("นัดหมอ วันพรุ่งนี้ สิบเอ็ดโมง", "นัดหมอ", When::From(at(tomorrow, 11, 0)));
    reads("ประชุม 14 นาฬิกา", "ประชุม", When::From(at(today, 14, 0)));
}

#[test]
fn thai_spans_and_lengths() {
    let today = date(2026, 12, 12);
    reads("อบรม บ่าย 1 ถึง บ่าย 4", "อบรม", When::Between(at(today, 13, 0), at(today, 16, 0)));
    reads("ประชุม บ่าย 2 ถึง 4 โมงเย็น", "ประชุม", When::Between(at(today, 14, 0), at(today, 16, 0)));
    reads("ประชุม 2-4 โมงเย็น", "ประชุม", When::Between(at(today, 14, 0), at(today, 16, 0)));
    reads("สัมมนา 13:00-15:30", "สัมมนา", When::Between(at(today, 13, 0), at(today, 15, 30)));
    reads("ประชุม 14.30-16.00 น.", "ประชุม", When::Between(at(today, 14, 30), at(today, 16, 0)));
    reads("ประชุม วันนี้ 14.30-16.00", "ประชุม", When::Between(at(today, 14, 30), at(today, 16, 0)));
    reads("คอนเสิร์ต 2-4 ทุ่ม", "คอนเสิร์ต", When::Between(at(today, 20, 0), at(today, 22, 0)));
    reads("ซ้อมดนตรี บ่าย 3 นาน 2 ชั่วโมง", "ซ้อมดนตรี", When::Between(at(today, 15, 0), at(today, 17, 0)));
    reads("คุยงาน บ่าย 2 ครึ่งชั่วโมง", "คุยงาน", When::Between(at(today, 14, 0), at(today, 14, 30)));
    reads("ยิม 5 โมงเย็น ชั่วโมงครึ่ง", "ยิม", When::Between(at(today, 17, 0), at(today, 18, 30)));
}

#[test]
fn thai_words_that_hold_a_part_of_the_day_or_a_day_stay_whole() {
    let tomorrow = date(2026, 12, 13);
    let all_tomorrow = days(tomorrow, date(2026, 12, 14));
    reads("อาหารเช้าพรุ่งนี้ 8 โมง", "อาหารเช้า", When::From(at(tomorrow, 8, 0)));
    reads("อาหารกลางวันพรุ่งนี้", "อาหารกลางวัน", all_tomorrow);
    reads("ลาครึ่งวันพรุ่งนี้", "ลาครึ่งวัน", all_tomorrow);
    reads("นัดตะวันพรุ่งนี้ 10 โมง", "นัดตะวัน", When::From(at(tomorrow, 10, 0)));
    reads("ซ่อมตู้เย็นพรุ่งนี้", "ซ่อมตู้เย็น", all_tomorrow);
    reads("เอาหนังสือไปคืนพรุ่งนี้", "เอาหนังสือไปคืน", all_tomorrow);
    reads("ส่งของคืนวันศุกร์", "ส่งของคืน", days(date(2026, 12, 18), date(2026, 12, 19)));
}

#[test]
fn thai_words_that_end_in_this_evening_say_so() {
    let this_evening = When::From(at(date(2026, 12, 12), 19, 0));
    reads("กินข้าวเย็นนี้", "กินข้าว", this_evening);
    reads("รดน้ำเย็นนี้", "รดน้ำ", this_evening);
    reads("เจอกันที่ร้าน ไปคืนนี้", "เจอกันที่ร้าน ไป", this_evening);
    reads("ปาร์ตี้คืนวันศุกร์", "ปาร์ตี้", When::From(at(date(2026, 12, 18), 19, 0)));
}

#[test]
fn a_thai_lunch_keeps_its_name_and_is_at_noon_unless_said_otherwise() {
    let tomorrow = date(2026, 12, 13);
    reads("กินข้าวเที่ยงกับพี่ต้น พรุ่งนี้", "กินข้าวเที่ยงกับพี่ต้น", When::From(at(tomorrow, 12, 0)));
    reads("มื้อเที่ยงพรุ่งนี้ 11 โมงครึ่ง", "มื้อเที่ยง", When::From(at(tomorrow, 11, 30)));
    let an_hour = When::Between(at(tomorrow, 12, 0), at(tomorrow, 13, 0));
    reads("อาหารเที่ยงพรุ่งนี้ 1 ชั่วโมง", "อาหารเที่ยง", an_hour);
    reads("กินข้าวเที่ยงคืนนี้", "กินข้าว", When::From(at(tomorrow, 0, 0)));
    reads("เลี้ยงข้าวเที่ยง 15-17 ธ.ค.", "เลี้ยงข้าวเที่ยง", days(date(2026, 12, 15), date(2026, 12, 18)));
}

#[test]
fn thai_minutes_past_an_hour_need_no_word_after_them() {
    let (today, tomorrow) = (date(2026, 12, 12), date(2026, 12, 13));
    reads("ประชุมบ่าย 2 โมง 45", "ประชุม", When::From(at(today, 14, 45)));
    reads("ประชุม 10 โมง 45 กับบอส", "ประชุม กับบอส", When::From(at(today, 10, 45)));
    reads("ประชุม 10 โมง 15 พรุ่งนี้", "ประชุม", When::From(at(tomorrow, 10, 15)));
    let morning = When::Between(at(tomorrow, 10, 15), at(tomorrow, 11, 30));
    reads("ประชุม 10 โมง 15 ถึง 11 โมงครึ่ง", "ประชุม", morning);
    reads("เลี้ยงทีม 10 โมง 15 คน", "เลี้ยงทีม 15 คน", When::From(at(tomorrow, 10, 0)));
    let run = When::Between(at(date(2026, 12, 15), 9, 0), at(date(2026, 12, 18), 0, 0));
    reads("ค่าย 9 โมง 15-17 ธ.ค.", "ค่าย", run);
}

#[test]
fn seven_in_the_evening_as_thai_is_spoken() {
    let seven = When::From(at(date(2026, 12, 12), 19, 0));
    reads("กินข้าวทุ่มนึง", "กินข้าว", seven);
    reads("กินข้าวทุ่มหนึ่ง", "กินข้าว", seven);
    reads("ใส่บาตรหนึ่งทุ่ม", "ใส่บาตร", seven);
}

#[test]
fn a_thai_date_as_letters_write_it_keeps_its_short_year() {
    let day = date(2028, 1, 19);
    let afternoon = When::Between(at(day, 13, 30), at(day, 15, 0));
    reads("ประชุมวันพุธที่ 19 ม.ค. 71 เวลา 13.30-15.00 น.", "ประชุม", afternoon);
    reads("ประชุม 19 ม.ค. 71 เวลา 13.30-15.00", "ประชุม", afternoon);
    reads("อบรม 19 ม.ค. 71 - 21 ม.ค. 71", "อบรม", days(day, date(2028, 1, 22)));
    reads("อบรม 19 ม.ค. 71 ถึง 21 ม.ค. 71", "อบรม", days(day, date(2028, 1, 22)));
}

#[test]
fn a_run_of_thai_weekdays_is_one_right_after_other_words() {
    let run = days(date(2026, 12, 14), date(2026, 12, 17));
    reads("ประชุมจันทร์-พุธ", "ประชุม", run);
    reads("ประชุมจันทร์ถึงพุธ", "ประชุม", run);
}
