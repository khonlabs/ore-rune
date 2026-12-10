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
        Failure::Keychain("locked".to_owned()),
        Failure::KeyRefused(String::new()),
        Failure::NoModel(String::new()),
        Failure::Limited(String::new()),
        Failure::TooLong(String::new()),
        Failure::Busy(String::new()),
        Failure::Declined,
        Failure::Empty,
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
