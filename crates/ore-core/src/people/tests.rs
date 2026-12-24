use super::*;
use crate::same_email;

fn people(meetings: &[(&str, &str, Met)]) -> People {
    let mut people = People::default();
    for (name, email, met) in meetings {
        people.meet(name, email, *met);
    }
    people
}

fn emails(found: &[Address]) -> Vec<&str> {
    found.iter().map(|person| person.email.as_str()).collect()
}

#[test]
fn what_is_typed_matches_from_where_a_word_of_a_name_or_the_address_starts() {
    let people = people(&[
        ("Ploy Srisuk", "ploy@example.com", Met::InMail),
        ("José Álvarez", "jalvarez@acme.org", Met::InMail),
        ("", "billing@shop.example", Met::InMail),
        ("สมชาย ใจดี", "somchai@example.co.th", Met::InMail),
    ]);
    assert_eq!(emails(&people.matching("ploy", 8)), ["ploy@example.com"]);
    assert_eq!(emails(&people.matching("SRI", 8)), ["ploy@example.com"], "any word of the name, any case");
    assert_eq!(emails(&people.matching("jose alv", 8)), ["jalvarez@acme.org"], "every word, accents ignored");
    assert_eq!(emails(&people.matching("acme", 8)), ["jalvarez@acme.org"], "the address's domain is a word too");
    assert_eq!(emails(&people.matching("bill", 8)), ["billing@shop.example"]);
    assert_eq!(emails(&people.matching("ใจ", 8)), ["somchai@example.co.th"]);
    assert!(people.matching("risuk", 8).is_empty(), "never from inside a word");
    assert!(people.matching("ploy acme", 8).is_empty(), "every word must be someone's");
    assert!(people.matching("  ,; ", 8).is_empty(), "no word, no one");
}

#[test]
fn those_met_on_events_come_first_then_the_most_often_met() {
    let people = people(&[
        ("Mika", "mika@example.com", Met::InMail),
        ("Mika", "mika@example.com", Met::InMail),
        ("Mika", "mika@example.com", Met::InMail),
        ("Mia", "mia@example.com", Met::OnEvent),
        ("Milo", "milo@example.com", Met::InMail),
        ("Milo", "milo@example.com", Met::InMail),
        ("Mina", "mina@example.com", Met::InMail),
        ("Mina", "mina@example.com", Met::InMail),
    ]);
    assert_eq!(
        emails(&people.matching("mi", 8)),
        ["mia@example.com", "mika@example.com", "milo@example.com", "mina@example.com"],
        "met as often, by address"
    );
    assert_eq!(emails(&people.matching("mi", 2)), ["mia@example.com", "mika@example.com"]);
}

#[test]
fn each_address_is_one_person_under_the_name_most_often_given() {
    let people = people(&[
        ("Ploy", "Ploy@Example.com", Met::InMail),
        ("Ploy Srisuk", "ploy@example.com", Met::InMail),
        ("", "PLOY@example.com", Met::OnEvent),
        ("Ploy Srisuk", "ploy@example.com ", Met::InMail),
        ("ploy@example.com", "ploy@example.com", Met::InMail),
    ]);
    let found = people.matching("srisuk", 8);
    assert_eq!(found, [Address::new("Ploy Srisuk", "Ploy@Example.com")], "the address as first written");

    for tied in [["Ploy", "P. Srisuk"], ["P. Srisuk", "Ploy"]] {
        let tied = self::people(&tied.map(|name| (name, "ploy@example.com", Met::InMail)));
        let found = tied.matching("ploy", 8);
        assert_eq!(
            found,
            [Address::new("P. Srisuk", "ploy@example.com")],
            "the fullest of equals, whichever came first"
        );
    }
    for tied in [["Ploy S.", "Ploy K."], ["Ploy K.", "Ploy S."]] {
        let tied = self::people(&tied.map(|name| (name, "ploy@example.com", Met::InMail)));
        let found = tied.matching("ploy", 8);
        assert_eq!(found, [Address::new("Ploy K.", "ploy@example.com")], "then the first in the alphabet");
    }

    let unnamed = self::people(&[("ploy@example.com", "ploy@example.com", Met::InMail)]);
    assert_eq!(unnamed.matching("ploy", 8), [Address::email("ploy@example.com")], "the address is no name");
}

#[test]
fn no_one_is_met_at_an_address_mail_cannot_go_to_or_one_forgotten() {
    let mut people = people(&[
        ("Everyone", "undisclosed-recipients:;", Met::InMail),
        ("Broken", "two words@example.com", Met::InMail),
        ("Line", "line\n@example.com", Met::InMail),
        ("Me", "me@example.com", Met::OnEvent),
        ("Melanie", "melanie@example.com", Met::InMail),
    ]);
    people.forget(|email| same_email(email, "ME@example.com"));
    assert!(people.matching("everyone", 8).is_empty());
    assert!(people.matching("broken", 8).is_empty());
    assert!(people.matching("line", 8).is_empty());
    assert_eq!(emails(&people.matching("me", 8)), ["melanie@example.com"]);
}

#[test]
fn a_name_written_across_lines_or_spaced_out_is_one_name() {
    let people = people(&[
        ("Ploy\r\nSrisuk", "ploy@example.com", Met::InMail),
        (" Ploy   Srisuk ", "ploy@example.com", Met::InMail),
        ("P. Srisuk", "ploy@example.com", Met::InMail),
    ]);
    assert_eq!(people.matching("srisuk", 8), [Address::new("Ploy Srisuk", "ploy@example.com")]);
}

#[test]
fn whom_the_person_wrote_to_comes_after_events_and_before_other_mail() {
    let people = people(&[
        ("Mika", "mika@example.com", Met::InMail),
        ("Mika", "mika@example.com", Met::InMail),
        ("Milo", "milo@example.com", Met::WrittenTo),
        ("Mia", "mia@example.com", Met::OnEvent),
    ]);
    assert_eq!(emails(&people.matching("mi", 8)), ["mia@example.com", "milo@example.com", "mika@example.com"]);
}
