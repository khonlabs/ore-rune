use super::*;
use crate::{Typed, parse_typed};

#[test]
fn the_entry_being_typed_is_what_follows_the_last_separator_or_address_once_two_letters_long() {
    assert_eq!(typing_entry("pl"), Some("pl"));
    assert_eq!(typing_entry("  ploy sri "), Some("ploy sri"), "a name has spaces");
    assert_eq!(typing_entry("anan@example.com, ploy"), Some("ploy"));
    assert_eq!(typing_entry("anan@example.com;ploy"), Some("ploy"));
    assert_eq!(typing_entry("anan@example.com ploy s"), Some("ploy s"), "past an address typed in full");
    assert_eq!(typing_entry("Anan <anan@example.com> plo"), Some("plo"));
    assert_eq!(typing_entry("ploy@exa"), Some("ploy@exa"), "an address half typed");
    assert_eq!(typing_entry("p"), None, "one letter is too few");
    assert_eq!(typing_entry("anan@example.com, ก"), None);
    assert_eq!(typing_entry("กม"), Some("กม"), "letters, not bytes");
    assert_eq!(typing_entry("ploy@example.com"), None, "an address in full is typed");
    assert_eq!(typing_entry("anan@example.com, "), None);
    assert_eq!(typing_entry(""), None);
}

#[test]
fn choosing_someone_puts_them_in_place_of_the_entry_being_typed() {
    let ploy = Address::new("Ploy Srisuk", "ploy@example.com");
    assert_eq!(choosing_entry("plo", &ploy), "Ploy Srisuk <ploy@example.com>");
    assert_eq!(choosing_entry("anan@example.com, plo", &ploy), "anan@example.com, Ploy Srisuk <ploy@example.com>");
    assert_eq!(choosing_entry("anan@example.com;plo", &ploy), "anan@example.com; Ploy Srisuk <ploy@example.com>");
    assert_eq!(choosing_entry("anan@example.com plo", &ploy), "anan@example.com, Ploy Srisuk <ploy@example.com>");
    let quoted = Address::new("Srisuk, Ploy", "ploy@example.com");
    assert_eq!(choosing_entry("sri", &quoted), "\"Srisuk, Ploy\" <ploy@example.com>");
    assert_eq!(choosing_entry("pl", &Address::email("ploy@example.com")), "ploy@example.com");

    let read = parse_typed(&choosing_entry("anan@example.com, sri", &quoted));
    assert_eq!(
        read,
        [Typed::Address(Address::email("anan@example.com")), Typed::Address(quoted)],
        "read back as chosen"
    );
}

#[test]
fn an_address_in_full_has_a_dotted_domain_and_nothing_that_breaks_a_line() {
    assert!(is_complete_address("ploy@example.com"));
    assert!(!is_complete_address("ploy@example"));
    assert!(!is_complete_address("@example.com"));
    assert!(!is_complete_address("ploy@.com"));
    assert!(!is_complete_address("ploy@example.com."));
    assert!(!is_complete_address("ploy sri@example.com"));
}

#[test]
fn entries_are_finished_at_a_separator_or_once_typed_in_full_with_a_space_after() {
    assert_eq!(finished_entries("ploy@x.com, bob"), ("ploy@x.com,", " bob"));
    assert_eq!(finished_entries("Ploy <ploy@x.com>"), ("Ploy <ploy@x.com>", ""));
    assert_eq!(finished_entries("ploy@x.com "), ("ploy@x.com ", ""));
    assert_eq!(finished_entries("ploy@x.com"), ("", "ploy@x.com"), "still being typed");
    assert_eq!(finished_entries("Ploy Sri"), ("", "Ploy Sri"));
}
