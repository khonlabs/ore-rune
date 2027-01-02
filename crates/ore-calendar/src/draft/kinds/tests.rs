use jiff::civil::date;

use super::*;
use crate::calendar::Settings;
use crate::draft::tests::{OFFICE, TEAM, bangkok, occurrence, random, review, store, store_with, tuesday_ten};
use crate::event::{Attendee, Conference};
use crate::time::EventTime;

fn new_draft() -> Draft {
    Draft::new_at(&store(), tuesday_ten(), &mut random()).unwrap()
}

#[test]
fn a_new_event_on_a_primary_calendar_offers_the_kinds_its_service_makes() {
    let all = [KindChoice::Event, KindChoice::OutOfOffice, KindChoice::FocusTime, KindChoice::WorkingLocation];
    let store = store();
    let mut draft = new_draft();
    assert_eq!(draft.kinds(&store), all);
    draft.set_calendar(store.calendar(TEAM).unwrap());
    assert_eq!(draft.kinds(&store), [], "made only on a person's own calendar");
    assert_eq!(Draft::of(&occurrence(&review())).kinds(&store), [], "chosen only when it is made");

    let refused = store_with(Settings::default(), &["workingLocation"], Vec::new());
    assert_eq!(new_draft().kinds(&refused), [KindChoice::Event, KindChoice::OutOfOffice, KindChoice::FocusTime]);
    let none = store_with(Settings::default(), &["outOfOffice", "focusTime", "workingLocation"], Vec::new());
    assert_eq!(new_draft().kinds(&none), [], "nothing to choose between");
}

#[test]
fn out_of_office_and_focus_time_decline_invitations_and_take_their_usual_titles() {
    let zone = bangkok();
    let mut draft = new_draft();
    draft.event.attendees = vec![Attendee::new("nok@ore.example")];
    draft.event.conference = Some(Box::new(Conference::new_google_meet("call")));
    draft.set_kind(KindChoice::OutOfOffice, &zone);
    let away = KindDetails {
        auto_decline: AutoDecline::All,
        decline_message: Some("Declined because I am out of office".to_owned()),
        chat_status: None,
    };
    assert_eq!(draft.event().kind, Kind::OutOfOffice(away));
    assert_eq!((draft.event().title.as_str(), draft.event().availability), ("Out of Office", Availability::Busy));
    assert!(draft.event().attendees.is_empty() && draft.event().conference.is_none(), "no guests, no call");

    draft.set_all_day(true, &zone);
    draft.set_kind(KindChoice::FocusTime, &zone);
    assert_eq!(draft.event().title, "Focus Time", "a usual title follows the kind");
    assert!(!draft.event().time.is_all_day(), "focus time is at a time of day");
    let Kind::FocusTime(details) = &draft.event().kind else { panic!() };
    assert_eq!((details.auto_decline, details.chat_status), (AutoDecline::NewOnly, Some(ChatStatus::DoNotDisturb)));

    draft.set_title("Writing".to_owned());
    draft.set_kind(KindChoice::OutOfOffice, &zone);
    assert_eq!(draft.event().title, "Writing", "a title of the person's own stays");
}

#[test]
fn a_working_location_is_a_free_public_day_named_for_the_place() {
    let zone = bangkok();
    let mut draft = new_draft();
    draft.set_kind(KindChoice::WorkingLocation, &zone);
    let event = draft.event();
    assert_eq!(
        (event.title.as_str(), event.availability, event.visibility),
        ("Home", Availability::Free, Visibility::Public)
    );
    assert_eq!(event.time, EventTime::day(date(2026, 12, 8)));

    draft.set_work_place(WorkPlace::Office { label: Some("Silom".to_owned()) });
    assert_eq!(draft.event().title, "Silom");
    draft.set_work_place(WorkPlace::Office { label: None });
    assert_eq!(draft.event().title, "Office");
    draft.set_work_place(WorkPlace::Elsewhere { label: Some("  ".to_owned()) });
    assert_eq!(draft.event().title, "Elsewhere");

    // Naming the place keeps what it is; home has no name.
    draft.set_place_name("Café".to_owned());
    assert_eq!(draft.event().kind, Kind::WorkingLocation(WorkPlace::Elsewhere { label: Some("Café".to_owned()) }));
    assert_eq!(draft.event().title, "Café");
    draft.set_place_name(" ".to_owned());
    assert_eq!(draft.event().kind, Kind::WorkingLocation(WorkPlace::Elsewhere { label: None }));
    draft.set_work_place(WorkPlace::Home);
    draft.set_place_name("Silom".to_owned());
    assert_eq!(draft.event().kind, Kind::WorkingLocation(WorkPlace::Home));

    draft.set_kind(KindChoice::Event, &zone);
    let event = draft.event();
    assert_eq!(
        (event.title.as_str(), event.availability, event.visibility),
        ("", Availability::Busy, Visibility::Default)
    );
    assert_eq!(event.kind, Kind::Standard);
}

#[test]
fn an_event_put_on_a_calendar_that_has_no_other_kinds_is_an_ordinary_one() {
    let store = store();
    let mut draft = new_draft();
    draft.set_kind(KindChoice::OutOfOffice, &bangkok());
    draft.set_calendar(store.calendar(OFFICE).unwrap());
    assert!(matches!(draft.event().kind, Kind::OutOfOffice(_)), "another account's own calendar has them too");
    draft.set_calendar(store.calendar(TEAM).unwrap());
    let event = draft.event();
    assert_eq!((&event.kind, event.title.as_str(), &event.time), (&Kind::Standard, "", &tuesday_ten()));
}

#[test]
fn what_a_kind_does_is_changed_only_on_that_kind() {
    let zone = bangkok();
    let mut draft = new_draft();
    draft.set_decline_message("Away".to_owned());
    draft.set_work_place(WorkPlace::Home);
    assert_eq!((draft.event().kind.clone(), draft.event().title.as_str()), (Kind::Standard, ""));

    draft.set_kind(KindChoice::FocusTime, &zone);
    draft.set_auto_decline(AutoDecline::None);
    draft.set_decline_message(" ".to_owned());
    draft.set_do_not_disturb(false);
    let quiet = KindDetails {
        auto_decline: AutoDecline::None,
        decline_message: None,
        chat_status: Some(ChatStatus::Available),
    };
    assert_eq!(draft.event().kind, Kind::FocusTime(quiet));
}
