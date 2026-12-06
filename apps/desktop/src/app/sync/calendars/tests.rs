//! Accounts' calendars kept up to date with their calendar services in a window, a demo calendar
//! service standing in for each.

use std::sync::mpsc::Receiver;

use jiff::SignedDuration;
use ore_calendar::event::Conference;
use ore_calendar::request::{HOLD, Setback, Work};
use ore_calendar::store::CalendarList;
use ore_calendar::sync::EventRead;
use ore_calendar::{
    AccessRole, Calendar, CalendarId, CalendarIntent, Event, EventId, EventTime, Palette, Scope, Settings, Window,
};
use ore_core::{Account, AccountId, ServerError, Timestamp};
use ore_sync::demo::DemoCalendar;
use ore_sync::{CalendarSession, CallError, EventsRead, Session, Transport, Watch};
use ore_ui::format;
use rune::{Key, Runtime};

use super::told;
use crate::app::sync::{Servers, demo};
use crate::app::{App, sync};
use crate::testing::{click, press, press_tab, settle, shift_command, told as notices, window};

/// The demo account, whose calendars the tests keep up to date.
const SYNCED: AccountId = sync::demo::ACCOUNT;

const MINE: &str = "nok@demo.example";
const TEAM: &str = "team@demo.example";

/// The calendar service of the demo account alone: its mail, and every other account's, is kept
/// here alone. A service that starts `broken` has its first session panic as a bug in one would.
struct Calendars {
    service: DemoCalendar,
    broken: bool,
}

impl Servers for Calendars {
    fn session(&mut self, _: &Account) -> Option<Box<dyn Session>> {
        None
    }

    fn transport(&mut self, _: &Account) -> Option<Box<dyn Transport>> {
        None
    }

    fn watch(&mut self, _: &Account) -> Option<Box<dyn Watch>> {
        None
    }

    fn calendar(&mut self, account: &Account) -> Option<Box<dyn CalendarSession>> {
        if account.id != SYNCED {
            return None;
        }
        if std::mem::take(&mut self.broken) {
            return Some(Box::new(Panics));
        }
        Some(Box::new(self.service.session()))
    }
}

struct Panics;

impl CalendarSession for Panics {
    fn calendars(&mut self, _: Option<&str>) -> Result<CalendarList, ServerError> {
        panic!("a bug in the calendar session")
    }

    fn palette(&mut self) -> Result<Palette, ServerError> {
        panic!("a bug in the calendar session")
    }

    fn settings(&mut self) -> Result<Settings, ServerError> {
        panic!("a bug in the calendar session")
    }

    fn events(&mut self, _: &Calendar, _: &EventRead, _: Option<&str>) -> Result<EventsRead, ServerError> {
        panic!("a bug in the calendar session")
    }

    fn perform(&mut self, _: &ore_calendar::Call) -> Result<ore_calendar::request::Answer, CallError> {
        panic!("a bug in the calendar session")
    }
}

/// `minutes` from now, by the window's clock.
fn in_minutes(minutes: i64) -> Timestamp {
    format::now() + SignedDuration::from_mins(minutes)
}

/// An hour-long event the service calls `id`, starting `minutes` from now.
fn meeting(id: &str, minutes: i64) -> Event {
    let time = EventTime::timed(in_minutes(minutes), in_minutes(minutes + 60), None);
    Event { title: id.to_owned(), ..Event::new(CalendarId::default(), id, time) }
}

/// The demo account's own calendar and its team's, with a review tomorrow on its own.
fn service() -> DemoCalendar {
    let own = Calendar {
        primary: true,
        access: AccessRole::Owner,
        ..Calendar::new(CalendarId::default(), SYNCED, MINE, MINE)
    };
    let team = Calendar { access: AccessRole::Writer, ..Calendar::new(CalendarId::default(), SYNCED, TEAM, "Team") };
    let service = DemoCalendar::new(vec![own, team], format::now);
    service.put(MINE, meeting("review", 24 * 60));
    service
}

/// The demo, the demo account beside its own, in a window reaching the calendars of `service`;
/// a `broken` one's first session panics.
fn calendars_of(service: &DemoCalendar, broken: bool) -> (Runtime<App>, Receiver<()>) {
    let mut app = crate::testing::demo().syncing_with(Box::new(Calendars { service: service.clone(), broken }));
    app.add_demo_account();
    window(app)
}

/// The id of the event `id` on the account's calendar its service calls `remote`.
fn event_id(rt: &Runtime<App>, remote: &str, id: &str) -> EventId {
    let calendar = rt.state.calendars.calendar_named(SYNCED, remote).expect("the calendar is listed").id;
    EventId { calendar, event: id.to_owned(), instance: None }
}

/// The titles of the calendars the window keeps, every account's.
fn titles(rt: &Runtime<App>) -> Vec<String> {
    rt.state.calendars.calendars().iter().map(|calendar| calendar.title().to_owned()).collect()
}

#[test]
fn an_accounts_calendars_come_in_and_follow_what_changes_on_their_service() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service, false);
    settle(&mut rt, &woken);
    assert_eq!(titles(&rt), [MINE, "Team"]);
    let review = event_id(&rt, MINE, "review");
    assert_eq!(rt.state.calendars.event(&review).map(|row| row.title.as_str()), Some("review"));

    service.put(TEAM, meeting("lunch", 3 * 60));
    service.delete(MINE, "review");
    press(&mut rt, Key::Text("n".to_owned()), shift_command());
    settle(&mut rt, &woken);
    assert!(rt.state.calendars.event(&event_id(&rt, TEAM, "lunch")).is_some(), "Get Mail reads the calendars too");
    assert!(rt.state.calendars.event(&review).is_none());
    assert!(notices(&rt).is_empty(), "{:?}", notices(&rt));
}

#[test]
fn going_back_past_the_year_kept_in_step_reads_the_events_there() {
    let service = service();
    service.put(TEAM, meeting("kickoff", -2 * 365 * 24 * 60));
    let (mut rt, woken) = calendars_of(&service, false);
    settle(&mut rt, &woken);
    let kickoff = event_id(&rt, TEAM, "kickoff");
    assert!(rt.state.calendars.event(&kickoff).is_none(), "two years ago, before the year kept in step");

    press_tab(&mut rt, &woken, "Calendar");
    press_tab(&mut rt, &woken, "Year");
    assert!(rt.state.calendars.event(&kickoff).is_none(), "this year's page reads back only to last year");
    click(&mut rt, &woken, "calendar-previous");
    let read = rt.state.calendars.event(&kickoff).map(|row| row.title.as_str());
    assert_eq!(read, Some("kickoff"), "last year's page reads the year before it too");
    assert!(notices(&rt).is_empty(), "{:?}", notices(&rt));
}

#[test]
fn an_account_removed_takes_its_calendars_with_it() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service, false);
    settle(&mut rt, &woken);
    assert!(rt.state.calendars.accounts().contains(&SYNCED));

    rt.state.store.remove_account(SYNCED).unwrap();
    settle(&mut rt, &woken);
    assert!(rt.state.calendars.accounts().is_empty());
    assert!(titles(&rt).is_empty());
}

#[test]
fn a_change_its_service_refused_is_told_and_undone() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service, false);
    settle(&mut rt, &woken);
    let review = event_id(&rt, MINE, "review");

    let delete = CalendarIntent::Delete { occurrence: review.clone(), scope: Scope::ThisEvent, notify: false };
    rt.state.calendars.apply(delete, format::now() - HOLD, || 1).unwrap();
    assert!(rt.state.calendars.event(&review).is_none(), "gone at once, here");
    service.fail_with(Some(ServerError::Refused("This calendar keeps its events.".to_owned())));
    settle(&mut rt, &woken);

    let told: Vec<String> = notices(&rt).into_iter().map(|(_, text)| text).collect();
    assert_eq!(told, ["Demo refused to delete an event, so it’s back. This calendar keeps its events."]);
    assert!(rt.state.calendars.event(&review).is_some(), "back as its service has it");
    assert!(service.event(MINE, "review").is_some());
}

#[test]
fn a_calendar_worker_that_stops_is_told_and_get_mail_starts_another() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service, true);
    settle(&mut rt, &woken);
    let told: Vec<String> = notices(&rt).into_iter().map(|(_, text)| text).collect();
    assert_eq!(
        told,
        ["Ore stopped keeping Demo’s calendars up to date after a problem of its own. Get Mail tries again."]
    );
    assert!(titles(&rt).is_empty());

    assert!(rt.state.can_get_mail(), "only the calendars are to ask, and Get Mail asks them");
    press(&mut rt, Key::Text("n".to_owned()), shift_command());
    settle(&mut rt, &woken);
    assert_eq!(titles(&rt), [MINE, "Team"]);
}

#[test]
fn a_demo_account_keeps_its_calendars_with_the_demo_service() {
    let mut app = crate::testing::demo();
    app.add_demo_account();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let owner = demo::account();
    assert_eq!(titles(&rt), [owner.email.as_str(), "Holidays in Thailand", "Team"], "its own first, then by title");
    assert!(rt.state.calendars.account(SYNCED).is_some_and(|kept| !kept.palette.events.is_empty()));

    // Its weeks around today came in with its calendars, each series' call made by the service.
    let now = format::now();
    let fortnight = SignedDuration::from_hours(14 * 24);
    let around = Window::new(now - fortnight, now + fortnight);
    let shown = rt.state.calendars.occurrences(around, &format::zone());
    let standup = shown.iter().find(|occurrence| occurrence.event.title == "Daily standup").unwrap();
    assert!(standup.event.conference.as_ref().and_then(Conference::video_link).is_some());
    assert!(shown.iter().any(|occurrence| occurrence.event.title == "1:1 with Ploy"));
}

#[test]
fn setbacks_are_told_a_sentence_for_each_kind() {
    let refused = |work: Work| Setback::Refused { work: Box::new(work), reason: "No.".to_owned() };
    let review = EventId { calendar: CalendarId(1), event: "review".to_owned(), instance: None };
    assert!(told("Work", &[]).is_empty());
    assert_eq!(
        told("Work", &[Setback::DeletedElsewhere, Setback::DeletedElsewhere]),
        ["2 events you changed in Work were deleted elsewhere, so your changes are let go."]
    );
    assert_eq!(
        told("Work", &[refused(Work::Move { event: review.clone(), to: CalendarId(2) })]),
        ["Work refused to move an event, so it’s back where it was. No."]
    );
    assert_eq!(
        told("Work", &[refused(Work::Delete { target: review.clone() }), refused(Work::Delete { target: review })]),
        ["Work refused 2 of your changes to events, so they’re undone. No."]
    );
    let unsupported = |request: u64| Setback::UnsupportedKind {
        request: ore_calendar::request::RequestId(request),
        kind: "focusTime".to_owned(),
        reason: "Not on this calendar.".to_owned(),
    };
    let unsaved = Setback::NotSaved { request: ore_calendar::request::RequestId(3), reason: "Too long.".to_owned() };
    assert_eq!(
        told("Work", &[unsupported(1), unsupported(2), unsaved]),
        [
            "Work didn’t save your change to an event, so it’s kept here to try again. Too long.",
            "Work can’t keep focus time events, so Ore won’t offer them there again. Not on this calendar.",
        ]
    );
}
