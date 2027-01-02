//! Invitations read from the messages the reader shows: on a worker, where they stand on the
//! calendars, the accounts awaited, what is let go; then the card in a window, answered.

use std::sync::{Arc, mpsc};
use std::time::Duration;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ore_calendar::store::{CalendarList, EventPage};
use ore_calendar::{AccessRole, Attendee, Calendar, CalendarId, CalendarStore, Event, EventTime, Person, Response};
use ore_core::{AccountId, MailboxRole, MessageId, Scope};
use ore_ui::format;
use rune::Runtime;

use super::*;
use crate::app::App;
use crate::app::disk::{Disk, Source};
use crate::app::sync::demo::{self, SPRINT_REVIEW};
use crate::testing::{reading, settle, texts, window};

const ACCOUNT: AccountId = ore_core::fixture::PERSONAL;
const MESSAGE: MessageId = MessageId(1);
const ME: &str = "ploy@ore.example";
/// The person's own calendar: the first the store lists.
const OWN: CalendarId = CalendarId(1);
const UID: &str = "offsite@ore.example";

/// Mika's invitation to the offsite, at 10:00 on Tuesday 8 December 2026 written without a zone.
const OFFSITE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\n\
                       UID:offsite@ore.example\r\nDTSTART:20261208T100000\r\nDTEND:20261208T110000\r\n\
                       SUMMARY:Offsite\r\nORGANIZER;CN=Mika:mailto:mika@ore.example\r\n\
                       ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:ploy@ore.example\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

fn bangkok() -> TimeZone {
    TimeZone::get("Asia/Bangkok").unwrap()
}

/// The invitations, a disk in memory they ask for files, and the channel their worker wakes.
struct Setup {
    invitations: Invitations,
    disk: Disk,
    calendars: CalendarStore,
    zone: TimeZone,
    woken: mpsc::Receiver<()>,
}

fn setup() -> Setup {
    let wake = Wake::default();
    let (woke, woken) = mpsc::channel();
    // Once a test is over, nobody listens.
    wake.set(Arc::new(move || woke.send(()).unwrap_or(())));
    let mut calendars = CalendarStore::new();
    let own = Calendar { primary: true, access: AccessRole::Owner, ..Calendar::new(CalendarId(0), ACCOUNT, ME, ME) };
    calendars.apply_calendar_list(
        ACCOUNT,
        CalendarList { calendars: vec![own], removed: Vec::new(), complete: true, token: None },
    );
    Setup {
        invitations: Invitations::new(bangkok(), wake.clone()),
        disk: Disk::start(Source::Memory, wake),
        calendars,
        zone: bangkok(),
        woken,
    }
}

/// The offsite on the person's calendar, as Mika's invitation put it there.
fn offsite_copy() -> Event {
    let start: Timestamp = "2026-12-08T03:00:00Z".parse().unwrap();
    let time = EventTime::timed(start, start + SignedDuration::from_hours(1), Some("Asia/Bangkok"));
    let mika = Person { email: Some("mika@ore.example".into()), name: None, is_self: false };
    Event {
        uid: Some(UID.into()),
        title: "Offsite".to_owned(),
        organizer: Some(mika),
        attendees: vec![Attendee { is_self: true, ..Attendee::new(ME) }],
        ..Event::new(OWN, "offsite", time)
    }
}

impl Setup {
    /// What the window does each frame, the message shown when `shown`.
    fn refresh(&mut self, shown: bool) -> bool {
        let wanted: Vec<Wanted> =
            shown.then(|| Wanted { message: MESSAGE, account: ACCOUNT, part: "2".to_owned() }).into_iter().collect();
        self.invitations.refresh(&mut self.disk, &wanted, &self.calendars, &self.zone, |_| false)
    }

    /// Shows the message, and hands over its calendar file as the disk would, `bytes`.
    fn arrive(&mut self, bytes: Option<&[u8]>) {
        self.refresh(true);
        self.invitations.arrived(MESSAGE, bytes.map(Arc::from), &self.calendars);
    }

    /// Refreshes until every invitation asked for is read, as the window does each time it's woken.
    fn settle(&mut self) {
        loop {
            self.refresh(true);
            if self.invitations.is_settled() {
                return;
            }
            self.woken.recv_timeout(Duration::from_secs(10)).expect("a worker's read wakes the window");
        }
    }

    fn put(&mut self, events: Vec<Event>) {
        self.calendars.apply_events(EventPage { calendar: OWN, events, removed: Vec::new(), listing: None });
    }

    fn on_calendar(&self) -> Option<OnCalendar> {
        self.invitations.invited(MESSAGE).map(|invited| invited.standing.event.clone())
    }
}

#[test]
fn an_invitation_is_read_off_the_window_and_stands_where_the_calendars_have_it() {
    let mut setup = setup();
    setup.put(vec![offsite_copy()]);
    setup.arrive(Some(OFFSITE.as_bytes()));
    assert!(!setup.invitations.is_settled(), "being read on a worker");
    assert!(setup.invitations.invited(MESSAGE).is_none());
    setup.settle();

    let invited = setup.invitations.invited(MESSAGE).expect("it shows");
    assert_eq!(invited.invitation.title, "Offsite");
    let start = invited.invitation.time.window(&TimeZone::UTC).start;
    assert_eq!(start, "2026-12-08T03:00:00Z".parse().unwrap(), "a time without a zone is the person's");
    let target = ore_calendar::EventId { calendar: OWN, event: "offsite".into(), instance: None };
    assert_eq!(setup.on_calendar(), Some(OnCalendar::Answerable { answer: Response::NeedsAction, target }));
    assert_eq!(setup.invitations.take_awaited(), [], "its calendar shows it");
}

#[test]
fn one_the_calendars_dont_show_awaits_its_account_once_and_stands_anew_when_they_change() {
    let mut setup = setup();
    setup.arrive(Some(OFFSITE.as_bytes()));
    setup.settle();
    assert_eq!(setup.on_calendar(), Some(OnCalendar::Missing));
    assert_eq!(setup.invitations.take_awaited(), [ACCOUNT], "its calendars are read again");
    assert_eq!(setup.invitations.take_awaited(), [], "once");

    assert!(!setup.refresh(true), "nothing changed");
    setup.put(vec![offsite_copy()]);
    assert!(setup.refresh(true), "the calendars now show it");
    assert!(matches!(setup.on_calendar(), Some(OnCalendar::Answerable { .. })));
    assert_eq!(setup.invitations.take_awaited(), []);
}

#[test]
fn one_the_calendars_show_at_another_time_awaits_its_account_and_says_when_that_is() {
    let mut setup = setup();
    let start: Timestamp = "2026-12-09T07:00:00Z".parse().unwrap();
    let wednesday = EventTime::timed(start, start + SignedDuration::from_hours(1), Some("Asia/Bangkok"));
    setup.put(vec![Event { time: wednesday.clone(), ..offsite_copy() }]);
    setup.arrive(Some(OFFSITE.as_bytes()));
    setup.settle();
    let moved = |setup: &Setup| setup.invitations.invited(MESSAGE).unwrap().standing.moved.clone();
    assert_eq!(moved(&setup), Some(wednesday));
    assert_eq!(setup.invitations.take_awaited(), [ACCOUNT], "the mail may be the newer of the two");

    setup.put(vec![offsite_copy()]);
    assert!(setup.refresh(true));
    assert_eq!(moved(&setup), None, "the calendar caught up");
}

#[test]
fn a_cancellation_awaits_nothing() {
    let mut setup = setup();
    let cancelled = OFFSITE.replace("METHOD:REQUEST", "METHOD:CANCEL");
    setup.arrive(Some(cancelled.as_bytes()));
    setup.settle();
    assert!(setup.invitations.invited(MESSAGE).unwrap().invitation.cancelled);
    assert_eq!(setup.invitations.take_awaited(), [], "there is nothing to come to");
}

#[test]
fn a_file_not_here_or_without_an_invitation_shows_nothing() {
    let mut setup = setup();
    setup.arrive(None);
    assert!(setup.invitations.is_settled());
    assert!(setup.invitations.invited(MESSAGE).is_none());

    let mut setup = self::setup();
    setup.arrive(Some(b"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n"));
    setup.settle();
    assert!(setup.invitations.invited(MESSAGE).is_none());
    assert_eq!(setup.invitations.take_awaited(), []);
}

#[test]
fn what_the_reader_no_longer_shows_or_keeps_is_let_go() {
    let mut setup = setup();
    setup.arrive(Some(OFFSITE.as_bytes()));
    setup.settle();
    assert!(setup.invitations.invited(MESSAGE).is_some());
    setup.refresh(false);
    assert!(setup.invitations.invited(MESSAGE).is_none());
    assert!(setup.invitations.is_settled());
}

#[test]
fn another_zone_reads_every_invitation_again_in_it() {
    let mut setup = setup();
    setup.arrive(Some(OFFSITE.as_bytes()));
    setup.settle();
    setup.zone = TimeZone::UTC;
    assert!(setup.refresh(true), "what showed is gone");
    assert!(setup.invitations.invited(MESSAGE).is_none());
    assert!(!setup.invitations.is_settled(), "its file asked for again");
    setup.invitations.arrived(MESSAGE, Some(Arc::from(OFFSITE.as_bytes())), &setup.calendars);
    setup.settle();
    let start = setup.invitations.invited(MESSAGE).unwrap().invitation.time.window(&TimeZone::UTC).start;
    assert_eq!(start, "2026-12-08T10:00:00Z".parse().unwrap(), "10:00 in the zone chosen");
}

#[test]
fn a_calendar_file_written_in_latin_1_still_reads() {
    let mut latin = OFFSITE.replace("SUMMARY:Offsite", "SUMMARY:Caf\u{e9}").into_bytes();
    // é as Latin-1 writes it: one byte, not UTF-8's two.
    let at = latin.windows(2).position(|pair| pair == [0xC3, 0xA9]).unwrap();
    latin.splice(at..at + 2, [0xE9]);
    assert_eq!(read(&latin, &bangkok()).map(|invitation| invitation.title).as_deref(), Some("Café"));
}

/// The demo, the demo account beside it, its calendars read; its invitation to the sprint review
/// open.
fn reading_the_invitation() -> (Runtime<App>, mpsc::Receiver<()>, MessageId) {
    let (mut app, _) = reading(Scope::AllInboxes);
    app.add_demo_account();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let inbox = rt.state.store.mailbox_with_role(demo::ACCOUNT, MailboxRole::Inbox).expect("its inbox").id;
    let invitation = rt.state.store.messages_in(Scope::Mailbox(inbox)).iter().copied().find(|&id| {
        rt.state.store.message(id).is_some_and(|message| message.subject == "Invitation: Sprint review, Thu 14:00")
    });
    let invitation = invitation.expect("the demo's invitation");
    rt.update(|app, _| app.open_message(invitation));
    settle(&mut rt, &woken);
    (rt, woken, invitation)
}

/// The demo account's copy of the sprint review, as its calendar has it now.
fn sprint_review(rt: &Runtime<App>) -> Arc<Event> {
    let copies: Vec<&Arc<Event>> = rt.state.calendars.copies(SPRINT_REVIEW).collect();
    let [copy] = copies.as_slice() else { panic!("one copy of the sprint review: {copies:?}") };
    Arc::clone(copy)
}

/// Presses the segment named `name`.
fn pick(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, name: &str) {
    let segment =
        rt.elements().into_iter().find(|e| !e.exiting && e.role == "radio" && e.label.as_deref() == Some(name));
    let [x, y, w, h] = segment.unwrap_or_else(|| panic!("a segment named {name}")).rect;
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt, woken);
}

#[test]
fn the_invitation_a_message_carries_shows_above_it_and_going_answers_it_on_the_calendar() {
    let (mut rt, woken, invitation) = reading_the_invitation();
    assert!(rt.find(&format!("reader-invitation-{}", invitation.0)).is_some(), "the card shows");
    let shown = texts(&rt);
    for line in ["Sprint review", "Room 4B", "Organized by Ploy Srisuk", "Going?"] {
        assert!(shown.iter().any(|text| text == line), "{line}: {shown:?}");
    }
    assert_eq!(sprint_review(&rt).my_response(), Some(Response::NeedsAction));

    pick(&mut rt, &woken, "Yes");
    assert_eq!(sprint_review(&rt).my_response(), Some(Response::Accepted), "answered on the calendar");
    assert!(rt.find(&format!("reader-invitation-{}-going", invitation.0)).is_some(), "the answer stays to change");
}

#[test]
fn an_invitation_is_read_in_the_persons_zone_whatever_the_calendar_out_of_sight_was_drawn_in() {
    let (mut rt, woken, invitation) = reading_the_invitation();
    let left = TimeZone::get("Pacific/Chatham").unwrap();
    rt.state.calendar.half.keep_time(format::now(), left);
    settle(&mut rt, &woken);
    let invited = rt.state.invitations.invited(invitation).expect("it shows");
    assert_eq!(*invited.zone, format::zone());
}
