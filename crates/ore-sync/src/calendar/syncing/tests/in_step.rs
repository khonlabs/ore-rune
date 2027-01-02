//! An account's calendars kept in step with Google Calendar while the person changes them on one
//! device or two, in orders drawn at random: events made, edited, answered, split, moved to another
//! calendar, deleted and taken back, each job's answer coming whenever it does, over a way to
//! Google Calendar that fails now and then, its sync tokens running out and Ore quitting in the
//! middle of a job. Once all has settled, every change was saved, each device shows what one that
//! reads the account for the first time does, and one the person changed alone still shows what
//! it showed as they changed it. A run that ends otherwise says the seed it was drawn from and
//! what happened in it.

use std::collections::HashSet;
use std::mem;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use jiff::civil::date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Span, Timestamp};
use ore_calendar::change::{ColorChange, EventChanges, GuestChanges, RecurrenceChange};
use ore_calendar::event::{Reminder, Reminders};
use ore_calendar::intent::{Change, Scope, new_event};
use ore_calendar::request::RequestId;
use ore_calendar::store::Listing;
use ore_calendar::sync::{Event as SyncEvent, State};
use ore_calendar::{
    AccessRole, Attendee, Calendar, CalendarIntent, CalendarStore, Event, EventId, EventTime, Occurrence, Recurrence,
    Response, Series, Window,
};
use ore_core::sync::Last;
use ore_net::{FetchError, Http, Request};
use serde_json::json;

use super::{ACCOUNT, MINE, PRIMARY, SHARED, TEAM, now};
use crate::Pace;
use crate::calendar::{CalendarSession, Done, Job, Syncing, run};
use crate::demo::DemoCalendar;
use crate::dice::Dice;
use crate::google::testing::refusing;
use crate::google_calendar::testing::{GoogleCalendar, session_through};
use crate::kept::Kept;

/// The zones events are made in: one that never changes its clocks, one that does.
const ZONES: [&str; 2] = ["Asia/Bangkok", "America/New_York"];

/// The zone the person sees their days in.
fn zone() -> TimeZone {
    TimeZone::get(ZONES[0]).unwrap()
}

/// What keeps the account's calendars during a run.
trait Service {
    fn session(self: Arc<Self>) -> Box<dyn CalendarSession>;

    /// The way to it fails now and then from here on, or no longer.
    fn shake(&self, shaky: bool);

    fn forget_tokens(&self);
}

/// The way to Google Calendar, which fails now and then while it is `shaky`: before a request
/// gets there, or once it was done.
struct Way {
    google: Arc<GoogleCalendar>,
    dice: Mutex<Dice>,
    shaky: AtomicBool,
}

impl Http for Way {
    fn send(&self, request: &Request) -> Result<ore_net::Response, FetchError> {
        let asks_calendar = request.url.starts_with("https://www.googleapis.com/");
        if !asks_calendar || !self.shaky.load(Ordering::Relaxed) {
            return self.google.send(request);
        }
        match self.dice.lock().unwrap().below(24) {
            0 => Err(FetchError::Unreachable("no route to host".to_owned())),
            1 | 2 => self.google.send(request).and(Err(FetchError::Unanswered("connection reset".to_owned()))),
            3 => Ok(refusing(503, "backendError", "Backend Error")),
            4 => Ok(refusing(403, "rateLimitExceeded", "Rate Limit Exceeded")),
            _ => self.google.send(request),
        }
    }
}

impl Service for Way {
    fn session(self: Arc<Self>) -> Box<dyn CalendarSession> {
        Box::new(session_through(self))
    }

    fn shake(&self, shaky: bool) {
        self.shaky.store(shaky, Ordering::Relaxed);
    }

    fn forget_tokens(&self) {
        self.google.forget_tokens();
    }
}

/// In memory, nothing fails on the way to it.
impl Service for DemoCalendar {
    fn session(self: Arc<Self>) -> Box<dyn CalendarSession> {
        Box::new((*self).session())
    }

    fn shake(&self, _shaky: bool) {}

    fn forget_tokens(&self) {
        self.expire_tokens();
    }
}

/// Google Calendar with a calendar of the account's own and a shared one, and a series someone else
/// invited it to, its lists a few events a page.
fn google(seed: u64) -> Arc<dyn Service> {
    let google = GoogleCalendar::new();
    google.add_calendar(json!({ "id": TEAM, "summary": "Team", "accessRole": "writer", "selected": true }));
    google.put(
        PRIMARY,
        json!({
            "id": "choir", "summary": "Choir", "recurrence": ["RRULE:FREQ=WEEKLY"],
            "organizer": { "email": "ploy@example.com" },
            "attendees": [{ "email": "ploy@example.com", "organizer": true, "responseStatus": "accepted" },
                          { "email": PRIMARY, "self": true, "responseStatus": "needsAction" }],
            "start": { "dateTime": "2026-12-09T19:00:00-05:00", "timeZone": ZONES[1] },
            "end": { "dateTime": "2026-12-09T21:00:00-05:00", "timeZone": ZONES[1] },
        }),
    );
    google.page_by(3);
    Arc::new(Way { google, dice: Mutex::new(Dice::of(seed)), shaky: AtomicBool::new(false) })
}

/// The demo's service with the two calendars, and nothing on them.
fn demo() -> Arc<dyn Service> {
    let calendar = |id, remote: &str, access| Calendar {
        access,
        selected: true,
        primary: remote == PRIMARY,
        zone: Some(ZONES[0].to_owned()),
        ..Calendar::new(id, ACCOUNT, remote, remote)
    };
    let calendars = vec![calendar(MINE, PRIMARY, AccessRole::Owner), calendar(SHARED, TEAM, AccessRole::Writer)];
    Arc::new(DemoCalendar::new(calendars, now))
}

/// A device's worker, and where its one job is.
enum Worker {
    Idle,
    Asked(Job),
    Answered(Done),
}

/// One of the person's devices, with Ore open on it.
struct Device {
    store: CalendarStore,
    syncing: Syncing,
    session: Box<dyn CalendarSession>,
    worker: Worker,
    /// The last change made on it.
    last: Option<Change>,
}

impl Device {
    fn new(service: &Arc<dyn Service>, now: Timestamp) -> Self {
        let mut device = Self {
            store: CalendarStore::new(),
            syncing: Syncing::new(ACCOUNT, now),
            session: service.clone().session(),
            worker: Worker::Idle,
            last: None,
        };
        device.look(now);
        device
    }

    /// The person sees its calendars from `now` on.
    fn look(&mut self, now: Timestamp) {
        let job = self.syncing.follow(&mut self.store, Some(Pace::CLOSE), now);
        self.worker = job.map_or(Worker::Idle, Worker::Asked);
    }

    /// Its worker goes on by a step at `now`: what the person is told of changes that didn't go
    /// through.
    fn work(&mut self, now: Timestamp) -> Vec<String> {
        let (worker, setbacks) = match mem::replace(&mut self.worker, Worker::Idle) {
            Worker::Idle => (self.syncing.wake(&mut self.store, now).map_or(Worker::Idle, Worker::Asked), Vec::new()),
            Worker::Asked(job) => (Worker::Answered(run(&mut *self.session, job)), Vec::new()),
            Worker::Answered(done) => {
                let turn = self.syncing.finished(&mut self.store, done, now);
                let setbacks = turn.news.iter().map(|setback| format!("{setback:?}")).collect();
                (turn.job.map_or(Worker::Idle, Worker::Asked), setbacks)
            }
        };
        self.worker = worker;
        if matches!(self.worker, Worker::Idle) {
            assert!(self.syncing.next_wake(&self.store).is_some(), "nothing would wake it: {:?}", self.syncing.state());
        }
        setbacks
    }

    /// The person asks for their calendars now.
    fn refresh(&mut self, now: Timestamp) {
        if let Some(job) = self.syncing.handle(&mut self.store, SyncEvent::Refresh, now) {
            assert!(matches!(self.worker, Worker::Idle), "a job asked for while another is under way");
            self.worker = Worker::Asked(job);
        }
    }

    /// Ore quits, whatever its worker was at, and is opened again.
    fn reopen(&mut self, now: Timestamp) {
        self.worker = Worker::Idle;
        self.store.lose_answers(ACCOUNT, now);
        self.syncing = Syncing::new(ACCOUNT, now);
        self.look(now);
    }

    /// Whether all it had to do is done.
    fn rests(&self) -> bool {
        matches!(self.worker, Worker::Idle)
            && matches!(self.syncing.state(), State::Resting { last: Last::Synced { .. }, .. })
            && self.store.requests_due(ACCOUNT).is_none()
    }

    /// Every event it shows over the months the run changes, with when each happens.
    fn shown(&self) -> Vec<Occurrence> {
        let day = |year, month| date(year, month, 1).to_zoned(zone()).unwrap().timestamp();
        let mut shown = self.store.occurrences(Window::new(day(2026, 11), day(2027, 4)), &zone());
        shown.sort_by_key(|occurrence| (occurrence.id(), occurrence.time.window(&zone()).start));
        shown
    }
}

/// `shown` as the person made it. The order of its guests is nothing the person made: those added to
/// a series and to one of its instances while both wait to go come in the order they went.
fn made(shown: &Occurrence) -> String {
    let event = &shown.event;
    let mut guests: Vec<String> =
        event.attendees.iter().map(|guest| format!("{} {:?}", guest.email, guest.response)).collect();
    guests.sort_unstable();
    let said = (&event.title, &event.location, &event.color, event.availability, event.status);
    format!("{} {} {said:?} {:?} {guests:?}", place(&shown.id()), when(&shown.time), event.reminders)
}

/// `shown`, each as the service has it: as it was made, at the version it is.
fn kept(shown: &[Occurrence]) -> Vec<String> {
    shown.iter().map(|shown| format!("{} {:?}", made(shown), shown.event.etag)).collect()
}

/// `id`, briefly.
fn place(id: &EventId) -> String {
    let start = id.instance.map_or_else(String::new, |start| format!("@{}", start.key()));
    format!("{}/{}{start}", id.calendar.0, id.event)
}

/// `time`, briefly.
fn when(time: &EventTime) -> String {
    match time {
        EventTime::AllDay { start, end } => format!("{start}..{end}"),
        EventTime::Timed { start, end, zone, .. } => format!("{start}..{end} {}", zone.as_deref().unwrap_or("-")),
    }
}

/// What is in only one of `here` and `there`.
fn apart(here: &[String], there: &[String]) -> String {
    let only = |these: &[String], those: &[String], who: &str| -> Vec<String> {
        these.iter().filter(|one| !those.contains(one)).map(|one| format!("only {who}: {one}")).collect()
    };
    [only(here, there, "here"), only(there, here, "there")].concat().join("\n")
}

/// What `intent` asks, briefly.
fn asked(intent: &CalendarIntent) -> String {
    match intent {
        CalendarIntent::Create { event, .. } => {
            let lines = match &event.series {
                Series::Recurring(recurrence) => recurrence.lines.join(" "),
                Series::Single | Series::Instance { .. } => "once".to_owned(),
            };
            format!("make {} {} {lines}", place(&event.id()), when(&event.time))
        }
        CalendarIntent::Update { occurrence, scope, changes, .. } => {
            format!("change {scope:?} {}: {}", place(occurrence), brief(changes))
        }
        CalendarIntent::Move { occurrence, to, changes, .. } => {
            format!("move {} to {}: {}", place(occurrence), to.0, brief(changes))
        }
        CalendarIntent::Delete { occurrence, scope, .. } => format!("delete {scope:?} {}", place(occurrence)),
        CalendarIntent::Respond { target, response, .. } => format!("answer {} {response:?}", place(target)),
        other => format!("{other:?}"),
    }
}

/// What `changes` changes, without what it doesn't.
fn brief(changes: &EventChanges) -> String {
    let said = format!("{changes:?}").replace("EventChanges { ", "").replace(": None }", "");
    said.split(", ").filter(|field| !field.ends_with(": None")).collect::<Vec<_>>().join(", ")
}

struct Run {
    service: Arc<dyn Service>,
    devices: Vec<Device>,
    now: Timestamp,
    /// How many ids and names were drawn.
    drawn: u128,
    /// What happened, in order.
    log: Vec<String>,
    /// The changes that didn't go through, each as the person was told.
    setbacks: Vec<String>,
    /// The events moved to another calendar.
    moved: HashSet<String>,
}

impl Run {
    /// An account whose calendars `service` keeps, and Ore open on `devices` devices that have read it whole.
    fn new(service: Arc<dyn Service>, devices: usize) -> Self {
        let devices = (0..devices).map(|_| Device::new(&service, now())).collect();
        let mut run = Self {
            service,
            devices,
            now: now(),
            drawn: 0,
            log: Vec::new(),
            setbacks: Vec::new(),
            moved: HashSet::new(),
        };
        run.settle();
        run.service.shake(true);
        run
    }

    fn draw(&mut self) -> u128 {
        self.drawn += 1;
        self.drawn
    }

    /// The person changes something on device `on`.
    fn change(&mut self, on: usize, dice: &mut Dice) {
        let shown = self.devices[on].shown();
        let occurrence = (!shown.is_empty()).then(|| dice.one_of(&shown).clone());
        let notify = dice.below(4) == 0;
        let scope = *dice.one_of(&[Scope::ThisEvent, Scope::ThisAndFollowing, Scope::AllEvents]);
        let intent = match (dice.below(12), occurrence) {
            (0, _) => return self.take_back(on),
            (1..=3, _) | (_, None) => {
                let event = self.event(on, dice);
                CalendarIntent::Create { event: Box::new(event), notify }
            }
            (4, Some(shown)) => CalendarIntent::Delete { occurrence: shown.id(), scope, notify },
            (_, Some(shown)) if !shown.event.is_organizer() => {
                let target = if dice.below(2) == 0 { shown.id() } else { shown.id().whole() };
                let response = *dice.one_of(&[Response::Accepted, Response::Tentative, Response::Declined]);
                CalendarIntent::Respond { target, response, comment: None }
            }
            (5 | 6, Some(shown)) => {
                let to = if shown.event.calendar == MINE { SHARED } else { MINE };
                let changes = if dice.below(2) == 0 { self.edit(&shown, scope, dice) } else { EventChanges::default() };
                CalendarIntent::Move { occurrence: shown.id(), seen: None, to, changes, notify }
            }
            (_, Some(shown)) => {
                let changes = self.edit(&shown, scope, dice);
                CalendarIntent::Update { occurrence: shown.id(), seen: None, scope, changes, notify }
            }
        };
        let said = format!("{on} at {}: {}", self.now, asked(&intent));
        if let CalendarIntent::Move { occurrence, .. } = &intent {
            self.moved.insert(occurrence.event.to_string());
        }
        let mut drawn = self.drawn;
        let done = self.devices[on].store.apply(intent, self.now, || {
            drawn += 1;
            drawn
        });
        self.drawn = drawn;
        match done {
            Ok(change) => {
                self.log.push(said);
                self.devices[on].last = Some(change);
            }
            Err(why) => self.log.push(format!("{said}, which changes nothing: {why}")),
        }
    }

    /// The person takes the last change on device `on` back.
    fn take_back(&mut self, on: usize) {
        let device = &mut self.devices[on];
        if let Some(change) = device.last.take() {
            let undone = device.store.undo(&change, self.now);
            self.log.push(format!("{on}: {:?} taken back: {undone:?}", change.notice));
        }
    }

    /// A new event, once or in a series.
    fn event(&mut self, on: usize, dice: &mut Dice) -> Event {
        let calendar = *dice.one_of(&[MINE, SHARED]);
        let calendar = self.devices[on].store.calendar(calendar).unwrap().clone();
        let day = date(2026, 12, 7).checked_add(Span::new().days(i64::try_from(dice.below(21)).unwrap())).unwrap();
        let zone = *dice.one_of(&ZONES);
        let start = day.at(i8::try_from(dice.below(24)).unwrap(), 30, 0, 0).in_tz(zone).unwrap().timestamp();
        let hours = |hours: usize| SignedDuration::from_hours(i64::try_from(hours).unwrap());
        let time = match dice.below(4) {
            0 => EventTime::day(day),
            _ => EventTime::timed(start, start + hours(dice.below(4)), Some(zone)),
        };
        let until = if time.is_all_day() { "20270110" } else { "20270110T165959Z" };
        let repeats = match dice.below(5) {
            0 => Some("RRULE:FREQ=WEEKLY".to_owned()),
            1 => Some("RRULE:FREQ=DAILY;INTERVAL=3;COUNT=6".to_owned()),
            2 => Some(format!("RRULE:FREQ=WEEKLY;UNTIL={until}")),
            _ => None,
        };
        let mut event = new_event(&calendar, time, &mut || self.draw());
        event.title = format!("Made {}", self.drawn);
        if let Some(rule) = repeats {
            event.series = Series::Recurring(Recurrence { lines: vec![rule] });
        }
        event
    }

    /// An edit to the event `shown`, or as much of its series as `scope` says.
    fn edit(&mut self, shown: &Occurrence, scope: Scope, dice: &mut Dice) -> EventChanges {
        let name = format!("Edited {}", self.draw());
        let repeats = ["RRULE:FREQ=WEEKLY", "RRULE:FREQ=DAILY;COUNT=4"].map(str::to_owned);
        let whole = shown.instance.is_none() || scope == Scope::AllEvents;
        let same = EventChanges::default();
        match dice.below(10) {
            0 | 1 => EventChanges { title: Some(name), ..same },
            2 => EventChanges { location: Some(name), ..same },
            3 | 4 => EventChanges { time: Some(moved(&shown.time, dice)), ..same },
            5 => EventChanges { time: Some(other_kind(&shown.time)), ..same },
            6 => {
                let color = dice.one_of(&[ColorChange::Calendar, ColorChange::Palette("11".into())]).clone();
                EventChanges { color: Some(color), ..same }
            }
            7 => {
                let own = Reminders::Own(vec![Reminder::popup(30)]);
                EventChanges { reminders: Some(dice.one_of(&[own, Reminders::CalendarDefault]).clone()), ..same }
            }
            8 if whole => {
                let lines = vec![dice.one_of(&repeats).clone()];
                let repeats = RecurrenceChange::Repeats(Recurrence { lines });
                EventChanges { recurrence: Some(dice.one_of(&[repeats, RecurrenceChange::Once]).clone()), ..same }
            }
            _ => {
                let added = vec![Attendee::new(format!("guest{}@example.com", self.drawn))];
                EventChanges { guests: Some(GuestChanges { added, ..GuestChanges::default() }), ..same }
            }
        }
    }

    /// Device `on` goes on by a step.
    fn work(&mut self, on: usize) {
        let told = self.devices[on].work(self.now);
        for setback in told {
            self.log.push(format!("{on}: told of {setback}"));
            self.setbacks.push(setback);
        }
    }

    /// Everything to be done is, on every device, until each has heard of all the others did: the
    /// last time round, none of them has anything to hand over.
    fn settle(&mut self) {
        self.service.shake(false);
        for _ in 0..40 {
            let done = self.devices.iter().all(|one| one.rests() && one.store.failed_requests().next().is_none());
            for on in 0..self.devices.len() {
                self.catch_up(on);
            }
            if done {
                return;
            }
        }
        panic!("there is always something more to hand over");
    }

    /// Device `on` hands over and reads all there is, a change turned down for what another device
    /// did let go.
    fn catch_up(&mut self, on: usize) {
        let store = &mut self.devices[on].store;
        let refused: Vec<RequestId> = store.failed_requests().map(|request| request.id).collect();
        for request in refused {
            store.discard(request);
        }
        self.devices[on].refresh(self.now);
        let mut steps = 0;
        while !self.devices[on].rests() {
            steps += 1;
            assert!(steps < 2_000, "it never rests: {:?}", self.devices[on].syncing.state());
            if matches!(self.devices[on].worker, Worker::Idle) {
                let device = &self.devices[on];
                self.now = self.now.max(device.syncing.next_wake(&device.store).unwrap());
            }
            self.work(on);
        }
    }

    /// What a device that reads the account for the first time shows.
    fn afresh(&self) -> Vec<Occurrence> {
        let mut device = Device::new(&self.service, self.now);
        while !device.rests() {
            device.work(self.now);
        }
        assert!(matches!(device.store.listing(MINE), Some(Listing::Read { .. })));
        device.shown()
    }

    fn history(&self, seed: u64) -> String {
        format!("seed {seed}:\n{}", self.log.join("\n"))
    }
}

/// `time` some hours or days later or earlier.
fn moved(time: &EventTime, dice: &mut Dice) -> EventTime {
    let by = i64::try_from(dice.below(9)).unwrap() - 4;
    match time.clone() {
        EventTime::AllDay { start, end } => {
            let days = Span::new().days(by);
            EventTime::AllDay { start: start.checked_add(days).unwrap(), end: end.checked_add(days).unwrap() }
        }
        EventTime::Timed { start, end, zone, end_zone } => {
            let by = SignedDuration::from_hours(by * dice.one_of(&[1, 24]));
            EventTime::Timed { start: start + by, end: end + by, zone, end_zone }
        }
    }
}

/// The day `time` starts on when it is a time of day, a time of day on it when it is a day.
fn other_kind(time: &EventTime) -> EventTime {
    match time {
        EventTime::AllDay { start, .. } => {
            let start = start.at(9, 0, 0, 0).in_tz(ZONES[0]).unwrap().timestamp();
            EventTime::timed(start, start + SignedDuration::from_hours(1), Some(ZONES[0]))
        }
        EventTime::Timed { start, zone, .. } => {
            EventTime::day(start.in_tz(zone.as_deref().unwrap_or(ZONES[0])).unwrap().date())
        }
    }
}

/// Plays a run of `steps` steps from each of `seeds`, on `devices` devices whose calendars the
/// service `keeper` gives keeps.
fn play(seeds: RangeInclusive<u64>, steps: usize, devices: usize, keeper: impl Fn(u64) -> Arc<dyn Service>) {
    for seed in seeds {
        play_one(seed, steps, devices, keeper(seed));
    }
}

/// Plays the run drawn from `seed`.
fn play_one(seed: u64, steps: usize, devices: usize, service: Arc<dyn Service>) {
    let mut dice = Dice::of(seed);
    let mut run = Run::new(service, devices);
    for _ in 0..steps {
        let on = dice.below(devices);
        match dice.below(16) {
            0..=2 => run.change(on, &mut dice),
            3 | 4 => run.now += SignedDuration::from_secs(1 + i64::try_from(dice.below(40)).unwrap()),
            5 if dice.below(4) == 0 => run.service.forget_tokens(),
            6 if dice.below(4) == 0 => {
                run.log.push(format!("{on}: Ore quits and opens again"));
                run.devices[on].reopen(run.now);
            }
            7 if dice.below(3) == 0 => run.devices[on].refresh(run.now),
            _ => run.work(on),
        }
    }
    let before = run.devices[0].shown();
    run.settle();
    let afresh = run.afresh();
    for device in &run.devices {
        assert_eq!(device.store.failed_requests().count(), 0, "{}", run.history(seed));
        let (here, there) = (kept(&device.shown()), kept(&afresh));
        assert!(here == there, "{}\nin the end, here and afresh there:\n{}", run.history(seed), apart(&here, &there));
    }
    if devices == 1 {
        assert!(run.setbacks.is_empty(), "{}", run.history(seed));
        // One whose move went through with the answer lost shows nowhere from the read of the calendar
        // it left to that of the one it is on.
        let showed = |event: &str| before.iter().any(|one| one.id().event == event.into());
        let mut after = run.devices[0].shown();
        after.retain(|one| showed(&one.id().event) || !run.moved.contains(&*one.id().event));
        let [after, before] = [&after, &before].map(|shown| shown.iter().map(made).collect::<Vec<_>>());
        let apart = apart(&after, &before);
        assert!(after == before, "{}\nin the end here, and as it was made there:\n{apart}", run.history(seed));
    }
}

#[test]
fn what_the_person_changes_is_saved_as_they_saw_it_however_the_way_fails() {
    play(1..=60, 80, 1, google);
}

#[test]
fn two_devices_changing_the_same_calendars_end_up_showing_the_same() {
    play(1..=40, 120, 2, google);
}

#[test]
fn the_demos_calendars_keep_what_the_person_changes_as_they_saw_it() {
    play(1..=60, 80, 1, |_| demo());
}
