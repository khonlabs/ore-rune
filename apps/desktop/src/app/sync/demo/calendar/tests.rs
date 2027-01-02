//! The demo's calendars, as a week around a Wednesday in Bangkok shows them.

use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_calendar::event::Kind;
use ore_calendar::occurrence::{Occurrence, occurrences};
use ore_calendar::{Response, Window};

use super::events::around;
use super::{HOLIDAYS, LUNCH_CLUB, MIKA_CALENDAR, PLOY_CALENDAR, TEAM, calendars, shared};
use crate::app::sync::demo::account;

/// 10:00 on Wednesday 9 December 2026 in Bangkok.
const NOW: &str = "2026-12-09T03:00:00Z";

fn bangkok() -> TimeZone {
    TimeZone::get("Asia/Bangkok").unwrap()
}

/// What happens from Monday 7 December to the Monday after, each with the calendar it is on.
fn week() -> Vec<(String, Occurrence)> {
    let zone = bangkok();
    let held = around(&account(), NOW.parse::<Timestamp>().unwrap(), &zone);
    let window = Window::days(date(2026, 12, 7), date(2026, 12, 13), &zone);
    let rows: Vec<_> = held.iter().map(|(_, event)| Arc::new(event.clone())).collect();
    occurrences(&rows, window, &zone, |_| Some(zone.clone()))
        .into_iter()
        .map(|occurrence| {
            let (calendar, _) = held.iter().find(|(_, event)| *event == *occurrence.event).unwrap();
            (calendar.clone(), occurrence)
        })
        .collect()
}

/// The day and time `occurrence` starts in Bangkok, as `Wed 10:00`.
fn when(occurrence: &Occurrence) -> String {
    let window = occurrence.time.window(&bangkok());
    bangkok().to_datetime(window.start).strftime("%a %H:%M").to_string()
}

fn titled<'w>(week: &'w [(String, Occurrence)], title: &str) -> Vec<&'w (String, Occurrence)> {
    week.iter().filter(|(_, occurrence)| occurrence.event.title == title).collect()
}

#[test]
fn the_standup_comes_each_weekday_moved_once_and_off_for_the_offsite() {
    let week = week();
    let standups: Vec<String> = week
        .iter()
        .filter(|(_, occurrence)| occurrence.event.title.starts_with("Daily standup"))
        .map(|(calendar, occurrence)| format!("{} {calendar} {}", when(occurrence), occurrence.event.title))
        .collect();
    assert_eq!(
        standups,
        [
            format!("Mon 09:30 {TEAM} Daily standup"),
            format!("Tue 09:30 {TEAM} Daily standup"),
            format!("Wed 10:00 {TEAM} Daily standup (later today)"),
            format!("Thu 09:30 {TEAM} Daily standup"),
        ]
    );
}

#[test]
fn invitations_are_answered_each_way_and_one_waits() {
    let week = week();
    let answer = |title: &str| titled(&week, title)[0].1.event.my_response();
    assert_eq!(answer("Quarterly planning"), Some(Response::NeedsAction));
    assert_eq!(answer("Coffee with Ploy"), Some(Response::Tentative));
    assert_eq!(answer("Vendor demo"), Some(Response::Declined));
    let (_, review) = titled(&week, "Design review: Calendar")[0];
    assert!(review.event.is_organizer());
    let answers: Vec<Response> = review.event.guests().map(|guest| guest.response).collect();
    assert_eq!(answers, [Response::Accepted, Response::Tentative, Response::NeedsAction]);
    assert!(review.event.conference.is_some(), "with a call");
}

#[test]
fn the_review_overlaps_two_meetings_on_two_calendars() {
    let week = week();
    let at_review: Vec<(&str, String)> = week
        .iter()
        .filter(|(_, occurrence)| when(occurrence).starts_with("Tue 14"))
        .map(|(calendar, occurrence)| (occurrence.event.title.as_str(), calendar.clone()))
        .collect();
    let own = account().email;
    assert_eq!(
        at_review,
        [("Design review: Calendar", own.clone()), ("Hiring sync", own), ("Release check", TEAM.to_owned())]
    );
}

#[test]
fn the_kinds_google_calendar_has_are_all_there() {
    let week = week();
    let kinds: Vec<&str> = week.iter().map(|(_, occurrence)| occurrence.event.kind.name()).collect();
    for kind in ["focusTime", "workingLocation", "birthday"] {
        assert!(kinds.contains(&kind), "{kind} this week: {kinds:?}");
    }
    let places = week.iter().filter(|(_, occurrence)| matches!(occurrence.event.kind, Kind::WorkingLocation(_)));
    assert_eq!(places.count(), 5, "where it works each weekday");
    let (_, birthday) = titled(&week, "Ploy’s birthday")[0];
    assert_eq!(birthday.time.window(&bangkok()).start, date(2026, 12, 11).to_zoned(bangkok()).unwrap().timestamp());
    let all = around(&account(), NOW.parse().unwrap(), &bangkok());
    let away = all.iter().find(|(_, event)| matches!(event.kind, Kind::OutOfOffice(_))).unwrap();
    assert_eq!(away.1.time.window(&bangkok()).start, date(2026, 12, 15).to_zoned(bangkok()).unwrap().timestamp());
}

#[test]
fn the_offsite_and_holidays_take_whole_days() {
    let week = week();
    let (_, offsite) = titled(&week, "Company offsite")[0];
    assert!(offsite.time.is_all_day());
    assert_eq!(offsite.time.window(&bangkok()).duration().as_hours(), 72);
    let holidays: Vec<&str> =
        week.iter().filter(|(calendar, _)| calendar == HOLIDAYS).map(|(_, o)| o.event.title.as_str()).collect();
    assert_eq!(holidays, ["Constitution Day"]);
    let held = around(&account(), NOW.parse().unwrap(), &bangkok());
    let songkran = held.iter().find(|(_, event)| &*event.remote == "holiday-20270413").unwrap();
    assert_eq!(songkran.1.time.window(&bangkok()).duration().as_hours(), 72, "three days");
}

#[test]
fn every_event_is_on_one_of_the_accounts_calendars_or_one_shared_with_it() {
    let owner = account();
    let listed: Vec<String> =
        calendars(&owner).into_iter().chain(shared(&owner)).map(|calendar| calendar.remote).collect();
    let held = around(&owner, NOW.parse().unwrap(), &bangkok());
    assert!(held.iter().all(|(calendar, _)| listed.contains(calendar)));
    for calendar in [TEAM, owner.email.as_str(), PLOY_CALENDAR, MIKA_CALENDAR, LUNCH_CLUB] {
        assert!(held.iter().any(|(on, _)| on == calendar), "{calendar} has events");
    }
}

#[test]
fn the_lunch_club_eats_on_wednesday_and_the_colleagues_are_out_on_the_day_of_the_review() {
    let week = week();
    let lunches: Vec<String> =
        titled(&week, "Lunch club").iter().map(|(calendar, lunch)| format!("{} {calendar}", when(lunch))).collect();
    assert_eq!(lunches, [format!("Wed 12:00 {LUNCH_CLUB}")]);
    let theirs: Vec<String> = week
        .iter()
        .filter(|(calendar, _)| calendar == PLOY_CALENDAR || calendar == MIKA_CALENDAR)
        .filter(|(_, occurrence)| when(occurrence).starts_with("Tue"))
        .map(|(calendar, occurrence)| format!("{} {calendar} {}", when(occurrence), occurrence.event.title))
        .collect();
    assert_eq!(
        theirs,
        [
            format!("Tue 08:30 {PLOY_CALENDAR} Dentist"),
            format!("Tue 10:30 {MIKA_CALENDAR} Customer visit"),
            format!("Tue 16:00 {MIKA_CALENDAR} Meetup talk"),
        ]
    );
}
