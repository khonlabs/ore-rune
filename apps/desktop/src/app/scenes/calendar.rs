//! The calendar's scenes: the half in each of its views on the demo account's calendars, as read
//! from its calendar service, and what opens over it.

use ore_calendar::change::EventChanges;
use ore_calendar::intent::Scope;
use ore_calendar::request::Outcome;
use ore_calendar::{CalendarIntent, EventId};
use ore_feature_calendar::Kind as CalendarView;
use ore_sync::calendar::{self as calendar_sync};
use ore_ui::format;

use super::super::sync::demo;
use super::super::{App, Half};

/// The week of the demo account's own event `event`, its details open.
pub(super) fn scene_details(s: &mut App, event: &str) {
    scene_details_in(s, CalendarView::Week, event);
}

/// As [`scene_details`], in `view`.
pub(super) fn scene_details_in(s: &mut App, view: CalendarView, event: &str) {
    scene_calendar(s, view);
    let owner = demo::account();
    let Some(own) = s.calendars.calendar_named(owner.id, &owner.email) else { return };
    let id = EventId { calendar: own.id, event: event.to_owned(), instance: None };
    let Some(occurrence) = s.calendars.occurrence(&id) else { return };
    let zone = format::zone();
    let day = occurrence.time.window(&zone).start.to_zoned(zone).date();
    let browsing = s.calendar.half.browsing_mut();
    browsing.go_to(day);
    browsing.open(id);
}

/// The details of the demo account's design review, its new title refused by its service.
pub(super) fn scene_refused(s: &mut App) {
    scene_details(s, "review");
    let Some(review) = s.calendar.half.browsing().picked().cloned() else { return };
    let title = Some("Design review: Calendar and alerts".to_owned());
    let changes = EventChanges { title, ..EventChanges::default() };
    s.change_calendars(CalendarIntent::Update {
        occurrence: review,
        seen: None,
        scope: Scope::ThisEvent,
        changes,
        notify: false,
    });
    let now = format::now();
    s.calendars.end_hold(now);
    for call in s.calendars.claim(demo::ACCOUNT, now) {
        let why = "You need permission to change this event.".to_owned();
        s.calendars.answer(&call, Outcome::Refused(why), now);
    }
}

/// The week, the settings of the holidays the demo account follows open over it; with `removing`,
/// whether to take them off its list asked.
pub(super) fn scene_calendar_settings(s: &mut App, removing: bool) {
    scene_calendar(s, CalendarView::Week);
    let Some(holidays) =
        s.calendars.calendars().into_iter().find(|calendar| calendar.summary == "Holidays in Thailand")
    else {
        return;
    };
    ore_feature_calendar::calendar_settings(s, holidays.id);
    if removing {
        ore_feature_calendar::ask_to_remove_calendar(s);
    }
}

/// The week, Add Calendar open over it with `id` typed in it; `asked` for of the demo account's
/// calendar service, kept in step from now.
pub(super) fn scene_add_calendar(s: &mut App, id: &str, asked: bool) {
    scene_calendar(s, CalendarView::Week);
    scene_follow_calendars(s);
    if !ore_feature_calendar::add_calendar(s) {
        return;
    }
    ore_feature_calendar::type_calendar_id(s, id);
    if asked {
        ore_feature_calendar::add_typed_calendar(s);
    }
}

/// Keeps the accounts' calendars in step from now, for a scene that asks their calendar services
/// something, which the settled snap shows answered.
pub(super) fn scene_follow_calendars(s: &mut App) {
    for problem in s.syncs.follow_calendars_now(&s.store, &mut s.calendars, format::now()) {
        s.tell(problem);
    }
}

/// The calendar half in `view` on today, the demo account added and its calendars read from its
/// calendar service.
pub(super) fn scene_calendar(s: &mut App, view: CalendarView) {
    s.add_demo_account();
    scene_read_calendars(s);
    s.show_half(Half::Calendar);
    s.calendar.half.browsing_mut().show(view);
}

/// Deleting this week's 1:1 with Ploy, one of a series: which of its events goes is asked first.
pub(super) fn scene_delete_series(s: &mut App) {
    scene_calendar(s, CalendarView::Week);
    let zone = format::zone();
    let week = s.calendar.half.browsing().page().window(&zone);
    let one_on_one = s.calendars.occurrences(week, &zone).into_iter().find(|o| o.event.title == "1:1 with Ploy");
    let Some(one_on_one) = one_on_one else { return };
    s.calendar.half.browsing_mut().pick(Some(one_on_one.id()));
    ore_feature_calendar::ask_to_delete(s);
}

/// Search Options over the week, holding the search for Ploy in December.
pub(super) fn scene_search_options(s: &mut App) {
    scene_calendar(s, CalendarView::Week);
    s.calendar.half.search_for("ploy after:2026-12-01 before:2027-01-01");
    s.calendar.half.open_search_options();
}

/// The demo account's calendars, read from its calendar service.
pub(super) fn scene_read_calendars(s: &mut App) {
    let now = format::now();
    let service = demo::calendar(&demo::account());
    let mut session = service.session();
    let mut syncing = calendar_sync::Syncing::new(demo::ACCOUNT, now);
    let mut job = syncing.wake(&mut s.calendars, now);
    while let Some(next) = job {
        job = syncing.finished(&mut s.calendars, calendar_sync::run(&mut session, next), now).job;
    }
}
