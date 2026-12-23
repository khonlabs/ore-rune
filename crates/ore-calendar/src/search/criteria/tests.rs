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

#[test]
fn words_left_unfinished_take_nothing_else_in() {
    let on_monday =
        |words: &str| Criteria { from: Some(date(2026, 12, 7)), words: words.to_owned(), ..Criteria::default() };
    assert_eq!(on_monday("\"design doc").typed(), "\"design doc\" after:2026-12-07");
    assert_eq!(on_monday("plan OR").typed(), "plan after:2026-12-07");
    let who = Criteria { who: "Mai \"T\"".to_owned(), ..on_monday("OR") };
    assert_eq!(who.typed(), "from:\"Mai T\" OR to:\"Mai T\" after:2026-12-07");
}

#[test]
fn phrases_and_operators_can_be_left_out_too() {
    let criteria = Criteria { without: "\"team lunch\" subject:retro".to_owned(), ..Criteria::default() };
    assert_eq!(criteria.typed(), "-\"team lunch\" -subject:retro");
    assert_eq!(Criteria::read(&criteria.typed()), criteria);
    let day = Criteria { without: "after:2026-12-01 lunch".to_owned(), ..Criteria::default() };
    assert_eq!(day.typed(), "-lunch", "a day is no word to leave out");
}

#[test]
fn spans_back_from_now_stay_with_the_words() {
    let read = Criteria::read("standup newer_than:3m older_than:10d");
    assert_eq!((read.words.as_str(), read.from, read.to), ("standup newer_than:3m older_than:10d", None, None));
    assert_eq!(Criteria::read(&read.typed()), read);
}

#[test]
fn whatever_the_field_holds_reads_into_criteria_that_ask_for_the_same() {
    let parts = [
        "a",
        "OR",
        " ",
        " ",
        "\"",
        "-",
        "from:",
        "to:",
        "Mai",
        "from:x OR to:x",
        "after:2026-12-01",
        "before:2569/12/31",
        "newer_than:3m",
        "subject:",
        "is:unread",
        ":",
        "ประชุม",
        "10:30",
        "bcc:x",
    ];
    let mut seed = 3_u64;
    for _ in 0..4000 {
        let mut typed = String::new();
        for _ in 0..7 {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            typed.push_str(parts[(seed >> 33) as usize % parts.len()]);
        }
        let criteria = Criteria::read(&typed);
        let (asked, again) = (SearchQuery::parse(&typed), SearchQuery::parse(&criteria.typed()));
        assert_eq!((asked.after, asked.before), (again.after, again.before), "{typed:?}");
        // One word asks for the same in quotes and out of them.
        let word = |term: &Term| Term { phrase: term.value.contains(' '), ..term.clone() };
        let sorted = |query: &SearchQuery| {
            let mut clauses: Vec<String> =
                query.clauses.iter().map(|group| format!("{:?}", group.iter().map(word).collect::<Vec<_>>())).collect();
            clauses.sort();
            clauses
        };
        assert_eq!(sorted(&asked), sorted(&again), "{typed:?} became {:?}", criteria.typed());
        assert_eq!(Criteria::read(&criteria.typed()), criteria, "{typed:?}");
    }
}
