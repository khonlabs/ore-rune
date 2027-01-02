//! The calendar in a window of its own, beside its sidebar: a host keeping one account's
//! calendars, read in UTC around Wednesday 9 December 2026, for the views' tests; and the
//! calendar's clock.

use std::cell::Cell;
use std::collections::BTreeMap;

use jiff::civil::{Date, Weekday, date};
use jiff::tz::TimeZone;
use ore_calendar::calendar::{AccessRole, Calendar, Palette, Swatch};
use ore_calendar::event::{Attendee, Event, EventId, Kind as EventKind, Person, Response, WorkPlace};
use ore_calendar::intent::IntentError;
use ore_calendar::store::{CalendarList, EventPage};
use ore_calendar::time::{EventTime, zone_named};
use ore_core::Provider;
use ore_core::people::{Met, People};
use ore_ui::keys::Keymap;
use ore_ui::{Contrast, PaneStyle, Theme};
use rune::memo::MemoVerifyMode;
use rune::{Cx, Env, Runtime, WheelEvent, col, row};

use super::*;

pub(crate) const ACCOUNT: AccountId = AccountId(1);
/// The account's own calendar, its team's, the holidays it can only read, and an old project's
/// it hid from the list.
pub(crate) const OWN: CalendarId = CalendarId(1);
pub(crate) const TEAM: CalendarId = CalendarId(2);
pub(crate) const HOLIDAYS: CalendarId = CalendarId(3);
pub(crate) const ARCHIVE: CalendarId = CalendarId(4);

/// Weeks from Monday, weekends shown.
pub(crate) const MONDAY_WEEKS: Weeks = Weeks { first: Weekday::Monday, weekends: true };

/// The sidebar's width, as the window gives it.
const SIDEBAR: f32 = 260.0;

pub(crate) struct Host {
    pub theme: Theme,
    pub dark: bool,
    pub store: CalendarStore,
    pub half: CalendarHalf,
    pub choices: CalendarChoices,
    /// The keys the person changed.
    pub keymap: Keymap,
    pub accounts: Vec<Account>,
    pub statuses: BTreeMap<AccountId, Status>,
    pub unread: BTreeMap<CalendarId, ServerError>,
    /// The views kept for the calendar to open in next time.
    pub kept: Vec<Kind>,
    /// The accounts the person was asked to sign in to again.
    pub signing_in: Vec<AccountId>,
    /// The last search each account's calendar service was asked for, and how it stands.
    pub searches: BTreeMap<AccountId, (Vec<String>, Searched)>,
    /// How many times the calendar services were asked what changed.
    pub refreshed: usize,
    /// The links opened, in order.
    pub opened: Vec<Href>,
    /// The messages the person set out to write, in order.
    pub written: Vec<Prefill>,
    /// The random numbers drawn so far: each is the next, 1 first.
    pub drawn: Cell<u128>,
    /// Whom the account exchanges mail with, as often as each was met.
    pub correspondents: Vec<Address>,
    /// The calendars each account's service was asked to add, by their IDs, in order.
    pub added: Vec<(AccountId, String)>,
    /// When people are busy, as each account's service was asked, in order.
    pub asked_busy: Vec<(AccountId, BusyQuery)>,
    /// The changes refused, in order: a test that makes one takes them, or its window says so as
    /// it closes.
    pub refused: Vec<IntentError>,
}

impl Drop for Host {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            assert!(self.refused.is_empty(), "changes were refused: {:?}", self.refused);
        }
    }
}

impl CalendarHost for Host {
    fn calendars(&self) -> &CalendarStore {
        &self.store
    }

    fn calendar_half(&self) -> &CalendarHalf {
        &self.half
    }

    fn calendar_half_mut(&mut self) -> &mut CalendarHalf {
        &mut self.half
    }

    fn calendar_choices(&self) -> &CalendarChoices {
        &self.choices
    }

    fn keyboard(&self) -> Keyboard<'_> {
        Keyboard { keymap: &self.keymap, single_keys: true }
    }

    /// As the app does, with no languages for the system's weeks to follow: they start on Monday.
    fn make_calendar_choice(&mut self, choice: CalendarChoice) {
        self.choices.apply(choice);
        let weeks = Weeks { first: self.choices.week_start.weekday(&[]), weekends: self.choices.weekends };
        self.half.browsing_mut().set_weeks(weeks);
    }

    fn keep_view(&mut self, kind: Kind) {
        self.kept.push(kind);
    }

    fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    fn calendar_status(&self, account: AccountId) -> Option<Status> {
        self.statuses.get(&account).cloned()
    }

    fn unread_calendar(&self, id: CalendarId) -> Option<ServerError> {
        self.unread.get(&id).cloned()
    }

    /// One more than the last, for ids a test can name.
    fn random(&self) -> u128 {
        self.drawn.set(self.drawn.get() + 1);
        self.drawn.get()
    }

    /// As the app does: what the calendar holds of what has gone is put away after the change, and
    /// a change refused is noted, for the person to be told.
    fn change_calendars(&mut self, intent: CalendarIntent) -> bool {
        match self.store.apply(intent, now(), || 1) {
            Ok(change) => {
                crate::follow_change(self, &change);
                true
            }
            Err(IntentError::Unchanged) => true,
            Err(err) => {
                self.refused.push(err);
                false
            }
        }
    }

    fn retry_change(&mut self, request: RequestId) {
        self.store.retry(request, now());
    }

    fn discard_change(&mut self, request: RequestId, _: &mut Tx) {
        self.store.discard(request);
        crate::follow(self);
    }

    fn reconnect(&mut self, account: AccountId) {
        self.signing_in.push(account);
    }

    /// As the app does: an account whose calendars are kept in step has a service to ask.
    fn can_refresh_services(&self) -> bool {
        !self.statuses.is_empty()
    }

    fn refresh_services(&mut self) -> bool {
        self.refreshed += usize::from(self.can_refresh_services());
        self.can_refresh_services()
    }

    /// As the app does, for each account whose calendars are kept in step: they search until a
    /// test says how it went.
    fn search_services(&mut self, words: &[String]) {
        for account in self.statuses.keys() {
            self.searches.insert(*account, (words.to_vec(), Searched::Searching));
        }
    }

    fn services_searched(&self, words: &[String]) -> Vec<(AccountId, Option<Searched>)> {
        let searched = |account| {
            let (asked, searched) = self.searches.get(account)?;
            (asked == words).then(|| searched.clone())
        };
        self.statuses.keys().map(|account| (*account, searched(account))).collect()
    }

    fn open_link(&mut self, href: &Href, _: &mut Tx) {
        self.opened.push(href.clone());
    }

    fn write(&mut self, prefill: Prefill) {
        self.written.push(prefill);
    }

    /// As the app does, with the correspondents for its mail.
    fn people_matching(&self, typed: &str, limit: usize) -> Vec<Address> {
        let mut people = People::default();
        self.store.meet_guests(&mut people);
        for person in &self.correspondents {
            people.meet(&person.name, &person.email, Met::InMail);
        }
        people.forget(|email| self.accounts.iter().any(|account| account.owns(email) || account.can_send_from(email)));
        people.matching(typed, limit)
    }

    /// As the app does: the service is asked, and answers once a test says how it went.
    fn add_calendar(&mut self, account: AccountId, remote: String) {
        self.added.push((account, remote));
    }

    /// As the app does: the service is asked, and answers once a test says what it said.
    fn find_busy(&mut self, account: AccountId, query: BusyQuery) {
        self.asked_busy.push((account, query));
    }
}

/// 10:30 on Wednesday 9 December 2026, in UTC: the zone the tests read the calendar in.
pub(crate) fn now() -> Timestamp {
    "2026-12-09T10:30:00Z".parse().unwrap()
}

pub(crate) fn today() -> Date {
    date(2026, 12, 9)
}

pub(crate) fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

/// An event `remote` on `calendar` from `start` to `end`, titled as it is named.
pub(crate) fn meeting(calendar: CalendarId, remote: &str, start: &str, end: &str) -> Event {
    let time = EventTime::timed(at(start), at(end), Some("UTC"));
    Event { title: remote.to_owned(), ..Event::new(calendar, remote, time) }
}

/// An event `remote` on `calendar` over the whole days from `first` to `last`.
pub(crate) fn all_day(calendar: CalendarId, remote: &str, first: Date, last: Date) -> Event {
    let time = EventTime::AllDay { start: first, end: last.tomorrow().unwrap() };
    Event { title: remote.to_owned(), ..Event::new(calendar, remote, time) }
}

/// `event` as an invitation from Ploy, which the account answered `response`.
pub(crate) fn invited(event: Event, response: Response) -> Event {
    let organizer = Person { email: Some("ploy@ore.example".into()), name: Some("Ploy".into()), is_self: false };
    let me = Attendee {
        email: "nok@ore.example".into(),
        name: None,
        response,
        optional: false,
        resource: false,
        is_self: true,
        organizer: false,
        comment: None,
        additional_guests: 0,
    };
    Event { organizer: Some(organizer), attendees: vec![me], ..event }
}

/// The account works at `place` on `day`.
pub(crate) fn works(place: WorkPlace, day: Date) -> Event {
    Event { kind: EventKind::WorkingLocation(place), ..all_day(OWN, &format!("works-{day}"), day, day) }
}

/// The account's calendars and their events:
/// - its own: Standup on Tuesday at 09:00, Design review on Wednesday at 14:00 (declined), Late
///   call on Friday from 23:00 past midnight, a day at the office on Monday;
/// - the team's: the Offsite over Thursday and Friday;
/// - the holidays, read only: New Year's Day;
/// - the old project's, hidden from the list: Retro on Wednesday.
pub(crate) fn store() -> CalendarStore {
    let mut store = CalendarStore::new();
    let calendar = |remote: &str, summary: &str, access: AccessRole, background: &str| Calendar {
        access,
        background: Some(background.to_owned()),
        ..Calendar::new(CalendarId(0), ACCOUNT, remote, summary)
    };
    let calendars = vec![
        Calendar { primary: true, ..calendar("nok@ore.example", "nok@ore.example", AccessRole::Owner, "#9fe1e7") },
        calendar("team", "Team", AccessRole::Writer, "#7bd148"),
        calendar("holidays", "Holidays in Thailand", AccessRole::Reader, "#f83a22"),
        Calendar { hidden: true, selected: false, ..calendar("archive", "Old project", AccessRole::Owner, "#cabdbf") },
    ];
    store.apply_calendar_list(
        ACCOUNT,
        CalendarList { calendars, removed: Vec::new(), complete: true, token: Some("list".to_owned()) },
    );
    for (id, remote) in [(OWN, "nok@ore.example"), (TEAM, "team"), (HOLIDAYS, "holidays"), (ARCHIVE, "archive")] {
        assert_eq!(store.calendar_named(ACCOUNT, remote).map(|calendar| calendar.id), Some(id));
    }
    let palette = Swatch { background: "#dc2127".to_owned(), foreground: "#1d1d1d".to_owned() };
    store.set_palette(ACCOUNT, Palette { events: BTreeMap::from([("11".to_owned(), palette)]), ..Palette::default() });
    let own = vec![
        meeting(OWN, "Standup", "2026-12-08T09:00:00Z", "2026-12-08T09:15:00Z"),
        invited(meeting(OWN, "Design review", "2026-12-09T14:00:00Z", "2026-12-09T15:00:00Z"), Response::Declined),
        meeting(OWN, "Late call", "2026-12-11T23:00:00Z", "2026-12-12T01:00:00Z"),
        works(WorkPlace::Office { label: Some("Bangkok HQ".to_owned()) }, date(2026, 12, 7)),
    ];
    let pages = [
        (OWN, own),
        (TEAM, vec![all_day(TEAM, "Offsite", date(2026, 12, 10), date(2026, 12, 11))]),
        (HOLIDAYS, vec![all_day(HOLIDAYS, "New Year’s Day", date(2027, 1, 1), date(2027, 1, 1))]),
        (ARCHIVE, vec![meeting(ARCHIVE, "Retro", "2026-12-09T16:00:00Z", "2026-12-09T17:00:00Z")]),
    ];
    for (calendar, events) in pages {
        store.apply_events(EventPage { calendar, events, removed: Vec::new(), listing: None });
    }
    store
}

pub(crate) fn account() -> Account {
    Account::new(ACCOUNT, Provider::Gmail, "nok@ore.example", "Nok")
}

pub(crate) fn host(kind: Kind) -> Host {
    Host {
        theme: Theme::ore(),
        dark: false,
        store: store(),
        half: CalendarHalf::new(kind, now(), TimeZone::UTC, MONDAY_WEEKS),
        choices: CalendarChoices::DEFAULT,
        keymap: Keymap::default(),
        accounts: vec![account()],
        statuses: BTreeMap::from([(ACCOUNT, Status::Updated(Some(now())))]),
        unread: BTreeMap::new(),
        kept: Vec::new(),
        signing_in: Vec::new(),
        searches: BTreeMap::new(),
        refreshed: 0,
        opened: Vec::new(),
        written: Vec::new(),
        drawn: Cell::new(0),
        correspondents: correspondents(),
        added: Vec::new(),
        asked_busy: Vec::new(),
        refused: Vec::new(),
    }
}

/// Whom the account exchanges mail with: Ploy, who invites it to events, Anan most often, Pim,
/// and the account itself.
pub(crate) fn correspondents() -> Vec<Address> {
    vec![
        Address::new("Anan Wong", "anan@ore.example"),
        Address::new("Anan Wong", "anan@ore.example"),
        Address::new("Ploy Srisuk", "ploy@ore.example"),
        Address::new("Pim", "pim@ore.example"),
        Address::new("Nok", "nok@ore.example"),
    ]
}

/// The sidebar beside the page, and what the calendar lays over them.
fn view(host: &Host, cx: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(host.dark, Contrast::of(cx), PaneStyle::Separate);
    let mut layer = Vec::new();
    let footer = sidebar::add_calendar::button(host, scheme);
    let side = col().w(SIDEBAR).h_full().child(sidebar::view(host, scheme, footer, &mut layer));
    let page = col().grow(1.0).min_w(0.0).h_full().child(super::view(host, scheme, &mut layer));
    overlays(host, scheme, &mut layer);
    rune_kit::root(row().w_full().h_full().child(side).child(page), layer)
}

pub(crate) fn window(host: Host) -> Runtime<Host> {
    let mut rt = Runtime::new(host, view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
    // What a memo keeps is drawn again each time, and has to come out the same.
    rt.verify_memos(MemoVerifyMode::Strict { every: 1 });
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

pub(crate) fn settle(rt: &mut Runtime<Host>) {
    rt.frame(1.0 / 60.0);
    rt.frame(1.0);
}

/// How many frames so far drew what the window shows again, rather than only moving it or nothing.
pub(crate) fn painted(rt: &Runtime<Host>) -> u64 {
    rt.core().fast_path_paint_keep_snapshot().frames_built
}

pub(crate) fn click(rt: &mut Runtime<Host>, key: &str) {
    assert!(rt.find(key).is_some(), "{key} is shown");
    rt.click(key);
    settle(rt);
}

pub(crate) fn texts(rt: &Runtime<Host>) -> Vec<String> {
    rt.elements().into_iter().filter(|element| !element.exiting).filter_map(|element| element.text).collect()
}

pub(crate) fn shows(rt: &Runtime<Host>, text: &str) -> bool {
    texts(rt).iter().any(|shown| shown == text)
}

pub(crate) fn shown(rt: &Runtime<Host>, key: &str) -> bool {
    rt.elements().into_iter().any(|element| !element.exiting && element.key.as_deref() == Some(key))
}

/// How far `ink` stands out from `on`, as WCAG counts it.
pub(crate) fn contrast(ink: rune::Color, on: rune::Color) -> f32 {
    let (ink, on) = (ink.luminance(), on.luminance());
    (ink.max(on) + 0.05) / (ink.min(on) + 0.05)
}

/// Turns a mouse's wheel `notches` on over the corner of the element keyed `key`, up when negative,
/// each once the last has come to rest.
pub(crate) fn turn_wheel(rt: &mut Runtime<Host>, key: &str, notches: i32) {
    let [x, y, ..] = element(rt, key).rect;
    for _ in 0..notches.abs() {
        rt.wheel_event(notch(x + 10.0, y + 10.0, -notches.signum() as f32));
        settle(rt);
        // Where it rests, the page follows it.
        rt.frame(1.0 / 60.0);
    }
}

/// `ticks` of a mouse's wheel at (`x`, `y`), positive moving the page down, back towards its start.
pub(crate) fn notch(x: f32, y: f32, ticks: f32) -> WheelEvent {
    let mut notch = WheelEvent::new(0.0, 100.0 * ticks);
    (notch.x, notch.y, notch.notch, notch.ticks) = (x, y, true, Some(ticks));
    notch
}

/// Presses at `from` and carries the pointer `by` points, not letting go yet.
pub(crate) fn carry(rt: &mut Runtime<Host>, (x, y): (f32, f32), [dx, dy]: [f32; 2]) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + dx / 2.0, y + dy / 2.0);
    rt.pointer_move(x + dx, y + dy);
    settle(rt);
}

/// Lets go of what was pressed at `from`, `by` points on from there.
pub(crate) fn let_go(rt: &mut Runtime<Host>, (x, y): (f32, f32), [dx, dy]: [f32; 2]) {
    rt.pointer_up(x + dx, y + dy);
    settle(rt);
}

/// When event `id` is now.
pub(crate) fn time_of(rt: &Runtime<Host>, id: &EventId) -> EventTime {
    rt.state.store.occurrence(id).unwrap_or_else(|| panic!("{id:?} is in the calendar")).time
}

/// The element keyed `key`, as the window last drew it.
pub(crate) fn element(rt: &Runtime<Host>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is shown"))
}

#[test]
fn the_clock_is_kept_to_the_minute_and_the_next_one_is_when_it_moves() {
    let mut half = CalendarHalf::new(Kind::Week, at("2026-12-09T10:30:42Z"), TimeZone::UTC, MONDAY_WEEKS);
    assert_eq!(half.now(), now());
    assert_eq!(half.next_minute(), at("2026-12-09T10:31:00Z"));
    assert!(!half.keep_time(at("2026-12-09T10:30:59Z"), TimeZone::UTC), "the same minute draws the same");
    assert!(half.keep_time(at("2026-12-09T10:31:00Z"), TimeZone::UTC));
    assert_eq!(half.browsing().today(), today());
}

#[test]
fn a_new_day_or_zone_moves_today() {
    let mut half = CalendarHalf::new(Kind::Week, now(), TimeZone::UTC, MONDAY_WEEKS);
    assert!(half.keep_time(at("2026-12-10T00:00:00Z"), TimeZone::UTC));
    assert_eq!(half.browsing().today(), date(2026, 12, 10));

    let bangkok = zone_named("Asia/Bangkok").unwrap();
    assert!(half.keep_time(at("2026-12-10T00:00:00Z"), bangkok.clone()), "another zone is drawn differently");
    assert_eq!(half.zone().iana_name(), bangkok.iana_name());
    assert_eq!(half.browsing().today(), date(2026, 12, 10));
    assert!(half.keep_time(at("2026-12-10T18:00:00Z"), bangkok));
    assert_eq!(half.browsing().today(), date(2026, 12, 11), "01:00 the next day in Bangkok");
}

#[test]
fn the_window_shows_the_week_beside_its_sidebar() {
    let rt = window(host(Kind::Week));
    for key in ["mini-month", "time-grid", "day-headers", "all-day"] {
        assert!(shown(&rt, key), "{key}");
    }
    for title in ["December 2026", "nok@ore.example", "Team", "Holidays in Thailand", "Standup", "Offsite"] {
        assert!(shows(&rt, title), "{title}: {:?}", texts(&rt));
    }
}

#[test]
fn revealing_an_event_ends_the_search_and_keeps_the_view_it_turns_to() {
    let mut rt = window(host(Kind::Month));
    rt.update(|host, _| host.half.search_for("late"));
    settle(&mut rt);
    let late = EventId { calendar: OWN, event: "Late call".into(), instance: None };
    rt.update(|host, _| reveal_event(host, late.clone()));
    settle(&mut rt);
    let half = &rt.state.half;
    assert!(!half.is_searching());
    assert_eq!(half.browsing().kind(), Kind::Day, "the month gives way to the day");
    assert_eq!(half.browsing().page().first(), date(2026, 12, 11));
    assert_eq!(half.browsing().details(), Some(&late));
    assert_eq!(rt.state.kept, [Kind::Day], "kept for the next time the calendar opens");

    let gone = EventId { calendar: OWN, event: "Nothing".into(), instance: None };
    rt.update(|host, _| reveal_event(host, gone));
    settle(&mut rt);
    assert_eq!(rt.state.half.browsing().details(), Some(&late), "an event gone changes nothing");
}
