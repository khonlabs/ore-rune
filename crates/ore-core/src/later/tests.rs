use jiff::civil::date;

use super::*;

fn bangkok() -> TimeZone {
    TimeZone::get("Asia/Bangkok").unwrap()
}

/// `day` at `hour`:`minute` in Bangkok.
fn local(day: Date, hour: i8, minute: i8) -> Timestamp {
    day.at(hour, minute, 0, 0).to_zoned(bangkok()).unwrap().timestamp()
}

#[test]
fn tomorrow_is_counted_on_the_calendar_where_the_person_is() {
    // Wednesday 16 December 2026, late in the evening.
    let now = local(date(2026, 12, 16), 23, 30);
    let zone = bangkok();
    assert_eq!(SendLater::TomorrowMorning.at(now, &zone), local(date(2026, 12, 17), 8, 0));
    assert_eq!(SendLater::TomorrowAfternoon.at(now, &zone), local(date(2026, 12, 17), 13, 0));
    assert_eq!(SendLater::MondayMorning.at(now, &zone), local(date(2026, 12, 21), 8, 0));
}

#[test]
fn monday_morning_is_offered_unless_tomorrow_is_monday() {
    let zone = bangkok();
    let wednesday = local(date(2026, 12, 16), 10, 0);
    let offered: Vec<SendLater> = SendLater::offered(wednesday, &zone).into_iter().map(|(later, _)| later).collect();
    assert_eq!(offered, SendLater::ALL);

    let sunday = local(date(2026, 12, 20), 10, 0);
    let offered: Vec<SendLater> = SendLater::offered(sunday, &zone).into_iter().map(|(later, _)| later).collect();
    assert_eq!(offered, [SendLater::TomorrowMorning, SendLater::TomorrowAfternoon], "the same as tomorrow morning");

    let monday = local(date(2026, 12, 21), 7, 0);
    assert_eq!(SendLater::MondayMorning.at(monday, &zone), local(date(2026, 12, 28), 8, 0), "the next one");
}

#[test]
fn the_morning_the_clocks_change_is_still_eight_oclock() {
    // New York's clocks go from 02:00 to 03:00 on Sunday 8 March 2026, overnight.
    let zone = TimeZone::get("America/New_York").unwrap();
    let now = date(2026, 3, 7).at(20, 0, 0, 0).to_zoned(zone.clone()).unwrap().timestamp();
    let at = SendLater::TomorrowMorning.at(now, &zone).to_zoned(zone);
    assert_eq!((at.date(), at.hour(), at.minute()), (date(2026, 3, 8), 8, 0));
}
