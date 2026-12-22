use super::*;
use crate::search::Location;

fn criteria(edit: impl FnOnce(&mut Criteria)) -> Criteria {
    let mut criteria = Criteria::default();
    edit(&mut criteria);
    criteria
}

#[test]
fn each_field_asks_in_its_own_place() {
    let query = criteria(|c| {
        c.from = "ploy@ore.example OR mika".to_owned();
        c.to = "team".to_owned();
        c.subject = "\"weekly digest\"".to_owned();
        c.words = "budget label:clients".to_owned();
        c.without = "urgent OR asap".to_owned();
        c.has_attachment = true;
    })
    .query()
    .unwrap();
    let mut expected = SearchQuery::parse(
        "budget label:clients from:ploy@ore.example OR from:mika to:team subject:\"weekly digest\" -urgent -asap",
    );
    expected.attachment = Some(true);
    assert_eq!(query, expected);
    assert_eq!(query.location, Some(Location::Label("clients".to_owned())));
}

#[test]
fn a_field_keeps_a_field_typed_in_it_and_criteria_asking_nothing_find_nothing() {
    let query = criteria(|c| c.from = "to:me".to_owned()).query().unwrap();
    assert_eq!(query.clauses[0][0].field, Field::To);
    assert_eq!(Criteria::default().query(), None);
    assert_eq!(criteria(|c| c.from = "  ".to_owned()).query(), None);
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
    let label = MailboxId(7);
    let all = Actions { skip_inbox: true, mark_read: true, star: true, label: Some(label), delete: false };
    assert_eq!(
        all.taken(Organization::Labels),
        [
            Action::MarkRead(true),
            Action::Flag(true),
            Action::Labels { add: vec![label], remove: Vec::new() },
            Action::Archive
        ]
    );
    assert_eq!(
        all.taken(Organization::Folders),
        [Action::MarkRead(true), Action::Flag(true), Action::Move { to: label, from: None }],
        "a folder moved into is out of the inbox already"
    );
    let deleting = Actions { skip_inbox: true, delete: true, ..Actions::default() };
    assert_eq!(deleting.taken(Organization::Labels), [Action::Trash]);
    assert!(Actions::default().is_empty() && Actions::default().taken(Organization::Labels).is_empty());
    assert_eq!(all.summary(Some("Clients")), "Skip the Inbox, Mark as read, Star it, Apply the label “Clients”");
    assert_eq!(all.summary(None), "Skip the Inbox, Mark as read, Star it, Apply a label that is gone");
}
