//! Alerts before events: the follower driven at the moments a test picks, and what a click on an
//! alert does in the window.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ore_calendar::event::{Conference, EntryKind, EntryPoint, Reminder, Reminders};
use ore_calendar::store::{CalendarList, EventPage};
use ore_calendar::{Calendar, CalendarId, CalendarStore, Event, EventId, EventTime};
use ore_core::{Account, AccountId, Provider};
use ore_ui::format;
use rune::Runtime;
use rune::prefs::Prefs;
use rune_notify::Notification;

use super::{AHEAD, Alerts, Followed, Following, SNOOZE, Standing};
use crate::app::fake_web::FakeWeb;
use crate::app::notify::{Asked, MemoryNotifier};
use crate::app::outside::Outside;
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
    EventId { calendar: WORK, event: remote.into(), instance: None }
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

/// The person puts the alert of the meeting `remote` off at `now`.
fn snooze(alerts: &mut Alerts, calendars: &CalendarStore, remote: &str, now: &str) {
    alerts.snooze(&calendars.alerting(&id(remote), &TimeZone::UTC).unwrap(), at(now));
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
    assert_eq!(alerts.next_due(), Some(at("2026-12-07T09:50:00Z")), "when the stand-up's reminder goes off");

    let due = follow(&mut alerts, &calendars, "2026-12-07T09:50:01Z");
    assert_eq!(due.post, [told("Stand-up", "10:00 – 10:30 · In 10 minutes")]);
    assert_eq!(
        alerts.next_due(),
        Some(at("2026-12-07T10:50:01Z")),
        "nothing else goes off: looked at again in an hour"
    );

    let again = follow(&mut alerts, &calendars, "2026-12-07T09:51:00Z");
    assert_eq!(again.post, [], "told once");
    assert_eq!(alerts.next_due(), Some(at("2026-12-07T10:50:01Z")), "not looked at again before it is due");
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
    follow(&mut alerts, &calendars, "2026-12-07T09:00:00Z");
    assert_eq!(alerts.next_due(), Some(at("2026-12-07T09:00:00Z") + AHEAD));

    put(&mut calendars, vec![meeting("Review", "2026-12-07T09:20:00Z")], Vec::new());
    let added = follow(&mut alerts, &calendars, "2026-12-07T09:01:00Z");
    assert_eq!(added.post, []);
    assert_eq!(alerts.next_due(), Some(at("2026-12-07T09:10:00Z")), "the calendars changed: looked at again");
    let due = follow(&mut alerts, &calendars, "2026-12-07T09:10:01Z");
    assert_eq!(due.post, [told("Review", "09:20 – 09:50 · In 10 minutes")]);
}

#[test]
fn a_snoozed_alert_shows_again_saying_how_soon_its_event_starts_then() {
    let calendars = calendars(vec![meeting("Stand-up", "2026-12-07T10:00:00Z")]);
    let mut alerts = Alerts::default();
    follow(&mut alerts, &calendars, "2026-12-07T09:30:00Z");
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T09:50:01Z").post.len(), 1);

    snooze(&mut alerts, &calendars, "Stand-up", "2026-12-07T09:51:00Z");
    let waiting = follow(&mut alerts, &calendars, "2026-12-07T09:51:00Z");
    assert_eq!(waiting.post, []);
    assert_eq!(alerts.next_due(), Some(at("2026-12-07T09:51:00Z") + SNOOZE), "wakes for the alert put off");
    let shown = follow(&mut alerts, &calendars, "2026-12-07T09:56:00Z");
    assert_eq!(shown.post, [told("Stand-up", "10:00 – 10:30 · In 4 minutes")]);

    snooze(&mut alerts, &calendars, "Stand-up", "2026-12-07T10:30:00Z");
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T10:35:00Z").post, [], "over by then");
}

#[test]
fn an_alert_put_off_isnt_shown_again_for_an_event_deleted_or_moved_meanwhile() {
    let deleted = (Vec::new(), vec![id("Stand-up")]);
    let moved = (vec![meeting("Stand-up", "2026-12-08T10:00:00Z")], Vec::new());
    for (events, removed) in [deleted, moved] {
        let mut calendars = calendars(vec![meeting("Stand-up", "2026-12-07T10:00:00Z")]);
        let mut alerts = Alerts::default();
        follow(&mut alerts, &calendars, "2026-12-07T09:30:00Z");
        assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T09:50:01Z").post.len(), 1);
        snooze(&mut alerts, &calendars, "Stand-up", "2026-12-07T09:51:00Z");
        put(&mut calendars, events, removed);
        let after = follow(&mut alerts, &calendars, "2026-12-07T09:56:00Z");
        assert_eq!((after.post, after.take_back), (Vec::new(), Vec::new()), "one moved has its own reminder then");
    }
}

#[test]
fn an_alert_showing_is_taken_back_once_its_event_goes_or_moves_before_it_starts() {
    let early =
        Event { reminders: Reminders::Own(vec![Reminder::popup(60)]), ..meeting("Planning", "2026-12-07T11:00:00Z") };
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
fn an_event_moved_nearer_once_its_alert_shows_is_told_of_anew_in_its_place() {
    let mut calendars = calendars(vec![meeting("Stand-up", "2026-12-07T10:00:00Z")]);
    let mut alerts = Alerts::default();
    follow(&mut alerts, &calendars, "2026-12-07T09:30:00Z");
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T09:50:01Z").post.len(), 1);

    put(&mut calendars, vec![meeting("Stand-up", "2026-12-07T09:58:00Z")], Vec::new());
    let moved = follow(&mut alerts, &calendars, "2026-12-07T09:52:00Z");
    assert_eq!(moved.post, [told("Stand-up", "09:58 – 10:28 · In 6 minutes")]);
    assert_eq!(moved.take_back, Vec::<String>::new(), "the new alert is posted under the name of the first");
}

#[test]
fn an_event_met_after_its_reminder_went_off_is_told_of_late_once_unless_it_has_started() {
    let mut calendars = calendars(Vec::new());
    let mut alerts = Alerts::default();
    follow(&mut alerts, &calendars, "2026-12-07T08:00:00Z");
    // Another change has the calendars looked at after the meeting's reminder, and before it comes.
    put(&mut calendars, vec![meeting("Lunch", "2026-12-07T12:00:00Z")], Vec::new());
    follow(&mut alerts, &calendars, "2026-12-07T09:52:00Z");

    let tomorrow = Event {
        reminders: Reminders::Own(vec![Reminder::popup(24 * 60)]),
        ..meeting("Workshop", "2026-12-08T08:00:00Z")
    };
    let met = vec![meeting("Review", "2026-12-07T10:00:00Z"), meeting("Under way", "2026-12-07T09:53:00Z"), tomorrow];
    put(&mut calendars, met, Vec::new());
    let late = follow(&mut alerts, &calendars, "2026-12-07T09:54:00Z");
    assert_eq!(late.post, [told("Review", "10:00 – 10:30 · In 6 minutes")], "not one its reminder is hours past");

    put(&mut calendars, vec![meeting("Dinner", "2026-12-07T19:00:00Z")], Vec::new());
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T09:55:00Z").post, [], "told once");
}

#[test]
fn an_event_with_no_length_is_alerted_of_at_its_start_and_again_when_put_off() {
    let start = at("2026-12-07T10:00:00Z");
    let pill = Event {
        reminders: Reminders::Own(vec![Reminder::popup(0)]),
        ..Event::new(WORK, "Take the pill", EventTime::timed(start, start, None))
    };
    let calendars = calendars(vec![pill]);
    let mut alerts = Alerts::default();
    follow(&mut alerts, &calendars, "2026-12-07T09:30:00Z");
    assert_eq!(alerts.next_due(), Some(start));
    let due = follow(&mut alerts, &calendars, "2026-12-07T10:00:00.01Z").post;
    assert_eq!(due.len(), 1, "it hasn’t ended before anyone could be told");

    snooze(&mut alerts, &calendars, "Take the pill", "2026-12-07T10:01:00Z");
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T10:06:00Z").post.len(), 1, "the person asked for it");
}

#[test]
fn a_clock_set_back_has_what_it_passed_go_off_when_its_moment_comes() {
    let calendars = calendars(vec![meeting("Stand-up", "2026-12-07T10:00:00Z")]);
    let mut alerts = Alerts::default();
    // The clock was a day ahead.
    follow(&mut alerts, &calendars, "2026-12-08T09:30:00Z");
    follow(&mut alerts, &calendars, "2026-12-07T09:30:00Z");
    assert_eq!(alerts.next_due(), Some(at("2026-12-07T09:50:00Z")), "looked at again at once, by the clock as it is");
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T09:50:01Z").post.len(), 1);
}

#[test]
fn a_reminder_that_goes_off_shows_an_alert_put_off_and_it_isnt_shown_again() {
    let twice = Event {
        reminders: Reminders::Own(vec![Reminder::popup(10), Reminder::popup(5)]),
        ..meeting("Stand-up", "2026-12-07T10:00:00Z")
    };
    let calendars = calendars(vec![twice]);
    let mut alerts = Alerts::default();
    follow(&mut alerts, &calendars, "2026-12-07T09:30:00Z");
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T09:50:01Z").post.len(), 1);
    snooze(&mut alerts, &calendars, "Stand-up", "2026-12-07T09:50:03Z");
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T09:55:01Z").post.len(), 1, "its second reminder");
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T09:55:03Z").post, [], "not again two seconds later");
}

#[test]
fn another_zone_has_the_reminders_of_whole_days_go_off_by_its_clocks_at_once() {
    let holiday = Event {
        reminders: Reminders::Own(vec![Reminder::popup(7 * 60)]),
        ..Event::new(WORK, "Holiday", EventTime::day(jiff::civil::date(2026, 12, 8)))
    };
    let calendars = calendars(vec![holiday]);
    let mut alerts = Alerts::default();
    let [bangkok, tokyo] = ["Asia/Bangkok", "Asia/Tokyo"].map(|zone| TimeZone::get(zone).unwrap());
    // 17:00 in Bangkok is 10:00 UTC, in Tokyo 08:00.
    alerts.follow(&calendars, true, at("2026-12-07T07:30:00Z"), &bangkok);
    assert_eq!(alerts.next_due(), Some(at("2026-12-07T07:30:00Z") + AHEAD));
    alerts.follow(&calendars, true, at("2026-12-07T07:40:00Z"), &tokyo);
    assert_eq!(alerts.next_due(), Some(at("2026-12-07T08:00:00Z")));
    assert_eq!(alerts.follow(&calendars, true, at("2026-12-07T08:00:01Z"), &tokyo).post.len(), 1);
    let back = alerts.follow(&calendars, true, at("2026-12-07T08:05:00Z"), &bangkok);
    assert_eq!(back.take_back, Vec::<String>::new(), "it is on the same day still");
}

#[test]
fn alerts_turned_off_forget_what_was_put_off_and_start_over_when_turned_on() {
    let calendars = calendars(vec![meeting("Stand-up", "2026-12-07T10:00:00Z")]);
    let mut alerts = Alerts::default();
    follow(&mut alerts, &calendars, "2026-12-07T09:30:00Z");
    snooze(&mut alerts, &calendars, "Stand-up", "2026-12-07T09:40:00Z");
    assert_eq!(alerts.follow(&calendars, false, at("2026-12-07T09:41:00Z"), &TimeZone::UTC), Followed::default());
    let back = follow(&mut alerts, &calendars, "2026-12-07T09:55:00Z");
    assert_eq!(back.post, [], "neither the snoozed alert nor the reminder that went off while off");
}

/// The alerts as the next launch has them, `alerts` kept as Ore closed.
fn reopened(alerts: &Alerts) -> Alerts {
    let mut prefs = Prefs::memory();
    prefs.set("alerts", &alerts.kept().unwrap()).unwrap();
    Alerts::restored(prefs.get("alerts"))
}

#[test]
fn a_reminder_that_goes_off_while_ore_is_closed_is_told_as_it_opens_unless_its_event_is_over() {
    let calendars = calendars(vec![
        meeting("Told", "2026-12-07T09:35:00Z"),
        meeting("Over", "2026-12-07T11:00:00Z"),
        meeting("On", "2026-12-07T13:45:00Z"),
        meeting("Next", "2026-12-07T14:05:00Z"),
        meeting("Later", "2026-12-07T18:00:00Z"),
    ]);
    let mut alerts = Alerts::default();
    follow(&mut alerts, &calendars, "2026-12-07T09:20:00Z");
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T09:25:01Z").post.len(), 1);

    let mut alerts = reopened(&alerts);
    let opened = follow(&mut alerts, &calendars, "2026-12-07T14:00:00Z");
    let expected = [told("On", "13:45 – 14:15 · Started 15 minutes ago"), told("Next", "14:05 – 14:35 · In 5 minutes")];
    assert_eq!(opened.post, expected);
    assert_eq!(follow(&mut alerts, &calendars, "2026-12-07T14:00:10Z").post, [], "once");
    assert_eq!(follow(&mut reopened(&alerts), &calendars, "2026-12-07T14:01:00Z").post, [], "however often it opens");
}

#[test]
fn an_alert_put_off_shows_again_though_ore_was_closed_meanwhile() {
    let mut calendars = calendars(vec![meeting("Stand-up", "2026-12-07T10:00:00Z")]);
    let mut alerts = Alerts::default();
    follow(&mut alerts, &calendars, "2026-12-07T09:30:00Z");
    follow(&mut alerts, &calendars, "2026-12-07T09:50:01Z");
    snooze(&mut alerts, &calendars, "Stand-up", "2026-12-07T09:51:00Z");

    let mut soon = reopened(&alerts);
    assert_eq!(follow(&mut soon, &calendars, "2026-12-07T09:52:00Z").post, []);
    assert_eq!(soon.next_due(), Some(at("2026-12-07T09:56:00Z")), "still put off");
    let late = follow(&mut reopened(&alerts), &calendars, "2026-12-07T09:58:00Z");
    assert_eq!(late.post, [told("Stand-up", "10:00 – 10:30 · In 2 minutes")], "put off till while Ore was closed");
    assert_eq!(follow(&mut reopened(&alerts), &calendars, "2026-12-07T10:31:00Z").post, [], "over");
    put(&mut calendars, Vec::new(), vec![id("Stand-up")]);
    assert_eq!(follow(&mut reopened(&alerts), &calendars, "2026-12-07T09:58:00Z").post, [], "deleted meanwhile");
}

#[test]
fn ore_opened_once_an_event_is_under_way_tells_of_it_after_its_calendars_have_loaded() {
    let folder = tempfile::tempdir().unwrap();
    let (mail, prefs) = (folder.path().join("Mail.sqlite"), folder.path().join("prefs.json"));
    let notifier = MemoryNotifier::allowing(rune_notify::Permission::Allowed);
    let open = || {
        let outside = Outside::memory(Arc::new(FakeWeb::default()), None);
        let (prefs, notifier) = (Prefs::at(&prefs), Arc::new(notifier.clone()));
        window(App::on_file(mail.clone(), Outside { prefs, notifier, ..outside }))
    };
    let now = format::now();
    let (mut rt, woken) = open();
    settle(&mut rt, &woken);
    rt.update(|app, _| {
        // Signed out, as no password of its is kept: its calendars stay as they are.
        let me = Account::new(ACCOUNT, Provider::Gmail, "me@gmail.example", "Me");
        app.store.add_account(me, Vec::new()).unwrap();
        list(&mut app.calendars, true);
        let workshop = meeting("Workshop", &(now - SignedDuration::from_mins(5)).to_string());
        put(&mut app.calendars, vec![workshop], Vec::new());
    });
    settle(&mut rt, &woken);
    rt.update(|app, tx| app.close(tx));
    let posted = |asked: &[Asked]| asked.iter().any(|asked| matches!(asked, Asked::Post(_)));
    assert!(!posted(&notifier.take_asked()), "its reminder went off before the alerts began");

    let left = Alerts { following: Following::Left { looked: now - SignedDuration::from_mins(20) }, told: Vec::new() };
    Prefs::at(&prefs).set("notifications.alerts", &left.kept().unwrap()).unwrap();
    let (mut rt, woken) = open();
    settle(&mut rt, &woken);
    notifier.take_asked_once(posted);
}

#[test]
fn alerts_wait_for_the_system_to_say_whether_ore_may_notify() {
    let notifier = MemoryNotifier::allowing(rune_notify::Permission::Allowed);
    let mut app = demo().notifying_with(Arc::new(notifier.clone()));
    let now = format::now();
    list(&mut app.calendars, true);
    let workshop = meeting("Workshop", &(now - SignedDuration::from_mins(5)).to_string());
    put(&mut app.calendars, vec![workshop], Vec::new());
    let left = Following::Left { looked: now - SignedDuration::from_mins(20) };
    app.alerts.following = left.clone();
    app.poll_alerts();
    assert_eq!(app.alerts.following, left, "what goes off is not counted as told while it can’t be shown");

    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    notifier.take_asked_once(|asked| asked.iter().any(|asked| matches!(asked, Asked::Post(_))));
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
        conference: Some(Box::new(Conference { entry_points: vec![video], ..Conference::default() })),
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
    let put_off = rt.state.alerts.told.iter().filter(|told| matches!(told.standing, Standing::PutOff { .. }));
    assert_eq!(put_off.map(|told| &told.id).collect::<Vec<_>>(), [&standup]);
    assert_eq!(rt.state.half(), Half::Mail);
}
