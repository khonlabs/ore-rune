use jiff::Timestamp;
use jiff::civil::date;
use ore_core::AccountId;

use super::{CalendarListChange, ColorChange, ConferenceChange, EventChanges, GuestChanges, RecurrenceChange};
use crate::calendar::{Calendar, CalendarId};
use crate::event::{
    Attendee, Availability, Conference, Event, GuestPermissions, Reminder, Reminders, Series, Visibility,
};
use crate::recurrence::Recurrence;
use crate::rule::Rule;
use crate::time::{EventTime, InstanceStart};

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn meeting() -> Event {
    Event {
        title: "Design review".to_owned(),
        location: "Room 4".to_owned(),
        color: Some("5".into()),
        attendees: vec![Attendee::new("Ploy@Example.com"), Attendee::new("nok@example.com")],
        end_unspecified: true,
        ..Event::new(
            CalendarId(1),
            "review",
            EventTime::timed(at("2026-12-07T09:00:00Z"), at("2026-12-07T10:00:00Z"), Some("Asia/Bangkok")),
        )
    }
}

fn weekly() -> Recurrence {
    Recurrence::of(&"FREQ=WEEKLY".parse::<Rule>().unwrap())
}

fn optional(attendee: Attendee) -> Attendee {
    Attendee { optional: true, ..attendee }
}

#[test]
fn an_edit_names_only_what_changed_and_makes_the_change_it_names() {
    let original = meeting();
    let edited = Event {
        title: "Design review (moved)".to_owned(),
        time: EventTime::day(date(2026, 12, 8)),
        end_unspecified: false,
        color: None,
        availability: Availability::Free,
        reminders: Reminders::Own(vec![Reminder::popup(15)]),
        conference: Some(Box::new(Conference::new_google_meet("call-1"))),
        attendees: vec![optional(Attendee::new("ploy@example.com")), Attendee::new("mai@example.com")],
        series: Series::Recurring(weekly()),
        ..original.clone()
    };
    let changes = EventChanges::between(&original, &edited);
    assert_eq!(changes.location, None);
    assert_eq!(changes.details, None);
    assert_eq!(changes.color, Some(ColorChange::Calendar));
    assert_eq!(changes.conference, Some(ConferenceChange::AddGoogleMeet { request_id: "call-1".to_owned() }));
    assert_eq!(changes.recurrence, Some(RecurrenceChange::Repeats(weekly())));
    let mut expected = edited.clone();
    expected.attendees = vec![optional(Attendee::new("Ploy@Example.com")), Attendee::new("mai@example.com")];
    assert_eq!(changes.applied_to(&original), expected, "a guest kept is the guest as the calendar wrote them");
    assert!(EventChanges::between(&original, &original).is_empty());
}

#[test]
fn each_field_an_edit_changes_is_changed_as_said_and_put_back() {
    let original = Event { end_unspecified: false, ..meeting() };
    let edited = Event {
        title: "Retro".to_owned(),
        details: "Bring notes.".to_owned(),
        location: String::new(),
        time: EventTime::day(date(2026, 12, 8)),
        availability: Availability::Free,
        visibility: Visibility::Private,
        color: None,
        reminders: Reminders::Own(vec![Reminder::popup(15)]),
        conference: Some(Box::new(Conference::new_google_meet("call-1"))),
        guest_permissions: GuestPermissions { can_modify: true, ..GuestPermissions::default() },
        series: Series::Recurring(weekly()),
        ..original.clone()
    };
    let none = EventChanges::default;
    // Named one by one, for a field added to be met here.
    let EventChanges {
        title,
        details,
        location,
        time,
        availability,
        visibility,
        color,
        reminders,
        conference,
        guests,
        guest_permissions,
        recurrence,
    } = EventChanges::between(&original, &edited);
    assert_eq!(guests, None, "nothing puts back a guest's answer");
    let each = [
        EventChanges { title, ..none() },
        EventChanges { details, ..none() },
        EventChanges { location, ..none() },
        EventChanges { time, ..none() },
        EventChanges { availability, ..none() },
        EventChanges { visibility, ..none() },
        EventChanges { color, ..none() },
        EventChanges { reminders, ..none() },
        EventChanges { conference, ..none() },
        EventChanges { guest_permissions, ..none() },
        EventChanges { recurrence, ..none() },
    ];
    let mut reached = original.clone();
    for changes in &each {
        assert!(!changes.is_empty());
        let changed = changes.applied_to(&original);
        assert_eq!(EventChanges::between(&original, &changed), *changes);
        assert_eq!(changes.reverting(&original).unwrap().applied_to(&changed), original, "{changes:?}");
        reached = changes.applied_to(&reached);
    }
    assert_eq!(reached, edited);
    let all = EventChanges::between(&original, &edited);
    assert_eq!(all.applied_to(&original), edited);
    assert_eq!(all.reverting(&original).unwrap().applied_to(&edited), original);
}

#[test]
fn an_edit_keeps_what_someone_changed_elsewhere_in_the_other_fields() {
    let changes = EventChanges { title: Some("Retro".to_owned()), ..EventChanges::default() };
    let changed_elsewhere = Event { location: "Room 9".to_owned(), ..meeting() };
    let changed = changes.applied_to(&changed_elsewhere);
    assert_eq!((changed.title.as_str(), changed.location.as_str()), ("Retro", "Room 9"));
    let moved = EventChanges { time: Some(EventTime::day(date(2026, 12, 9))), ..EventChanges::default() };
    assert!(!moved.applied_to(&meeting()).end_unspecified, "the time given is the time meant");
}

#[test]
fn guests_are_added_and_taken_off_whatever_list_the_calendar_holds_by_then() {
    let original = [Attendee::new("Ploy@Example.com"), Attendee::new("nok@example.com")];
    let edited = [optional(Attendee::new("ploy@example.com")), Attendee::new("mai@example.com")];
    let changes = GuestChanges::between(&original, &edited);
    assert_eq!(changes.added, [Attendee::new("mai@example.com")]);
    assert_eq!(changes.removed.iter().collect::<Vec<_>>(), ["nok@example.com"]);
    assert_eq!(changes.optional.into_iter().collect::<Vec<_>>(), [("ploy@example.com".to_owned(), true)]);
    let changes = GuestChanges::between(&original, &edited);
    let latest =
        [Attendee::new("ploy@example.com"), Attendee::new("NOK@example.com"), Attendee::new("dao@example.com")];
    let emails: Vec<(String, bool)> =
        changes.applied_to(&latest).into_iter().map(|guest| (guest.email.to_string(), guest.optional)).collect();
    assert_eq!(
        emails,
        [
            ("ploy@example.com".to_owned(), true),
            ("dao@example.com".to_owned(), false),
            ("mai@example.com".to_owned(), false),
        ],
        "a guest someone else added stays"
    );
    let again = GuestChanges { added: vec![Attendee::new("MAI@example.com")], ..GuestChanges::default() };
    assert_eq!(again.applied_to(&edited), edited, "a guest already there is not added twice");
}

#[test]
fn only_a_single_event_or_a_whole_series_starts_or_stops_repeating() {
    let series = Event { series: Series::Recurring(weekly()), ..meeting() };
    let once = EventChanges { recurrence: Some(RecurrenceChange::Once), ..EventChanges::default() };
    assert_eq!(once.applied_to(&series).series, Series::Single);
    assert_eq!(EventChanges::between(&series, &meeting()).recurrence, Some(RecurrenceChange::Once));
    assert_eq!(EventChanges::between(&series, &series).recurrence, None);
    let start = InstanceStart::At(at("2026-12-14T09:00:00Z"));
    let instance = series.instance_row(start, &jiff::tz::TimeZone::UTC);
    assert_eq!(once.applied_to(&instance).series, instance.series);
    let repeats = EventChanges { recurrence: Some(RecurrenceChange::Repeats(weekly())), ..EventChanges::default() };
    assert_eq!(repeats.applied_to(&instance), instance);
    assert_eq!(repeats.applied_to(&meeting()).series, Series::Recurring(weekly()));
}

#[test]
fn an_edit_is_taken_back_by_the_edit_that_puts_back_what_it_changed() {
    let original = meeting();
    let changes = EventChanges {
        title: Some("Retro".to_owned()),
        time: Some(EventTime::day(date(2026, 12, 9))),
        color: Some(ColorChange::Palette("11".into())),
        conference: Some(ConferenceChange::AddGoogleMeet { request_id: "call-2".to_owned() }),
        ..EventChanges::default()
    };
    let reverting = changes.reverting(&original).unwrap();
    assert_eq!(reverting.title.as_deref(), Some("Design review"));
    assert_eq!(reverting.color, Some(ColorChange::Palette("5".into())));
    assert_eq!(reverting.conference, Some(ConferenceChange::Remove));
    let back = reverting.applied_to(&changes.applied_to(&original));
    assert_eq!(back, Event { end_unspecified: false, ..original.clone() });
}

#[test]
fn nothing_takes_back_an_edit_whose_loss_is_for_good() {
    let original = meeting();
    let none = |changes: EventChanges, event: &Event| changes.reverting(event).is_none();
    let guests = GuestChanges { removed: ["nok@example.com".to_owned()].into(), ..GuestChanges::default() };
    assert!(none(EventChanges { guests: Some(guests), ..EventChanges::default() }, &original));
    let with_call = Event { conference: Some(Box::new(Conference::new_google_meet("call-0"))), ..original.clone() };
    assert!(none(EventChanges { conference: Some(ConferenceChange::Remove), ..EventChanges::default() }, &with_call));
    let another = ConferenceChange::AddGoogleMeet { request_id: "call-3".to_owned() };
    assert!(none(EventChanges { conference: Some(another), ..EventChanges::default() }, &with_call));
    let series = Event { series: Series::Recurring(weekly()), ..original.clone() };
    assert!(none(EventChanges { recurrence: Some(RecurrenceChange::Once), ..EventChanges::default() }, &series));
    let same_title = EventChanges { title: Some(original.title.clone()), ..EventChanges::default() };
    assert!(none(same_title, &original), "an edit that changed nothing has nothing to take back");
}

#[test]
fn an_edit_says_whether_it_only_moves_the_event_and_whether_guests_would_want_to_hear() {
    let moved = EventChanges { time: Some(EventTime::day(date(2026, 12, 9))), ..EventChanges::default() };
    assert!(moved.only_moves() && moved.concerns_guests());
    let colored = EventChanges { color: Some(ColorChange::Calendar), ..moved.clone() };
    assert!(!colored.only_moves());
    let reminded = EventChanges { reminders: Some(Reminders::Own(Vec::new())), ..EventChanges::default() };
    assert!(!reminded.only_moves() && !reminded.concerns_guests());
}

#[test]
fn a_calendar_list_change_changes_one_setting_and_replaces_one_of_its_kind() {
    let calendar = Calendar::new(CalendarId(1), AccountId(1), "team", "Team");
    let renamed = CalendarListChange::Name(Some("Squad".to_owned())).applied_to(&calendar);
    assert_eq!(renamed.title(), "Squad");
    assert_eq!(CalendarListChange::Name(None).applied_to(&renamed).title(), "Team");
    let hidden = CalendarListChange::Hidden(true).applied_to(&calendar);
    assert!(hidden.hidden && !hidden.selected);
    let shown = CalendarListChange::Hidden(false).applied_to(&hidden);
    assert!(!shown.hidden && shown.selected);
    let color = CalendarListChange::Color { background: "#9fe1e7".to_owned(), foreground: "#000000".to_owned() };
    let colored = color.applied_to(&calendar);
    assert_eq!((colored.background.as_deref(), colored.foreground.as_deref()), (Some("#9fe1e7"), Some("#000000")));
    assert!(CalendarListChange::Selected(false).replaces(&CalendarListChange::Selected(true)));
    assert!(!CalendarListChange::Selected(false).replaces(&CalendarListChange::Hidden(true)));
}
