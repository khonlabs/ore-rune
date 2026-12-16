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

fn snoozes(now: Timestamp) -> Vec<(Snooze, Timestamp)> {
    Snooze::offered(now, &bangkok())
}

#[test]
fn snoozing_offers_later_today_tomorrow_this_weekend_and_next_week() {
    // Wednesday 16 December 2026, ten in the morning.
    let offered = snoozes(local(date(2026, 12, 16), 10, 0));
    let expected = [
        (Snooze::LaterToday, local(date(2026, 12, 16), 18, 0)),
        (Snooze::Tomorrow, local(date(2026, 12, 17), 8, 0)),
        (Snooze::ThisWeekend, local(date(2026, 12, 19), 8, 0)),
        (Snooze::NextWeek, local(date(2026, 12, 21), 8, 0)),
    ];
    assert_eq!(offered, expected);
}

#[test]
fn snoozing_leaves_out_what_is_too_close_or_already_here() {
    let evening: Vec<Snooze> = snoozes(local(date(2026, 12, 16), 17, 30)).into_iter().map(|(s, _)| s).collect();
    assert_eq!(evening, [Snooze::Tomorrow, Snooze::ThisWeekend, Snooze::NextWeek], "later today is too close");

    let friday: Vec<Snooze> = snoozes(local(date(2026, 12, 18), 19, 0)).into_iter().map(|(s, _)| s).collect();
    assert_eq!(friday, [Snooze::Tomorrow, Snooze::NextWeek], "this weekend is tomorrow");

    let saturday: Vec<Snooze> = snoozes(local(date(2026, 12, 19), 9, 0)).into_iter().map(|(s, _)| s).collect();
    assert_eq!(saturday, [Snooze::LaterToday, Snooze::Tomorrow, Snooze::NextWeek], "the weekend is here");
}

#[test]
fn a_time_that_has_come_is_none_to_put_mail_off_to() {
    let zone = bangkok();
    let wednesday = |hour, minute| local(date(2026, 12, 16), hour, minute);
    assert_eq!(Snooze::LaterToday.at(wednesday(17, 0), &zone), Some(wednesday(18, 0)));
    assert_eq!(Snooze::LaterToday.at(wednesday(18, 52), &zone), None);
    assert_eq!(Snooze::ThisWeekend.at(local(date(2026, 12, 19), 9, 0), &zone), None, "it is here");
    // Offered once as tomorrow, on a Friday, it is a time still.
    let friday = local(date(2026, 12, 18), 19, 0);
    assert_eq!(Snooze::ThisWeekend.at(friday, &zone), Snooze::Tomorrow.at(friday, &zone));
}
