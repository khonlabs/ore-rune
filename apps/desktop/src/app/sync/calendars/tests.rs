//! Accounts' calendars kept up to date with their calendar services in a window, a demo calendar
//! service standing in for each.

use std::sync::mpsc::Receiver;
use std::time::Duration;

use jiff::SignedDuration;
use ore_calendar::busy::{BusyQuery, BusyTimes};
use ore_calendar::change::EventChanges;
use ore_calendar::event::Conference;
use ore_calendar::request::{HOLD, RequestId, Setback, Work};
use ore_calendar::store::CalendarList;
use ore_calendar::sync::EventRead;
use ore_calendar::time::{add_days, instant};
use ore_calendar::{
    AccessRole, Attendee, Calendar, CalendarId, CalendarIntent, CalendarStore, Event, EventId, EventTime, Palette,
    Scope, Settings, Window,
};
use ore_core::{Account, AccountId, ServerError, Timestamp};
use ore_feature_calendar::sidebar::calendar_key;
use ore_feature_settings::Removal;
use ore_sync::calendar::NOT_FOUND;
use ore_sync::demo::{DemoCalendar, DemoCalendarSession};
use ore_sync::{CalendarSession, CallError, EventsRead, Session, Transport, Watch};
use ore_ui::format;
use rune::{Key, Mods, Runtime};

use super::{CalendarSyncs, Found, not_kept, told};
use crate::app::sync::{Revoker, Servers, demo};
use crate::app::{App, sync};
use crate::testing::{
    click, command, press, press_tab, settle, shift_command, shows, tab_to, told as notices, type_text, window,
};

/// The demo account, whose calendars the tests keep up to date.
const SYNCED: AccountId = sync::demo::ACCOUNT;

const MINE: &str = "nok@demo.example";
const TEAM: &str = "team@demo.example";
/// The lunch club's calendar, shared with the demo account, which may add it.
const LUNCH: &str = "lunch@demo.example";

/// Ploy's calendar, shared with the demo account.
const PLOY: &str = "ploy@demo.example";
/// Someone whose calendar the demo account's service doesn't know.
const ANAN: &str = "anan@elsewhere.example";

/// The calendar service of the demo account alone: its mail, and every other account's, is kept
/// here alone. Its sessions break where `breaks` says.
struct Calendars {
    service: DemoCalendar,
    breaks: Breaks,
}

/// Where the service's sessions break, panicking as a bug there would.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Breaks {
    Nowhere,
    /// Everywhere, in its first session alone.
    FirstSession,
    /// Adding a calendar, in every session.
    Adding,
    /// Asking when people are busy, in every session.
    Finding,
    /// Asking for a change, in its first session alone.
    Performing,
    /// Asking for a change, in every session.
    EachPerforming,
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
        match self.breaks {
            Breaks::Nowhere => Some(Box::new(self.service.session())),
            Breaks::FirstSession => {
                self.breaks = Breaks::Nowhere;
                Some(Box::new(Panics))
            }
            Breaks::Performing => {
                self.breaks = Breaks::Nowhere;
                Some(Box::new(Breaking { session: self.service.session(), at: Breaks::Performing }))
            }
            at => Some(Box::new(Breaking { session: self.service.session(), at })),
        }
    }

    fn revoker(&self, _: &Account) -> Option<Revoker> {
        None
    }
}

/// A session of the demo service that panics `at` one thing it is asked, as a bug there would.
struct Breaking {
    session: DemoCalendarSession,
    at: Breaks,
}

impl CalendarSession for Breaking {
    fn calendars(&mut self, token: Option<&str>) -> Result<CalendarList, ServerError> {
        self.session.calendars(token)
    }

    fn palette(&mut self) -> Result<Palette, ServerError> {
        self.session.palette()
    }

    fn settings(&mut self) -> Result<Settings, ServerError> {
        self.session.settings()
    }

    fn events(&mut self, calendar: &Calendar, read: &EventRead, page: Option<&str>) -> Result<EventsRead, ServerError> {
        self.session.events(calendar, read, page)
    }

    fn perform(&mut self, call: &ore_calendar::Call) -> Result<ore_calendar::request::Answer, CallError> {
        assert!(!matches!(self.at, Breaks::Performing | Breaks::EachPerforming), "a bug in asking for a change");
        self.session.perform(call)
    }

    fn subscribe(&mut self, remote: &str) -> Result<Calendar, ServerError> {
        assert!(self.at != Breaks::Adding, "a bug in adding a calendar");
        self.session.subscribe(remote)
    }

    fn busy(&mut self, query: &BusyQuery) -> Result<BusyTimes, ServerError> {
        assert!(self.at != Breaks::Finding, "a bug in asking when people are busy");
        self.session.busy(query)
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

    fn subscribe(&mut self, _: &str) -> Result<Calendar, ServerError> {
        panic!("a bug in the calendar session")
    }

    fn busy(&mut self, _: &BusyQuery) -> Result<BusyTimes, ServerError> {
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

/// The demo, the demo account beside its own, in a window reaching the calendars of `service`.
fn calendars_of(service: &DemoCalendar) -> (Runtime<App>, Receiver<()>) {
    window_on(Calendars { service: service.clone(), breaks: Breaks::Nowhere })
}

/// The demo, the demo account beside its own, in a window reaching `calendars`.
fn window_on(calendars: Calendars) -> (Runtime<App>, Receiver<()>) {
    let mut app = crate::testing::demo().syncing_with(Box::new(calendars));
    app.add_demo_account();
    window(app)
}

/// The service, sharing the lunch club's calendar with the account, a lunch on it in two hours.
fn sharing() -> DemoCalendar {
    let lunch =
        Calendar { access: AccessRole::Reader, ..Calendar::new(CalendarId::default(), SYNCED, LUNCH, "Lunch Club") };
    let service = service().with_shared(vec![lunch]);
    service.put(LUNCH, meeting("khao soi", 2 * 60));
    service
}

/// Opens Add Calendar from the calendar's sidebar, and asks for `id` in it.
fn add(rt: &mut Runtime<App>, woken: &Receiver<()>, id: &str) {
    press_tab(rt, woken, "Calendar");
    click(rt, woken, "add-calendar-button");
    click(rt, woken, "add-calendar-id");
    type_text(rt, id);
    press(rt, Key::Enter, Mods::default());
    settle(rt, woken);
}

/// The id of the event `id` on the account's calendar its service calls `remote`.
fn event_id(rt: &Runtime<App>, remote: &str, id: &str) -> EventId {
    let calendar = rt.state.calendars.calendar_named(SYNCED, remote).expect("the calendar is listed").id;
    EventId { calendar, event: id.to_owned(), instance: None }
}

/// The time to take a change back runs out, and its service is asked for it.
fn end_hold(rt: &mut Runtime<App>, woken: &Receiver<()>) {
    rt.update(|app, _| app.calendars.end_hold(format::now()));
    settle(rt, woken);
}

/// What the notices showing say, oldest first.
fn said(rt: &Runtime<App>) -> Vec<String> {
    notices(rt).into_iter().map(|(_, text)| text).collect()
}

/// The titles of the calendars the window keeps, every account's.
fn titles(rt: &Runtime<App>) -> Vec<String> {
    rt.state.calendars.calendars().iter().map(|calendar| calendar.title().to_owned()).collect()
}

#[test]
fn an_accounts_calendars_come_in_and_follow_what_changes_on_their_service() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service);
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
fn a_pass_that_finds_nothing_new_draws_the_window_again_only_as_it_ends() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    let mut drawn = 0;
    rt.update(|app, _| assert!(app.refresh_all_calendars()));
    while !rt.state.is_settled() {
        woken.recv_timeout(Duration::from_secs(10)).expect("finished work wakes the window");
        rt.update(|app, tx| drawn += usize::from(app.poll_calendars(format::now(), tx)));
    }
    assert_eq!(drawn, 1, "not for its list, nor for each calendar");
}

#[test]
fn going_back_past_the_year_kept_in_step_reads_the_events_there() {
    let service = service();
    // Midsummer the year before last: past what is kept in step, and months from the start of last
    // year, whose page reads back to it by whole months in UTC. Two years ago to the day falls in
    // the month before last year in December, which the page reads in a zone east of UTC.
    let zone = format::zone();
    let year = format::now().to_zoned(zone.clone()).year();
    let midsummer = instant(jiff::civil::date(year - 2, 6, 15).at(12, 0, 0, 0), &zone);
    service.put(TEAM, meeting("kickoff", format::now().duration_until(midsummer).as_mins()));
    let (mut rt, woken) = calendars_of(&service);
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
fn a_page_of_the_past_not_read_for_want_of_a_connection_comes_in_once_there_is_one() {
    let service = service();
    let zone = format::zone();
    let years_ago = format::now().to_zoned(zone.clone()).year() - 3;
    let midsummer = instant(jiff::civil::date(years_ago, 6, 15).at(12, 0, 0, 0), &zone);
    service.put(TEAM, meeting("kickoff", format::now().duration_until(midsummer).as_mins()));
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    press_tab(&mut rt, &woken, "Calendar");
    press_tab(&mut rt, &woken, "Year");
    service.fail_with(Some(ServerError::Unavailable("No connection.".to_owned())));
    for _ in 0..3 {
        click(&mut rt, &woken, "calendar-previous");
    }
    let kickoff = event_id(&rt, TEAM, "kickoff");
    assert!(rt.state.calendars.event(&kickoff).is_none());

    service.fail_with(None);
    press(&mut rt, Key::Text("n".to_owned()), shift_command());
    settle(&mut rt, &woken);
    assert!(rt.state.calendars.event(&kickoff).is_some(), "the page still shows that year");
}

#[test]
fn a_calendar_shown_for_the_first_time_has_its_events_read_at_once() {
    let unseen = Calendar { selected: false, ..Calendar::new(CalendarId::default(), SYNCED, LUNCH, "Lunch Club") };
    let service = DemoCalendar::new(vec![unseen], format::now);
    service.put(LUNCH, meeting("khao soi", 2 * 60));
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    press_tab(&mut rt, &woken, "Calendar");
    let lunch = event_id(&rt, LUNCH, "khao soi");
    assert!(rt.state.calendars.event(&lunch).is_none(), "nobody sees it");

    click(&mut rt, &woken, &calendar_key(lunch.calendar));
    assert!(rt.state.calendars.event(&lunch).is_some());
}

#[test]
fn an_account_removed_takes_its_calendars_with_it() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service);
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
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    let review = event_id(&rt, MINE, "review");

    let delete = CalendarIntent::Delete { occurrence: review.clone(), scope: Scope::ThisEvent, notify: false };
    assert!(rt.state.change_calendars(delete));
    assert!(rt.state.calendars.event(&review).is_none(), "gone at once, here");
    service.fail_with(Some(ServerError::Refused("This calendar keeps its events.".to_owned())));
    end_hold(&mut rt, &woken);

    assert_eq!(
        said(&rt),
        ["Demo refused to delete an event, so it’s back. This calendar keeps its events."],
        "in place of “Event deleted”, which no longer holds"
    );
    assert_eq!(rt.state.history.latest(), None, "there is nothing to take back");
    assert!(rt.state.calendars.event(&review).is_some(), "back as its service has it");
    assert!(service.event(MINE, "review").is_some());
}

/// Whether the details open say their event isn't saved.
fn says_unsaved(rt: &Runtime<App>) -> bool {
    rt.elements().iter().any(|element| element.key.as_deref() == Some("calendar-details-unsaved"))
}

/// The title of the event `review` changed to what its service refuses to keep.
fn refuse_a_change(rt: &mut Runtime<App>, woken: &Receiver<()>, service: &DemoCalendar) -> EventId {
    let review = event_id(rt, MINE, "review");
    let retitle = CalendarIntent::Update {
        occurrence: review.clone(),
        scope: Scope::ThisEvent,
        changes: EventChanges { title: Some("Design review".to_owned()), ..EventChanges::default() },
        notify: false,
    };
    assert!(rt.state.change_calendars(retitle));
    service.fail_with(Some(ServerError::Refused("The title is too long.".to_owned())));
    end_hold(rt, woken);
    service.fail_with(None);
    review
}

#[test]
fn a_change_not_saved_waits_in_its_events_details_to_be_tried_again() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    let review = refuse_a_change(&mut rt, &woken, &service);
    assert!(
        said(&rt).contains(
            &"Demo didn’t save your change to “Design review”. Open it to try again or discard it. The title is too long."
                .to_owned()
        ),
        "{:?}",
        said(&rt)
    );

    press_tab(&mut rt, &woken, "Calendar");
    rt.update(|app, _| ore_feature_calendar::reveal_event(app, review));
    settle(&mut rt, &woken);
    assert!(says_unsaved(&rt));
    click(&mut rt, &woken, "calendar-details-save-again");
    assert_eq!(service.event(MINE, "review").map(|event| event.title).as_deref(), Some("Design review"));
    assert!(!says_unsaved(&rt));
}

#[test]
fn a_change_not_saved_is_discarded_from_its_events_details_with_its_undo() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    let review = refuse_a_change(&mut rt, &woken, &service);
    press_tab(&mut rt, &woken, "Calendar");
    let shown = review.clone();
    rt.update(|app, _| ore_feature_calendar::reveal_event(app, shown));
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "calendar-details-discard");
    assert_eq!(rt.state.calendars.event(&review).map(|event| event.title.as_str()), Some("review"));
    assert!(!says_unsaved(&rt) && !said(&rt).contains(&"Event changed".to_owned()));
    assert_eq!(rt.state.history.latest(), None, "there is nothing to take back");
}

#[test]
fn a_change_past_taking_back_leaves_undo_to_the_one_before_it() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    let review = event_id(&rt, MINE, "review");
    let lunch = Event { calendar: event_id(&rt, TEAM, "lunch").calendar, ..meeting("lunch", 3 * 60) };
    let cancel = CalendarIntent::Delete { occurrence: review, scope: Scope::ThisEvent, notify: true };
    assert!(rt.state.change_calendars(CalendarIntent::Create { event: Box::new(lunch), notify: false }));
    assert!(rt.state.change_calendars(cancel));
    rt.frame(1.0 / 60.0);
    assert_eq!(said(&rt), ["Event deleted"], "with Undo, while its guests don't know");

    end_hold(&mut rt, &woken);
    assert!(service.event(MINE, "review").is_none() && service.event(TEAM, "lunch").is_some());
    assert_eq!(said(&rt), Vec::<String>::new(), "its guests were told: there is no Undo to offer");
    press(&mut rt, Key::Text("z".to_owned()), command());
    settle(&mut rt, &woken);
    assert!(service.event(TEAM, "lunch").is_none(), "⌘Z takes back what still can be");
    assert_eq!(said(&rt), Vec::<String>::new());
}

#[test]
fn closing_has_the_calendar_service_take_what_was_just_changed() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    let review = event_id(&rt, MINE, "review");
    let lunch = Event { calendar: review.calendar, ..meeting("lunch", 3 * 60) };
    let intents = [
        CalendarIntent::Create { event: Box::new(lunch.clone()), notify: true },
        CalendarIntent::Update {
            occurrence: lunch.id(),
            scope: Scope::ThisEvent,
            changes: EventChanges { title: Some("Khao soi".to_owned()), ..EventChanges::default() },
            notify: true,
        },
        CalendarIntent::Delete { occurrence: review, scope: Scope::ThisEvent, notify: true },
    ];
    for intent in intents {
        assert!(rt.state.change_calendars(intent));
    }
    rt.frame(1.0 / 60.0);
    assert!(service.event(MINE, "lunch").is_none(), "held for the person to take back");

    rt.update(|app, tx| app.close(tx));
    assert_eq!(
        service.event(MINE, "lunch").map(|event| event.title).as_deref(),
        Some("Khao soi"),
        "one after the other"
    );
    assert!(service.event(MINE, "review").is_none());
    assert_eq!(rt.state.calendars.requests_due(SYNCED), None, "and its answers are kept");
}

#[test]
fn a_change_the_calendar_service_couldnt_take_before_closing_is_kept_for_when_ore_opens_again() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    let review = event_id(&rt, MINE, "review");
    let delete = CalendarIntent::Delete { occurrence: review.clone(), scope: Scope::ThisEvent, notify: true };
    assert!(rt.state.change_calendars(delete));
    service.fail_with(Some(ServerError::Unavailable("No connection.".to_owned())));

    let started = rune::time::now();
    rt.update(|app, tx| app.close(tx));
    assert!(rune::time::now() - started < Duration::from_secs(2), "it isn't waited for once it can't be reached");
    assert!(service.event(MINE, "review").is_some());
    assert!(rt.state.calendars.event(&review).is_none() && rt.state.calendars.requests_due(SYNCED).is_some());
}

#[test]
fn a_calendar_worker_that_stops_is_told_and_get_mail_starts_another() {
    let service = service();
    let (mut rt, woken) = window_on(Calendars { service: service.clone(), breaks: Breaks::FirstSession });
    settle(&mut rt, &woken);
    assert_eq!(
        said(&rt),
        ["Ore stopped keeping Demo’s calendars up to date after a problem of its own. Get Mail tries again."]
    );
    assert!(titles(&rt).is_empty());

    assert!(rt.state.can_get_mail(), "only the calendars are to ask, and Get Mail asks them");
    press(&mut rt, Key::Text("n".to_owned()), shift_command());
    settle(&mut rt, &woken);
    assert_eq!(titles(&rt), [MINE, "Team"]);
}

#[test]
fn a_change_asked_of_a_worker_that_stopped_is_asked_again_once_get_mail_starts_another() {
    let service = service();
    let (mut rt, woken) = window_on(Calendars { service: service.clone(), breaks: Breaks::Performing });
    settle(&mut rt, &woken);
    let review = event_id(&rt, MINE, "review");
    let delete = CalendarIntent::Delete { occurrence: review.clone(), scope: Scope::ThisEvent, notify: false };
    rt.state.calendars.apply(delete, format::now() - HOLD, || 1).unwrap();
    settle(&mut rt, &woken);
    assert_eq!(
        said(&rt),
        ["Ore stopped keeping Demo’s calendars up to date after a problem of its own. Get Mail tries again."]
    );
    assert!(service.event(MINE, "review").is_some(), "never asked");
    assert!(rt.state.calendars.event(&review).is_none(), "still gone here, waiting to be asked");

    press(&mut rt, Key::Text("n".to_owned()), shift_command());
    settle(&mut rt, &woken);
    assert!(service.event(MINE, "review").is_none(), "asked again by the worker Get Mail started");
    assert!(rt.state.calendars.event(&review).is_none());
}

#[test]
fn a_change_that_stops_each_worker_keeps_nothing_new_from_the_person() {
    let service = service();
    let (mut rt, woken) = window_on(Calendars { service: service.clone(), breaks: Breaks::EachPerforming });
    settle(&mut rt, &woken);
    let review = event_id(&rt, MINE, "review");
    let delete = CalendarIntent::Delete { occurrence: review.clone(), scope: Scope::ThisEvent, notify: false };
    rt.state.calendars.apply(delete, format::now() - HOLD, || 1).unwrap();
    settle(&mut rt, &woken);
    service.put(MINE, meeting("lunch", 3 * 60));

    press(&mut rt, Key::Text("n".to_owned()), shift_command());
    settle(&mut rt, &woken);
    let lunch = EventId { event: "lunch".to_owned(), ..review };
    assert!(rt.state.calendars.event(&lunch).is_some(), "read before the change stops this worker too");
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
    let refused =
        |work: Work| Setback::Refused { request: RequestId(1), work: Box::new(work), reason: "No.".to_owned() };
    let elsewhere = |request: u64| Setback::DeletedElsewhere { request: RequestId(request) };
    let review = EventId { calendar: CalendarId(1), event: "review".to_owned(), instance: None };
    let nothing = CalendarStore::new();
    assert!(told("Work", &nothing, &[]).is_empty());
    assert_eq!(
        told("Work", &nothing, &[elsewhere(1), elsewhere(2)]),
        ["2 events you changed in Work were deleted elsewhere, so your changes are let go."]
    );
    assert_eq!(
        told("Work", &nothing, &[refused(Work::Move { event: review.clone(), to: CalendarId(2) })]),
        ["Work refused to move an event, so it’s back where it was. No."]
    );
    assert_eq!(
        told(
            "Work",
            &nothing,
            &[refused(Work::Delete { target: review.clone() }), refused(Work::Delete { target: review })]
        ),
        ["Work refused 2 of your changes to events, so they’re undone. No."]
    );
    let unsupported = |request: u64| Setback::UnsupportedKind {
        request: RequestId(request),
        kind: "focusTime".to_owned(),
        reason: "Not on this calendar.".to_owned(),
    };
    let unsaved = Setback::NotSaved { request: RequestId(3), reason: "Too long.".to_owned() };
    assert_eq!(
        told("Work", &nothing, &[unsupported(1), unsupported(2), unsaved]),
        [
            "Work didn’t save your change to an event. Open it to try again or discard it. Too long.",
            "Work can’t keep focus time events, so Ore won’t offer them there again. Not on this calendar.",
        ]
    );
}

#[test]
fn a_calendar_added_by_its_id_joins_the_list_with_its_events_and_the_sheet_closes() {
    let service = sharing();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    add(&mut rt, &woken, "Lunch@Demo.Example");
    assert!(!rt.state.calendar.half.is_asking(), "the sheet closed");
    assert_eq!(titles(&rt), [MINE, "Lunch Club", "Team"]);
    assert!(rt.state.calendars.event(&event_id(&rt, LUNCH, "khao soi")).is_some(), "its events are read at once");
    assert!(notices(&rt).is_empty(), "{:?}", notices(&rt));
}

#[test]
fn an_id_its_service_doesnt_know_is_refused_in_the_sheet() {
    let service = sharing();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    add(&mut rt, &woken, "nobody@demo.example");
    assert!(rt.state.calendar.half.is_asking(), "the sheet stays to put the ID right");
    assert!(shows(&rt, NOT_FOUND));
    assert_eq!(titles(&rt), [MINE, "Team"]);
    assert!(notices(&rt).is_empty(), "said in the sheet alone");
}

#[test]
fn a_service_out_of_reach_is_said_and_the_calendar_added_once_it_is_back() {
    let service = sharing();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    service.fail_with(Some(ServerError::Unavailable("The demo service is down.".to_owned())));
    add(&mut rt, &woken, LUNCH);
    assert!(rt.state.calendar.half.is_asking() && shows(&rt, "The demo service is down."));

    service.fail_with(None);
    press(&mut rt, Key::Enter, Mods::default());
    settle(&mut rt, &woken);
    assert!(!rt.state.calendar.half.is_asking());
    assert_eq!(titles(&rt), [MINE, "Lunch Club", "Team"]);
}

#[test]
fn a_worker_that_stops_while_adding_answers_the_sheet() {
    let (mut rt, woken) = window_on(Calendars { service: sharing(), breaks: Breaks::Adding });
    settle(&mut rt, &woken);
    add(&mut rt, &woken, LUNCH);
    assert!(rt.state.calendar.half.is_asking(), "the sheet stays, told why");
    assert!(shows(&rt, "Ore’s calendar worker for this account stopped. Get Mail starts it again."));
    assert_eq!(
        said(&rt),
        ["Ore stopped keeping Demo’s calendars up to date after a problem of its own. Get Mail tries again."]
    );
}

#[test]
fn removing_the_account_puts_its_sheet_away() {
    let service = sharing();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    press_tab(&mut rt, &woken, "Calendar");
    click(&mut rt, &woken, "add-calendar-button");
    assert!(rt.state.calendar.half.is_asking());
    rt.update(|app, _| app.remove_account(SYNCED, Removal::Here, 0.0));
    settle(&mut rt, &woken);
    assert!(!rt.state.calendar.half.is_asking() && rt.find("add-calendar-dialog").is_none());
}

/// The moment `hour`:00 tomorrow, in the person's zone.
fn tomorrow_at(hour: i8) -> Timestamp {
    let zone = format::zone();
    let tomorrow = add_days(zone.to_datetime(format::now()).date(), 1);
    instant(tomorrow.at(hour, 0, 0, 0), &zone)
}

/// The service, Ploy's calendar shared with the account and their dentist on it at nine tomorrow;
/// the review moved to two tomorrow, with Ploy and Anan as its guests.
fn planning() -> DemoCalendar {
    let ploys = Calendar { access: AccessRole::Reader, ..Calendar::new(CalendarId::default(), SYNCED, PLOY, PLOY) };
    let service = service().with_shared(vec![ploys]);
    let hour_from = |hour| EventTime::timed(tomorrow_at(hour), tomorrow_at(hour + 1), None);
    let review = Event {
        title: "review".to_owned(),
        attendees: vec![Attendee::new(PLOY), Attendee::new(ANAN)],
        ..Event::new(CalendarId::default(), "review", hour_from(14))
    };
    service.put(MINE, review);
    service
        .put(PLOY, Event { title: "dentist".to_owned(), ..Event::new(CalendarId::default(), "dentist", hour_from(9)) });
    service
}

/// Edits the review in the calendar, and opens Find a Time over it.
fn find_a_time(rt: &mut Runtime<App>, woken: &Receiver<()>) {
    press_tab(rt, woken, "Calendar");
    let review = event_id(rt, MINE, "review");
    rt.update(|app, _| app.calendar.half.browsing_mut().pick(Some(review)));
    press(rt, Key::Command('e'), command());
    settle(rt, woken);
    // Down the form, out of sight.
    tab_to(rt, "calendar-editor-find-button");
    click(rt, woken, "calendar-editor-find-button");
    settle(rt, woken);
}

/// What Find a Time says of the day of the guest whose address is `email`.
fn day_of(rt: &Runtime<App>, email: &str) -> String {
    let key = format!("calendar-editor-find-guest-{email}-day");
    let shown = rt.elements().into_iter().find(|element| !element.exiting && element.key.as_deref() == Some(&*key));
    shown.and_then(|element| element.label).unwrap_or_else(|| panic!("{key} is shown"))
}

#[test]
fn find_a_time_shows_each_guests_day_as_their_service_tells_it() {
    let service = planning();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    find_a_time(&mut rt, &woken);
    assert!(day_of(&rt, PLOY).ends_with("busy 09:00 – 10:00"), "{}", day_of(&rt, PLOY));
    assert!(day_of(&rt, ANAN).ends_with("not shared"), "{}", day_of(&rt, ANAN));
    assert!(shows(&rt, "Everyone whose calendar you can see is free"));
    assert!(notices(&rt).is_empty(), "{:?}", notices(&rt));
}

#[test]
fn a_service_out_of_reach_says_why_in_find_a_time() {
    let service = planning();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    service.fail_with(Some(ServerError::Unavailable("The demo service is down.".to_owned())));
    find_a_time(&mut rt, &woken);
    assert!(shows(&rt, "Couldn’t read when people are free: The demo service is down."));
    assert!(day_of(&rt, PLOY).ends_with("not known yet"));
}

#[test]
fn a_worker_that_stops_while_finding_answers_find_a_time() {
    let (mut rt, woken) = window_on(Calendars { service: planning(), breaks: Breaks::Finding });
    settle(&mut rt, &woken);
    find_a_time(&mut rt, &woken);
    assert!(shows(&rt, "Ore’s calendar worker for this account stopped. Get Mail starts it again."));
    assert_eq!(
        said(&rt),
        ["Ore stopped keeping Demo’s calendars up to date after a problem of its own. Get Mail tries again."]
    );
}

#[test]
fn asking_of_an_account_whose_calendars_arent_kept_is_answered_at_once_and_once() {
    let app = crate::testing::demo();
    let mut store = ore_calendar::CalendarStore::default();
    let mut syncs = CalendarSyncs::default();
    let query = BusyQuery { people: vec![PLOY.to_owned()], window: Window::new(tomorrow_at(0), tomorrow_at(23)) };
    let problems = syncs.find_busy(&app.store, &mut store, SYNCED, query.clone(), format::now());
    assert!(problems.is_empty(), "nothing stopped: {problems:?}");
    assert_eq!(syncs.take_found(), [Found { account: SYNCED, query, result: Err(not_kept()) }]);
    assert!(syncs.take_found().is_empty());
}
