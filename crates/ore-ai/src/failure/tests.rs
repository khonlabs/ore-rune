use super::*;

#[test]
fn what_the_provider_said_closes_the_sentence() {
    assert_eq!(
        Failure::KeyRefused("Incorrect API key provided.".to_owned()).to_string(),
        "The provider didn’t accept your API key: Incorrect API key provided."
    );
    assert_eq!(Failure::Busy(String::new()).to_string(), "The provider is busy right now.");
    assert_eq!(Failure::Unreachable("  ".to_owned()).to_string(), "Ore couldn’t reach the provider.");
}

#[test]
fn what_went_wrong_with_a_key_is_named_for_what_was_tried() {
    let locked = || "the keychain is locked".to_owned();
    assert_eq!(Failure::KeyUnread(locked()).to_string(), "Ore couldn’t read your API key: the keychain is locked.");
    assert_eq!(
        Failure::KeyUnsaved(locked()).to_string(),
        "Ore couldn’t save your API key: the keychain is locked. Paste it to try again."
    );
    assert_eq!(
        Failure::KeyUnremoved(locked()).to_string(),
        "Ore couldn’t remove your API key: the keychain is locked. It’s still there."
    );
}

#[test]
fn only_a_key_or_a_model_is_set_right_in_settings() {
    assert!(Failure::NotSetUp.needs_setup());
    assert!(Failure::NoKey.needs_setup());
    assert!(Failure::KeyRefused(String::new()).needs_setup());
    assert!(Failure::NoModel(String::new()).needs_setup());
    assert!(!Failure::Limited(String::new()).needs_setup());
    assert!(!Failure::Unreachable(String::new()).needs_setup());
    assert!(!Failure::Declined.needs_setup());
}

#[test]
fn every_failure_reads_as_a_sentence() {
    let failures = [
        Failure::NotSetUp,
        Failure::NoKey,
        Failure::KeyUnread("locked".to_owned()),
        Failure::KeyUnsaved("locked.".to_owned()),
        Failure::KeyUnremoved(String::new()),
        Failure::KeyRefused(String::new()),
        Failure::NoModel(String::new()),
        Failure::Limited(String::new()),
        Failure::TooLong(String::new()),
        Failure::Busy(String::new()),
        Failure::Declined,
        Failure::Empty,
        Failure::CutShort("Dear".to_owned()),
        Failure::Refused(String::new()),
        Failure::Unreachable(String::new()),
        Failure::Unanswered(String::new()),
        Failure::Garbled,
    ];
    for failure in failures {
        let sentence = failure.to_string();
        assert!(sentence.ends_with('.'), "{sentence}");
        assert!(!sentence.contains(".."), "{sentence}");
    }
}

#[test]
fn an_answer_cut_short_is_there_to_read_as_far_as_it_goes() {
    let cut = |text: &str| Err(Failure::CutShort(text.to_owned()));
    assert_eq!(as_far_as_it_goes(cut("It ships on")), Ok("It ships on".to_owned()));
    assert_eq!(as_far_as_it_goes(cut("")), cut(""), "with nothing to read, why");
    assert_eq!(as_far_as_it_goes(Err(Failure::Declined)), Err(Failure::Declined));
    assert_eq!(as_far_as_it_goes(Ok("It ships.".to_owned())), Ok("It ships.".to_owned()));
}
