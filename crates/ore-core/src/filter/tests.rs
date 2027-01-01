use super::*;
use crate::search::Location;

fn criteria(edit: impl FnOnce(&mut Criteria)) -> Criteria {
    let mut criteria = Criteria::default();
    edit(&mut criteria);
    criteria
}

/// Each query as its terms, a term as its field, its words and whether they stand for themselves.
fn terms(queries: &[SearchQuery]) -> Vec<(Field, &str, bool)> {
    queries.iter().flat_map(SearchQuery::terms).map(|term| (term.field, term.value.as_str(), term.phrase)).collect()
}

#[test]
fn each_field_asks_in_its_own_place() {
    let sought = criteria(|c| {
        c.from = "ploy@ore.example OR mika".to_owned();
        c.to = "team".to_owned();
        c.subject = "\"weekly digest\"".to_owned();
        c.words = "budget label:clients".to_owned();
        c.without = "urgent OR asap is:important".to_owned();
        c.has_attachment = true;
    })
    .sought(&[])
    .unwrap();
    assert_eq!(
        terms(&sought.asked),
        [
            (Field::Any, "budget", false),
            (Field::From, "<ploy@ore.example>", true),
            (Field::From, "mika", false),
            (Field::To, "team", false),
            (Field::Subject, "weekly digest", true),
        ]
    );
    assert_eq!(sought.asked[0].location, Some(Location::Label("clients".to_owned())));
    assert_eq!(sought.asked[1].clauses.len(), 1, "either of the two");
    assert_eq!(sought.asked.last().unwrap().attachment, Some(true));
    assert_eq!(terms(&sought.without), [(Field::Any, "urgent", true), (Field::Any, "asap", true)]);
    assert_eq!(sought.without.last().unwrap().important, Some(true), "each on its own");
}

#[test]
fn a_field_keeps_a_field_typed_in_it_and_criteria_asking_nothing_find_nothing() {
    let sought = criteria(|c| c.from = "to:me".to_owned()).sought(&["ploy@ore.example"]).unwrap();
    assert_eq!(terms(&sought.asked), [(Field::To, "<ploy@ore.example>", true)]);
    for nothing in [Criteria::default(), criteria(|c| c.from = "  ".to_owned()), criteria(|c| c.without = "OR".into())]
    {
        assert!(nothing.is_empty(), "{nothing:?}");
    }
}

/// A search takes what is typed for the start of more; a filter's words are typed to the end.
#[test]
fn an_address_is_that_address_and_signs_and_letters_stand_for_themselves() {
    let read = |value: &str, field: Field| {
        let mut term = in_field(value, field).clauses[0][0].clone();
        typed_to_the_end(&mut term);
        (term.value, term.phrase)
    };
    for (typed, value, phrase) in [
        ("an@ore.example", "<an@ore.example>", true),
        ("<an@ore.example>", "<an@ore.example>", true),
        ("@ore.example", "@ore.example>", true),
        ("ore.example", "ore.example", true),
        ("an@", "an", false),
        ("ploy", "ploy", false),
    ] {
        assert_eq!(read(typed, Field::From), (value.to_owned(), phrase), "{typed}");
    }
    for (typed, value, phrase) in
        [("🎉", "🎉", true), ("x", "x", true), ("sale!", "sale", false), ("งาน", "งาน", false)]
    {
        assert_eq!(read(typed, Field::Subject), (value.to_owned(), phrase), "{typed}");
    }
}

#[test]
fn criteria_read_as_search_words() {
    let typed = criteria(|c| {
        c.from = "ploy@ore.example".to_owned();
        c.subject = "weekly digest".to_owned();
        c.without = "urgent".to_owned();
        c.has_attachment = true;
    });
    assert_eq!(typed.summary(), "from:ploy@ore.example subject:(weekly digest) -urgent has:attachment");
    assert_eq!(Criteria::from("ploy@ore.example").summary(), "from:ploy@ore.example");
}

#[test]
fn actions_mark_first_then_file() {
    let taken =
        |actions: &[&Actions], organization| taken_together(actions, organization, |label| label != MailboxId(9));
    let label = MailboxId(7);
    let all = Actions { skip_inbox: true, mark_read: true, star: true, label: Some(label), delete: false };
    assert_eq!(
        taken(&[&all], Organization::Labels),
        [
            Action::MarkRead(true),
            Action::Flag(true),
            Action::Labels { add: vec![label], remove: Vec::new() },
            Action::Archive
        ]
    );
    assert_eq!(
        taken(&[&all], Organization::Folders),
        [Action::MarkRead(true), Action::Flag(true), Action::Move { to: label, from: None }],
        "a folder moved into is out of the inbox already"
    );
    let gone = Actions { label: Some(MailboxId(9)), ..all.clone() };
    assert_eq!(
        taken(&[&gone], Organization::Folders),
        [Action::MarkRead(true), Action::Flag(true), Action::Archive],
        "its folder gone, it still skips the inbox"
    );
    assert!(Actions::default().is_empty() && taken(&[&Actions::default()], Organization::Labels).is_empty());
}

#[test]
fn filters_that_find_the_same_mail_act_as_one() {
    let taken = |actions: &[&Actions], organization| taken_together(actions, organization, |_| true);
    let filing = |label: u64| Actions { label: Some(MailboxId(label)), ..Actions::default() };
    let (one, two) = (filing(1), filing(2));
    let skipping = Actions { skip_inbox: true, ..Actions::default() };
    let deleting = Actions { delete: true, skip_inbox: true, ..Actions::default() };
    assert_eq!(
        taken(&[&one, &skipping, &two], Organization::Labels),
        [Action::Labels { add: vec![MailboxId(1), MailboxId(2)], remove: Vec::new() }, Action::Archive]
    );
    assert_eq!(
        taken(&[&one, &two, &skipping], Organization::Folders),
        [Action::Move { to: MailboxId(2), from: None }],
        "one folder holds it, and nothing takes it out of there"
    );
    assert_eq!(taken(&[&deleting, &one], Organization::Folders), [Action::Trash], "deleted, whatever else files it");
}

#[test]
fn actions_read_as_what_they_do() {
    let all = Actions { skip_inbox: true, mark_read: true, star: true, label: Some(MailboxId(7)), delete: false };
    let said = |organization, label| all.summary(organization, label);
    assert_eq!(
        said(Organization::Labels, Some("Clients")),
        "Skip the Inbox, Mark as read, Star it, Apply the label “Clients”"
    );
    assert_eq!(said(Organization::Labels, None), "Skip the Inbox, Mark as read, Star it, Apply a label that is gone");
    assert_eq!(
        said(Organization::Folders, Some("Clients")),
        "Skip the Inbox, Mark as read, Star it, Move to “Clients”"
    );
}
