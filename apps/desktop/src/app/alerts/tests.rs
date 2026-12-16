//! Alerts before events: the follower driven at the moments a test picks, and what a click on an
//! alert does in the window.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ore_calendar::event::{Conference, EntryKind, EntryPoint, Reminder};
use ore_calendar::store::{CalendarList, EventPage};
use ore_calendar::{Calendar, CalendarId, CalendarStore, Event, EventId, EventTime};
use ore_core::AccountId;
use rune::Runtime;
use rune_notify::Notification;

use super::{AHEAD, Alerts, Followed, SNOOZE};
use crate::app::notify::{Asked, MemoryNotifier};
use crate::app::{App, Half};
use crate::testing::{demo, settle, window};

/// The demo's personal account, whose calendars these are: calendars leave with their account.
const ACCOUNT: AccountId = ore_core::fixture::PERSONAL;
const WORK: CalendarId = CalendarId(1);

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn work(shown: bool) -> Calendar {
    Calendar {
        selected: shown,
        default_reminders: vec![Reminder::popup(10)],
        ..Calendar::new(CalendarId(0), ACCOUNT, "work", "Work")
    }
}

fn meeting(remote: &str, start: &str) -> Event {
    let start = at(start);
    let time = EventTime::timed(start, start + SignedDuration::from_mins(30), None);
    Event { title: remote.to_owned(), ..Event::new(WORK, remote, time) }
}

fn id(remote: &str) -> EventId {
    EventId { calendar: WORK, event: remote.to_owned(), instance: None }
}

fn list(calendars: &mut CalendarStore, shown: bool) {
    let list = CalendarList { calendars: vec![work(shown)], removed: Vec::new(), complete: true, token: None };
    calendars.apply_calendar_list(ACCOUNT, list);
}

fn put(calendars: &mut CalendarStore, events: Vec<Event>, removed: Vec<EventId>) {
    calendars.apply_events(EventPage { calendar: WORK, events, removed, listing: None });
}

/// The calendar `work`, shown, with `events` on it.
fn calendars(events: Vec<Event>) -> CalendarStore {
    let mut calendars = CalendarStore::new();
    list(&mut calendars, true);
    put(&mut calendars, events, Vec::new());
    calendars
}

/// What the alerts come to at `now`, on.
fn follow(alerts: &mut Alerts, calendars: &CalendarStore, now: &str) -> Followed {
    alerts.follow(calendars, true, at(now), &TimeZone::UTC)
}

/// The alert of the meeting `remote`, saying `when` it is and how soon.
fn told(remote: &str, when: &str) -> Notification {
    Notification::new(format!("event.1.-.{remote}"), remote).body(when).sound(true).action("snooze", "Snooze 5 Minutes")
}

#[test]
fn a_reminder_alerts_once_as_the_clock_passes_it_and_the_next_look_is_due_then() {
    let calendars = calendars(vec![meeting("Stand-up", "2026-12-07T10:00:00Z")]);
    let mut alerts = Alerts::default();

    let first = follow(&mut alerts, &calendars, "2026-12-07T09:30:00Z");
    assert_eq!(first.post, [], "nothing has gone off since the alerts began");
    assert_eq!(first.next, Some(at("2026-12-07T09:50:00Z")), "when the stand-up's reminder goes off");

    let due = follow(&mut alerts, &calendars, "2026-12-07T09:50:01Z");
    assert_eq!(due.post, [told("Stand-up", "10:00 – 10:30 · In 10 minutes")]);
    assert_eq!(due.next, Some(at("2026-12-07T10:50:01Z")), "nothing else goes off: looked at again in an hour");

    let again = follow(&mut alerts, &calendars, "2026-12-07T09:51:00Z");
    assert_eq!(again.post, [], "told once");
    assert_eq!(again.next, due.next, "not looked at again before it is due");
}

#[test]
fn what_went_off_before_the_alerts_began_is_never_told() {
    let calendars = calendars(vec![meeting("Stand-up", "2026-12-07T10:00:00Z")]);
    let mut alerts = Alerts::default();
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T09:55:00Z").post, []);
}

#[test]
fn an_event_added_since_the_last_look_is_looked_at_at_once() {
    let mut calendars = calendars(Vec::new());
    let mut alerts = Alerts::default();
    let empty = follow(&mut alerts, &calendars, "2026-12-07T09:00:00Z");
    assert_eq!(empty.next, Some(at("2026-12-07T09:00:00Z") + AHEAD));

    put(&mut calendars, vec![meeting("Review", "2026-12-07T09:20:00Z")], Vec::new());
    let added = follow(&mut alerts, &calendars, "2026-12-07T09:01:00Z");
    assert_eq!(added.post, []);
    assert_eq!(added.next, Some(at("2026-12-07T09:10:00Z")), "the calendars changed: looked at again");
    let due = follow(&mut alerts, &calendars, "2026-12-07T09:10:01Z");
    assert_eq!(due.post, [told("Review", "09:20 – 09:50 · In 10 minutes")]);
}

#[test]
fn a_snoozed_alert_shows_again_saying_how_soon_its_event_starts_then() {
    let calendars = calendars(vec![meeting("Stand-up", "2026-12-07T10:00:00Z")]);
    let mut alerts = Alerts::default();
    follow(&mut alerts, &calendars, "2026-12-07T09:30:00Z");
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T09:50:01Z").post.len(), 1);

    alerts.snooze(id("Stand-up"), at("2026-12-07T09:51:00Z"));
    let waiting = follow(&mut alerts, &calendars, "2026-12-07T09:51:00Z");
    assert_eq!(waiting.post, []);
    assert_eq!(waiting.next, Some(at("2026-12-07T09:51:00Z") + SNOOZE), "wakes for the alert put off");
    let shown = follow(&mut alerts, &calendars, "2026-12-07T09:56:00Z");
    assert_eq!(shown.post, [told("Stand-up", "10:00 – 10:30 · In 4 minutes")]);

    alerts.snooze(id("Stand-up"), at("2026-12-07T10:30:00Z"));
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T10:35:00Z").post, [], "over by then");
}

#[test]
fn an_alert_put_off_isnt_shown_again_for_an_event_deleted_or_declined_meanwhile() {
    let mut calendars = calendars(vec![meeting("Stand-up", "2026-12-07T10:00:00Z")]);
    let mut alerts = Alerts::default();
    follow(&mut alerts, &calendars, "2026-12-07T09:30:00Z");
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T09:50:01Z").post.len(), 1);
    alerts.snooze(id("Stand-up"), at("2026-12-07T09:51:00Z"));
    put(&mut calendars, Vec::new(), vec![id("Stand-up")]);
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T09:56:00Z").post, []);
}

#[test]
fn an_alert_showing_is_taken_back_once_its_event_goes_or_moves_before_it_starts() {
    let early = Event {
        reminders: ore_calendar::event::Reminders::Own(vec![Reminder::popup(60)]),
        ..meeting("Planning", "2026-12-07T11:00:00Z")
    };
    let mut calendars = calendars(vec![meeting("Stand-up", "2026-12-07T10:00:00Z"), early]);
    let mut alerts = Alerts::default();
    follow(&mut alerts, &calendars, "2026-12-07T09:30:00Z");
    let due = follow(&mut alerts, &calendars, "2026-12-07T10:00:30Z");
    let expected =
        [told("Stand-up", "10:00 – 10:30 · Started 1 minute ago"), told("Planning", "11:00 – 11:30 · In 1 hour")];
    assert_eq!(due.post, expected, "soonest gone off first, each saying how soon as of now");

    put(&mut calendars, vec![meeting("Planning", "2026-12-07T15:00:00Z")], vec![id("Stand-up")]);
    let followed = follow(&mut alerts, &calendars, "2026-12-07T10:01:00Z");
    assert_eq!(followed.take_back, ["event.1.-.Planning"], "moved before it starts; the stand-up had started");

    let followed = follow(&mut alerts, &calendars, "2026-12-07T10:02:00Z");
    assert_eq!(followed.take_back, Vec::<String>::new(), "taken back once");
}

#[test]
fn hiding_a_calendar_takes_back_its_alerts_and_stops_them() {
    let mut calendars = calendars(vec![meeting("Stand-up", "2026-12-07T10:00:00Z")]);
    let mut alerts = Alerts::default();
    follow(&mut alerts, &calendars, "2026-12-07T09:30:00Z");
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T09:50:01Z").post.len(), 1);
    list(&mut calendars, false);
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T09:51:00Z").take_back, ["event.1.-.Stand-up"]);
}

#[test]
fn alerts_turned_off_forget_what_was_put_off_and_start_over_when_turned_on() {
    let calendars = calendars(vec![meeting("Stand-up", "2026-12-07T10:00:00Z")]);
    let mut alerts = Alerts::default();
    follow(&mut alerts, &calendars, "2026-12-07T09:30:00Z");
    alerts.snooze(id("Stand-up"), at("2026-12-07T09:40:00Z"));
    assert_eq!(alerts.follow(&calendars, false, at("2026-12-07T09:41:00Z"), &TimeZone::UTC), Followed::default());
    let back = follow(&mut alerts, &calendars, "2026-12-07T09:55:00Z");
    assert_eq!(back.post, [], "neither the snoozed alert nor the reminder that went off while off");
}

/// The demo, alerting through notifications in memory the person lets Ore post, an event on its
/// calendars with a video call.
fn alerting() -> (Runtime<App>, Receiver<()>, MemoryNotifier, EventId) {
    let notifier = MemoryNotifier::allowing(rune_notify::Permission::Allowed);
    let mut app = demo().notifying_with(Arc::new(notifier.clone()));
    list(&mut app.calendars, true);
    let video =
        EntryPoint { kind: EntryKind::Video, uri: "https://meet.example.com/abc".to_owned(), label: None, code: None };
    let call = Event {
        conference: Some(Conference { entry_points: vec![video], ..Conference::default() }),
        ..meeting("Stand-up", "2026-12-09T10:00:00Z")
    };
    put(&mut app.calendars, vec![call], Vec::new());
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken, notifier, id("Stand-up"))
}

fn click(rt: &mut Runtime<App>, woken: &Receiver<()>, notifier: &MemoryNotifier, id: &EventId, action: Option<&str>) {
    notifier.click(&super::content::name(id), action);
    settle(rt, woken);
}

#[test]
fn clicking_an_alert_brings_ore_forward_on_its_event_with_its_details_open() {
    let (mut rt, woken, notifier, standup) = alerting();
    rt.update(|app, _| app.settings.open());
    click(&mut rt, &woken, &notifier, &standup, None);
    assert_eq!(rt.state.half(), Half::Calendar);
    assert!(!rt.state.settings.is_open(), "not behind Settings");
    let browsing = rt.state.calendar.half.browsing();
    assert_eq!(browsing.details(), Some(&standup), "picked, its details open");
    assert!(browsing.page().contains(jiff::civil::date(2026, 12, 9)), "on its day");
    assert!(notifier.take_asked_once(|asked| asked.contains(&Asked::BringToFront)).contains(&Asked::BringToFront));
}

#[test]
fn clicking_an_alert_ends_a_search_under_way_in_the_calendar() {
    let (mut rt, woken, notifier, standup) = alerting();
    rt.update(|app, _| {
        app.show_half(Half::Calendar);
        app.calendar.half.search_for("nothing like it");
    });
    settle(&mut rt, &woken);
    click(&mut rt, &woken, &notifier, &standup, None);
    let half = &rt.state.calendar.half;
    assert!(!half.is_searching(), "the page again, the event on it");
    assert_eq!(half.browsing().details(), Some(&standup));
}

#[test]
fn join_opens_the_events_call_and_snooze_puts_its_alert_off_ore_staying_where_it_is() {
    let (mut rt, woken, notifier, standup) = alerting();
    click(&mut rt, &woken, &notifier, &standup, Some("join"));
    assert_eq!(rt.take_url_requests(), ["https://meet.example.com/abc"]);
    assert_eq!(rt.state.half(), Half::Mail, "Ore stays where it is");

    click(&mut rt, &woken, &notifier, &standup, Some("snooze"));
    assert_eq!(rt.state.alerts.snoozed.iter().map(|snoozed| &snoozed.id).collect::<Vec<_>>(), [&standup]);
    assert_eq!(rt.state.half(), Half::Mail);
}
