use jiff::civil::date;

use super::*;

#[test]
fn criteria_are_typed_as_the_fields_operators() {
    let criteria = Criteria {
        words: "team sync".to_owned(),
        who: "Mai T".to_owned(),
        without: "lunch -retro".to_owned(),
        from: Some(date(2026, 12, 1)),
        to: Some(date(2026, 12, 31)),
    };
    assert_eq!(
        criteria.typed(),
        "team sync from:\"Mai T\" OR to:\"Mai T\" -lunch -retro after:2026-12-01 before:2027-01-01"
    );
    assert_eq!(Criteria::default().typed(), "");
}

#[test]
fn what_the_field_holds_reads_back_into_the_same_criteria() {
    let criteria = Criteria {
        words: "team sync".to_owned(),
        who: "Mai T".to_owned(),
        without: "lunch retro".to_owned(),
        from: Some(date(2026, 12, 1)),
        to: Some(date(2026, 12, 31)),
    };
    assert_eq!(Criteria::read(&criteria.typed()), criteria);
}

#[test]
fn what_the_other_fields_cant_say_stays_with_the_words() {
    let read = Criteria::read("subject:review \"design doc\" a OR b from:ploy filename:deck");
    assert_eq!(read.words, "subject:review \"design doc\" a OR b from:ploy filename:deck");
    assert_eq!((read.who.as_str(), read.from, read.to), ("", None, None));
    assert_eq!(Criteria::read(&read.typed()), read, "and reads the same again");
}
