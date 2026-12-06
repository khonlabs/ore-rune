use super::*;
use crate::calendar::Settings;
use crate::draft::KindChoice;
use crate::draft::tests::{
    HOME, ME, OFFICE, bangkok, invitation, occurrence, random, review, store, store_with, tuesday_ten,
};
use crate::event::{Event, GuestPermissions, Response};

fn emails(draft: &Draft) -> Vec<&str> {
    draft.event().attendees.iter().map(|attendee| attendee.email.as_str()).collect()
}

#[test]
fn guests_are_typed_bare_or_named_apart_by_commas_semicolons_or_spaces() {
    let typed =
        read_guests("nok@ore.example, Mika Lindqvist <mika@ore.example>; sam@ore.example  kim@ore.example").unwrap();
    let read: Vec<(&str, &str)> = typed.iter().map(|guest| (guest.name.as_str(), guest.email.as_str())).collect();
    assert_eq!(
        read,
        [
            ("", "nok@ore.example"),
            ("Mika Lindqvist", "mika@ore.example"),
            ("", "sam@ore.example"),
            ("", "kim@ore.example")
        ]
    );
    assert_eq!(read_guests("  ").unwrap(), Vec::new());
}

#[test]
fn anything_but_an_address_is_refused_by_name() {
    for typed in ["Nok", "nok@ore", "nok@.example", "@ore.example", "nok@ore.example.", "nok@ore@example.com"] {
        let error = read_guests(&format!("sam@ore.example, {typed}")).unwrap_err();
        assert_eq!(error, GuestError::NotAnAddress(typed.to_owned()));
    }
    assert_eq!(GuestError::NotAnAddress("Nok".to_owned()).to_string(), "“Nok” isn’t an email address.");
    assert_eq!(read_guests("Nok nok@ore.example"), Err(GuestError::NotAnAddress("Nok".to_owned())));
}

#[test]
fn the_person_joins_with_the_first_guest_and_nobody_is_invited_twice() {
    let store = store();
    let mut draft = Draft::new_at(&store, tuesday_ten(), &mut random()).unwrap();
    draft.invite("Nok <nok@ore.example>", &store, &mut random()).unwrap();
    assert_eq!(emails(&draft), [ME, "nok@ore.example"]);
    let me = &draft.event().attendees[0];
    assert!(me.is_self && me.organizer && me.response == Response::Accepted);
    assert_eq!(draft.guests().map(|guest| guest.display_name()).collect::<Vec<_>>(), ["Nok"]);

    draft
        .invite("NOK@ore.example, mika@ore.example, ploy@ore.example, mika@ore.example", &store, &mut random())
        .unwrap();
    assert_eq!(emails(&draft), [ME, "nok@ore.example", "mika@ore.example"], "each once, never the organizer");

    assert!(draft.invite("sam@ore.example, Sam", &store, &mut random()).is_err());
    assert_eq!(emails(&draft), [ME, "nok@ore.example", "mika@ore.example"], "none of a list with a mistake");
    assert!(draft.lists("MIKA@ore.example") && draft.lists(ME) && draft.lists("ploy@ore.example"));
    assert!(!draft.lists("sam@ore.example"), "nor anyone else");
}

#[test]
fn a_new_event_gets_its_accounts_call_with_its_first_guests() {
    let adding = store_with(Settings { adds_calls: true, ..Settings::default() }, &[], Vec::new());
    let mut draft = Draft::new_at(&adding, tuesday_ten(), &mut random()).unwrap();
    draft.invite("ploy@ore.example", &adding, &mut random()).unwrap();
    assert_eq!((emails(&draft).len(), &draft.event().conference), (0, &None), "inviting oneself invites nobody");
    draft.invite("nok@ore.example", &adding, &mut random()).unwrap();
    assert!(draft.event().conference.is_some());

    let mut existing = Draft::of(&occurrence(&Event { conference: None, ..review() }));
    existing.invite("mika@ore.example", &adding, &mut random()).unwrap();
    assert_eq!(existing.event().conference, None, "only an event being made");

    let mut office = Draft::new_at(&adding, tuesday_ten(), &mut random()).unwrap();
    office.set_calendar(adding.calendar(OFFICE).unwrap());
    office.invite("nok@ore.example", &adding, &mut random()).unwrap();
    assert_eq!(office.event().conference, None, "its own account adds none, and its calendar makes none");

    let mut quiet = Draft::new_at(&store(), tuesday_ten(), &mut random()).unwrap();
    quiet.invite("nok@ore.example", &store(), &mut random()).unwrap();
    assert_eq!(quiet.event().conference, None, "an account that doesn't add calls");
}

#[test]
fn the_last_guest_taken_off_takes_the_list_with_them() {
    let mut draft = Draft::of(&occurrence(&review()));
    draft.set_optional("NOK@ore.example", true);
    assert!(draft.guests().all(|guest| guest.optional));
    draft.remove_guest("nok@ore.example");
    assert!(draft.event().attendees.is_empty(), "no guest, no list, the person included");
}

#[test]
fn guests_are_typed_only_on_an_ordinary_event_the_person_may_invite_to() {
    let store = store();
    let mut draft = Draft::new_at(&store, tuesday_ten(), &mut random()).unwrap();
    assert!(draft.takes_guests(&store));
    draft.set_kind(KindChoice::OutOfOffice, &bangkok());
    assert!(!draft.takes_guests(&store));

    let closed = Event {
        guest_permissions: GuestPermissions { can_invite_others: false, ..GuestPermissions::default() },
        ..invitation()
    };
    assert!(!Draft::of(&occurrence(&closed)).takes_guests(&store));
    assert!(Draft::of(&occurrence(&invitation())).takes_guests(&store), "guests may invite others unless told not to");
    assert_eq!(store.settings(HOME), Settings::default());
}

#[test]
fn the_guest_being_typed_is_what_follows_the_last_separator_or_address_once_two_letters_long() {
    assert_eq!(typing_guest("pl"), Some("pl"));
    assert_eq!(typing_guest("  ploy sri "), Some("ploy sri"), "a name has spaces");
    assert_eq!(typing_guest("anan@example.com, ploy"), Some("ploy"));
    assert_eq!(typing_guest("anan@example.com;ploy"), Some("ploy"));
    assert_eq!(typing_guest("anan@example.com ploy s"), Some("ploy s"), "past an address typed in full");
    assert_eq!(typing_guest("Anan <anan@example.com> plo"), Some("plo"));
    assert_eq!(typing_guest("ploy@exa"), Some("ploy@exa"), "an address half typed");
    assert_eq!(typing_guest("p"), None, "one letter is too few");
    assert_eq!(typing_guest("anan@example.com, ก"), None);
    assert_eq!(typing_guest("กม"), Some("กม"), "letters, not bytes");
    assert_eq!(typing_guest("ploy@example.com"), None, "an address in full is typed");
    assert_eq!(typing_guest("anan@example.com, "), None);
    assert_eq!(typing_guest(""), None);
}

#[test]
fn choosing_someone_puts_them_in_place_of_the_guest_being_typed() {
    let ploy = Address::new("Ploy Srisuk", "ploy@example.com");
    assert_eq!(choosing_guest("plo", &ploy), "Ploy Srisuk <ploy@example.com>");
    assert_eq!(choosing_guest("anan@example.com, plo", &ploy), "anan@example.com, Ploy Srisuk <ploy@example.com>");
    assert_eq!(choosing_guest("anan@example.com;plo", &ploy), "anan@example.com; Ploy Srisuk <ploy@example.com>");
    assert_eq!(choosing_guest("anan@example.com plo", &ploy), "anan@example.com, Ploy Srisuk <ploy@example.com>");
    let quoted = Address::new("Srisuk, Ploy", "ploy@example.com");
    assert_eq!(choosing_guest("sri", &quoted), "\"Srisuk, Ploy\" <ploy@example.com>");
    assert_eq!(choosing_guest("pl", &Address::email("ploy@example.com")), "ploy@example.com");

    let read = read_guests(&choosing_guest("anan@example.com, sri", &quoted)).unwrap();
    assert_eq!(read, [Address::email("anan@example.com"), quoted], "read back as the guests chosen, names and all");
}
