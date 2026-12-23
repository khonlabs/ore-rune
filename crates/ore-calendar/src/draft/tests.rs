use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_core::AccountId;

use super::*;
use crate::calendar::{AccessRole, Settings};
use crate::event::{AutoDecline, ConferenceStatus, EntryKind, EntryPoint, KindDetails, Person, Reminder, Series};
use crate::recurrence::Recurrence;
use crate::rule::Rule;
use crate::store::{CalendarAccount, Listed, Listing, SavedCalendars};
use crate::time::InstanceStart;

pub(crate) const HOME: AccountId = AccountId(1);
pub(crate) const WORK: AccountId = AccountId(2);
/// Ploy's own calendar, the home account's primary one: it makes Google Meet calls.
pub(crate) const PLOY: CalendarId = CalendarId(1);
/// A calendar of the home account Ploy can write to.
pub(crate) const TEAM: CalendarId = CalendarId(2);
/// One Ploy can only read.
pub(crate) const HOLIDAYS: CalendarId = CalendarId(3);
/// The work account's primary calendar, which makes no calls.
pub(crate) const OFFICE: CalendarId = CalendarId(4);
pub(crate) const ME: &str = "ploy@ore.example";

pub(crate) fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

pub(crate) fn bangkok() -> TimeZone {
    TimeZone::get("Asia/Bangkok").unwrap()
}

/// Ids drawn one after another.
pub(crate) fn random() -> impl FnMut() -> u128 {
    let mut next = 0;
    move || {
        next += 1;
        next
    }
}

fn calendar(id: CalendarId, account: AccountId, remote: &str, access: AccessRole) -> Calendar {
    Calendar { access, ..Calendar::new(id, account, remote, remote) }
}

/// The calendars above, the home account's settings `settings`, and `events`.
pub(crate) fn store_with(settings: Settings, unsupported: &[&str], events: Vec<Event>) -> CalendarStore {
    let ploy = Calendar {
        primary: true,
        zone: Some("Asia/Bangkok".to_owned()),
        conference_types: vec![Conference::GOOGLE_MEET.to_owned()],
        default_reminders: vec![
            Reminder::popup(10),
            Reminder { method: crate::event::ReminderMethod::Email, minutes: 1_440 },
        ],
        ..calendar(PLOY, HOME, ME, AccessRole::Owner)
    };
    let office = Calendar { primary: true, ..calendar(OFFICE, WORK, "ploy@work.example", AccessRole::Owner) };
    let calendars = [
        ploy,
        calendar(TEAM, HOME, "team", AccessRole::Writer),
        calendar(HOLIDAYS, HOME, "holidays", AccessRole::Reader),
        office,
    ];
    let home = CalendarAccount {
        settings,
        unsupported: unsupported.iter().map(|kind| (*kind).to_owned()).collect(),
        ..CalendarAccount::default()
    };
    CalendarStore::load(SavedCalendars {
        accounts: vec![(HOME, home)],
        calendars: calendars.into_iter().map(|calendar| Listed { calendar, listing: Listing::Unread }).collect(),
        events,
        requests: Vec::new(),
    })
}

pub(crate) fn store() -> CalendarStore {
    store_with(Settings::default(), &[], Vec::new())
}

/// Tuesday 8 December 2026, 10:00–11:00 in Bangkok.
pub(crate) fn tuesday_ten() -> EventTime {
    EventTime::timed(at("2026-12-08T03:00:00Z"), at("2026-12-08T04:00:00Z"), Some("Asia/Bangkok"))
}

/// Ploy's design review on their own calendar, Nok invited, with notes in markup and a call.
pub(crate) fn review() -> Event {
    let me = Person { email: Some(ME.to_owned()), name: None, is_self: true };
    let call = Conference {
        status: Some(ConferenceStatus::Made),
        entry_points: vec![EntryPoint {
            kind: EntryKind::Video,
            uri: "https://meet.google.com/abc".to_owned(),
            label: None,
            code: None,
        }],
        ..Conference::new_google_meet("call")
    };
    Event {
        title: "Design review".to_owned(),
        details: "<p>Agenda <b>first</b></p>".to_owned(),
        organizer: Some(me.clone()),
        creator: Some(me),
        attendees: vec![
            Attendee { response: Response::Accepted, is_self: true, organizer: true, ..Attendee::new(ME) },
            Attendee {
                response: Response::Accepted,
                comment: Some("See you".to_owned()),
                ..Attendee::new("nok@ore.example")
            },
        ],
        conference: Some(call),
        ..Event::new(PLOY, "review", tuesday_ten())
    }
}

/// Mika's invitation to Ploy, which Ploy can't change.
pub(crate) fn invitation() -> Event {
    let mika = Person { email: Some("mika@ore.example".to_owned()), name: None, is_self: false };
    Event {
        title: "Offsite".to_owned(),
        organizer: Some(mika.clone()),
        creator: Some(mika),
        attendees: vec![
            Attendee { organizer: true, response: Response::Accepted, ..Attendee::new("mika@ore.example") },
            Attendee { is_self: true, response: Response::Tentative, ..Attendee::new(ME) },
        ],
        ..Event::new(PLOY, "offsite", tuesday_ten())
    }
}

pub(crate) fn occurrence(event: &Event) -> Occurrence {
    Occurrence::new(Arc::new(event.clone()), event.time.clone(), None)
}

#[test]
fn a_new_event_goes_on_the_first_primary_calendar_at_the_time_picked_for_its_day() {
    let short = store_with(Settings { default_event_minutes: 30, ..Settings::default() }, &[], Vec::new());
    let draft =
        Draft::new_on(&short, date(2026, 12, 8), at("2026-12-06T02:10:00Z"), &bangkok(), &mut random()).unwrap();
    assert_eq!(draft.event().calendar, PLOY);
    assert_eq!(
        draft.event().time,
        EventTime::timed(at("2026-12-08T02:00:00Z"), at("2026-12-08T02:30:00Z"), Some("Asia/Bangkok"))
    );
    assert_eq!(draft.event().organizer.as_ref().and_then(|me| me.email.as_deref()), Some(ME));
    assert!(draft.is_new() && draft.can_save() && !draft.has_changes(), "a new event can be added as it is");

    assert_eq!(
        Draft::new_on(&CalendarStore::new(), date(2026, 12, 8), at("2026-12-06T02:10:00Z"), &bangkok(), &mut random()),
        None
    );
    let placed = Draft::new_from(&short, at("2026-12-08T09:15:00Z"), &bangkok(), &mut random()).unwrap();
    assert_eq!(
        placed.event().time,
        EventTime::timed(at("2026-12-08T09:15:00Z"), at("2026-12-08T09:45:00Z"), Some("Asia/Bangkok")),
        "one placed by hand starts where it was placed, as long as its account's events usually are"
    );
    let mut store = store();
    store.remove_account(HOME);
    assert_eq!(
        Draft::new_at(&store, tuesday_ten(), &mut random()).unwrap().event().calendar,
        OFFICE,
        "the next account's"
    );
}

#[test]
fn a_new_event_is_saved_whole_with_what_was_written() {
    let mut draft = Draft::new_at(&store(), tuesday_ten(), &mut random()).unwrap();
    draft.set_title("Lunch".to_owned());
    draft.set_notes("At the corner".to_owned());
    assert!(draft.has_changes());
    let Save::Create(event) = draft.clone().save() else { panic!("a new event is added") };
    assert_eq!((event.title.as_str(), event.details.as_str()), ("Lunch", "At the corner"));
    assert_eq!(event.remote, draft.event().remote, "under the id it was made with");
}

#[test]
fn an_occurrence_is_edited_at_its_own_time_and_saved_as_its_changes() {
    let rule: Rule = "FREQ=WEEKLY;BYDAY=TU".parse().unwrap();
    let series = Event { series: Series::Recurring(Recurrence::of(&rule)), ..review() };
    let second = EventTime::timed(at("2026-12-15T03:00:00Z"), at("2026-12-15T04:00:00Z"), Some("Asia/Bangkok"));
    let occurrence =
        Occurrence::new(Arc::new(series), second.clone(), Some(InstanceStart::At(at("2026-12-15T03:00:00Z"))));
    let mut draft = Draft::of(&occurrence);
    assert_eq!(draft.original().time, second);
    assert!(!draft.can_save() && !draft.has_changes(), "nothing to save until something changes");

    draft.set_location("Room 4".to_owned());
    let changes = EventChanges { location: Some("Room 4".to_owned()), ..EventChanges::default() };
    assert_eq!(draft.save(), Save::Update { occurrence: occurrence.id(), seen: second, changes: Box::new(changes) });
}

#[test]
fn guests_are_let_change_the_event_and_with_it_invite_and_see_the_others() {
    let review = occurrence(&review());
    let mut draft = Draft::of(&review);
    let usual = GuestPermissions::default();
    assert_eq!(draft.event().guest_permissions, usual);

    let hidden = GuestPermissions { can_see_other_guests: false, ..usual };
    draft.set_guest_permissions(hidden);
    let changes = EventChanges { guest_permissions: Some(hidden), ..EventChanges::default() };
    let seen = review.time.clone();
    assert_eq!(draft.clone().save(), Save::Update { occurrence: review.id(), seen, changes: Box::new(changes) });

    draft.set_guest_permissions(GuestPermissions { can_modify: true, can_invite_others: false, ..hidden });
    let all = GuestPermissions { can_modify: true, can_invite_others: true, can_see_other_guests: true };
    assert_eq!(draft.event().guest_permissions, all, "who may change it may invite and see the others");
}

#[test]
fn notes_left_alone_keep_their_markup() {
    let mut draft = Draft::of(&occurrence(&review()));
    assert_eq!(draft.notes(), "Agenda first");
    draft.set_title("Review".to_owned());
    assert_eq!(draft.edited().details, review().details, "notes untouched stay as written");

    draft.set_notes("Our agenda first".to_owned());
    assert_eq!(draft.edited().details, "Our agenda <b>first</b>", "as do the words around a change");
    draft.set_notes("Agenda second".to_owned());
    assert_eq!(draft.edited().details, "Agenda second");
    draft.set_notes("Agenda first".to_owned());
    assert_eq!(draft.edited().details, review().details, "written back as they were");
}

#[test]
fn an_event_moves_only_within_its_account_and_saves_as_a_move() {
    let store = store();
    let mut draft = Draft::of(&occurrence(&review()));
    let choices: Vec<CalendarId> = draft.calendar_choices(&store).iter().map(|calendar| calendar.id).collect();
    assert_eq!(choices, [PLOY, TEAM], "writable calendars of its own account");

    draft.set_calendar(store.calendar(TEAM).unwrap());
    assert!(draft.has_changes(), "moving is a change");
    assert_eq!(draft.event().organizer, review().organizer, "an event already there keeps its organizer");
    assert_eq!(draft.event().conference, review().conference, "and a call already made");
    draft.set_title("Review".to_owned());
    let changes = EventChanges { title: Some("Review".to_owned()), ..EventChanges::default() };
    let (occurrence, seen) = (review().id(), review().time);
    assert_eq!(draft.save(), Save::Move { occurrence, seen, to: TEAM, changes: Box::new(changes) });
}

#[test]
fn a_new_event_may_go_on_any_writable_calendar_and_becomes_its_owners() {
    let store = store_with(Settings { adds_calls: true, ..Settings::default() }, &[], Vec::new());
    let mut draft = Draft::new_at(&store, tuesday_ten(), &mut random()).unwrap();
    let choices: Vec<CalendarId> = draft.calendar_choices(&store).iter().map(|calendar| calendar.id).collect();
    assert_eq!(choices, [PLOY, TEAM, OFFICE]);

    draft.invite("nok@ore.example", &store, &mut random()).unwrap();
    assert!(draft.event().conference.is_some(), "the home account adds a call to events with guests");
    draft.set_calendar(store.calendar(OFFICE).unwrap());
    let organizer = draft.event().organizer.as_ref().and_then(|me| me.email.as_deref());
    assert_eq!(organizer, Some("ploy@work.example"));
    let emails: Vec<&str> = draft.event().attendees.iter().map(|attendee| attendee.email.as_str()).collect();
    assert_eq!(emails, ["ploy@work.example", "nok@ore.example"], "the new calendar's owner organizes");
    assert_eq!(draft.event().conference, None, "a call still to be made goes where none can be made");
}

#[test]
fn a_guest_whose_calendar_a_new_event_goes_on_organizes_it() {
    let store = store();
    let mut draft = Draft::new_at(&store, tuesday_ten(), &mut random()).unwrap();
    draft.set_calendar(store.calendar(TEAM).unwrap());
    draft.invite("nok@ore.example, ploy@work.example", &store, &mut random()).unwrap();
    draft.set_calendar(store.calendar(OFFICE).unwrap());
    let guests: Vec<(&str, bool, Response)> =
        draft.event().attendees.iter().map(|a| (a.email.as_str(), a.is_self, a.response)).collect();
    assert_eq!(
        guests,
        [("ploy@work.example", true, Response::Accepted), ("nok@ore.example", false, Response::NeedsAction)]
    );

    let mut alone = Draft::new_at(&store, tuesday_ten(), &mut random()).unwrap();
    alone.set_calendar(store.calendar(TEAM).unwrap());
    alone.invite("ploy@work.example", &store, &mut random()).unwrap();
    alone.set_calendar(store.calendar(OFFICE).unwrap());
    assert!(alone.event().attendees.is_empty(), "an event with no one else lists no one");
}

#[test]
fn a_duplicate_is_the_persons_own_new_event_with_its_guests_invited_anew() {
    let store = store();
    let draft = Draft::duplicate(&occurrence(&review()), &store, &mut random()).unwrap();
    let copy = draft.event();
    assert!(draft.is_new() && !draft.has_changes());
    assert_ne!(copy.remote, "review");
    assert_eq!(
        (copy.calendar, &copy.title, &copy.details, &copy.time),
        (PLOY, &review().title, &review().details, &review().time)
    );
    assert_eq!(draft.notes(), "Agenda first");
    let answers: Vec<(&str, Response, bool, bool)> =
        copy.attendees.iter().map(|a| (a.email.as_str(), a.response, a.organizer, a.comment.is_some())).collect();
    assert_eq!(
        answers,
        [(ME, Response::Accepted, true, false), ("nok@ore.example", Response::NeedsAction, false, false)]
    );
    let call = copy.conference.as_ref().unwrap();
    assert_eq!((call.status, call.entry_points.len()), (Some(ConferenceStatus::Pending), 0), "a call of its own");

    let offsite = Draft::duplicate(&occurrence(&invitation()), &store, &mut random()).unwrap();
    let organizer = offsite.event().organizer.as_ref().and_then(|me| me.email.as_deref());
    assert_eq!(organizer, Some(ME), "the person organizes a copy of an invitation");
    let organizers: Vec<(&str, bool)> =
        offsite.event().attendees.iter().map(|a| (a.email.as_str(), a.organizer)).collect();
    assert_eq!(organizers, [("mika@ore.example", false), (ME, true)]);

    let holiday =
        Event { title: "New Year".to_owned(), ..Event::new(HOLIDAYS, "new-year", EventTime::day(date(2027, 1, 1))) };
    let copy = Draft::duplicate(&occurrence(&holiday), &store, &mut random()).unwrap();
    assert_eq!(
        (copy.event().calendar, copy.event().title.as_str()),
        (PLOY, "New Year"),
        "copied to a calendar it can go on"
    );
}

#[test]
fn the_reason_an_event_cant_be_changed_is_said() {
    let store = store();
    assert_eq!(Draft::new_at(&store, tuesday_ten(), &mut random()).unwrap().read_only_reason(&store), None);
    assert_eq!(Draft::of(&occurrence(&review())).read_only_reason(&store), None);
    let reason = |event: Event| Draft::of(&occurrence(&event)).read_only_reason(&store);
    assert_eq!(
        reason(invitation()),
        Some("Only the organizer can change this event. Your reminders and color are yours to change.")
    );
    assert_eq!(reason(Event { calendar: HOLIDAYS, ..review() }), Some("This calendar is read-only."));
    let away = Kind::OutOfOffice(KindDetails { auto_decline: AutoDecline::All, ..KindDetails::default() });
    assert_eq!(reason(Event { kind: away, ..review() }), Some("This kind of event is changed in Google Calendar."));
    assert_eq!(reason(Event { locked: true, ..review() }), Some("This event is locked."));
}

#[test]
fn a_call_is_given_and_taken_back() {
    let store = store();
    let mut draft = Draft::new_at(&store, tuesday_ten(), &mut random()).unwrap();
    assert!(draft.can_have_call(&store));
    draft.set_call(true, &mut random());
    assert_eq!(draft.event().conference.as_ref().and_then(|call| call.status), Some(ConferenceStatus::Pending));
    draft.set_call(false, &mut random());
    assert_eq!(draft.event().conference, None);
    draft.set_calendar(store.calendar(OFFICE).unwrap());
    assert!(!draft.can_have_call(&store), "the work account's calendar makes none");

    let mut review = Draft::of(&occurrence(&review()));
    review.set_call(false, &mut random());
    review.set_call(true, &mut random());
    assert!(!review.has_changes(), "the call it had comes back");
}

#[test]
fn guests_hear_of_invitations_and_of_what_changes_for_them_on_an_event_the_person_organizes() {
    let store = store();
    let mut new = Draft::new_at(&store, tuesday_ten(), &mut random()).unwrap();
    assert!(!new.concerns_guests(), "no one to invite");
    new.invite("nok@ore.example", &store, &mut random()).unwrap();
    assert!(new.concerns_guests());

    let mut review = Draft::of(&occurrence(&review()));
    review.set_color(Some("5".to_owned()));
    assert!(!review.concerns_guests(), "the person's own colour");
    review.set_location("Room 4".to_owned());
    assert!(review.concerns_guests());

    let mut moved = Draft::of(&occurrence(&self::review()));
    moved.set_calendar(store.calendar(TEAM).unwrap());
    assert!(moved.concerns_guests(), "a move");
    let mut alone = Draft::of(&occurrence(&self::review()));
    alone.remove_guest("nok@ore.example");
    assert!(alone.concerns_guests(), "the one taken off, who won't be expected any more");

    let mut offsite = Draft::of(&occurrence(&Event { guest_permissions: Default::default(), ..invitation() }));
    offsite.set_title("Retreat".to_owned());
    assert!(!offsite.concerns_guests(), "the organizer tells the guests, not a guest");
}

#[test]
fn only_an_occurrence_of_a_series_asks_which_of_its_events_a_change_reaches() {
    let start = InstanceStart::At(at("2026-12-15T03:00:00Z"));
    let rule: Rule = "FREQ=WEEKLY;BYDAY=TU".parse().unwrap();
    let series = Arc::new(Event { series: Series::Recurring(Recurrence::of(&rule)), ..review() });
    assert!(Draft::of(&Occurrence::new(series, review().time, Some(start))).changes_a_series());
    assert!(!Draft::of(&occurrence(&review())).changes_a_series());
    assert!(!Draft::new_at(&store(), tuesday_ten(), &mut random()).unwrap().changes_a_series());
}
