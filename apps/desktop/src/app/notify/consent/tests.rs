use rune_notify::Permission;

use super::{Consent, Effect, Event, step};

#[test]
fn the_person_is_asked_once_there_is_mail_to_tell_of_and_never_before() {
    let mut consent = Consent::Reading;
    assert_eq!(step(&mut consent, Event::Wanted), Effect::None, "not read yet");
    assert_eq!(step(&mut consent, Event::Heard(Permission::NotDetermined)), Effect::None);
    assert!(!consent.allows());

    assert_eq!(step(&mut consent, Event::Wanted), Effect::Ask);
    assert_eq!(consent, Consent::Asking);
    assert_eq!(consent.permission(), None, "the answer is on its way");
    assert_eq!(step(&mut consent, Event::Wanted), Effect::None, "asked once");
    assert_eq!(step(&mut consent, Event::Heard(Permission::Allowed)), Effect::None);
    assert!(consent.allows());
    assert_eq!(step(&mut consent, Event::Wanted), Effect::None);
}

#[test]
fn an_answer_already_given_is_never_asked_again() {
    for permission in [Permission::Allowed, Permission::Provisional, Permission::Denied, Permission::Unavailable] {
        let mut consent = Consent::Known(permission);
        assert_eq!(step(&mut consent, Event::Wanted), Effect::None, "{permission:?}");
        assert_eq!(consent, Consent::Known(permission));
        assert_eq!(consent.allows(), matches!(permission, Permission::Allowed | Permission::Provisional));
    }
}

#[test]
fn the_person_is_asked_once_a_run_even_if_the_system_still_says_they_never_were() {
    let mut consent = Consent::Known(Permission::NotDetermined);
    assert_eq!(step(&mut consent, Event::Wanted), Effect::Ask);
    assert_eq!(step(&mut consent, Event::Heard(Permission::NotDetermined)), Effect::None);
    assert_eq!(consent, Consent::Answered(Permission::NotDetermined));
    assert_eq!(step(&mut consent, Event::Wanted), Effect::None);

    assert_eq!(step(&mut consent, Event::Returned), Effect::Read, "read again, never asked");
    assert_eq!(step(&mut consent, Event::Heard(Permission::NotDetermined)), Effect::None);
    assert_eq!(step(&mut consent, Event::Wanted), Effect::None);
}

#[test]
fn coming_back_to_the_front_reads_again_what_the_system_allows() {
    let mut consent = Consent::Known(Permission::Allowed);
    assert_eq!(step(&mut consent, Event::Returned), Effect::Read);
    assert!(consent.allows(), "what the system last said holds meanwhile");
    assert_eq!(step(&mut consent, Event::Heard(Permission::Denied)), Effect::None);
    assert_eq!(consent, Consent::Known(Permission::Denied));

    for mut unknown in [Consent::Reading, Consent::Asking] {
        assert_eq!(step(&mut unknown, Event::Returned), Effect::None, "the answer on its way says");
    }
}

#[test]
fn a_no_is_read_again_before_it_turns_anything_away() {
    for refused in [Consent::Known(Permission::Denied), Consent::Answered(Permission::Denied)] {
        let mut consent = refused;
        assert_eq!(step(&mut consent, Event::Refused), Effect::Read, "{refused:?}");
        assert_eq!(consent, refused, "what the system last said holds meanwhile");
        assert_eq!(step(&mut consent, Event::Heard(Permission::Allowed)), Effect::None);
        assert!(consent.allows());
    }

    let others = [
        Consent::Reading,
        Consent::Asking,
        Consent::Known(Permission::NotDetermined),
        Consent::Known(Permission::Unavailable),
        Consent::Known(Permission::Allowed),
        Consent::Answered(Permission::NotDetermined),
    ];
    for mut consent in others {
        assert_eq!(step(&mut consent, Event::Refused), Effect::None, "{consent:?}: no one said no");
    }
}
