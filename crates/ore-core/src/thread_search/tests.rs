use super::*;
use crate::{Address, Attachments, Flags, RemoteRef, Timestamp};

/// A message called `name`, whose own Message-ID is `<name@example.com>`, answering `answers`
/// and referencing `references` (Message-IDs as written).
fn header(name: &str, answers: Option<&str>, references: &[&str]) -> Header {
    Header {
        reference: RemoteRef::new(name),
        mailboxes: Vec::new(),
        from: Address::new("Ploy", "ploy@example.com"),
        to: Vec::new(),
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: Vec::new(),
        subject: "Budget".to_owned(),
        preview: String::new(),
        received: Timestamp::UNIX_EPOCH,
        flags: Flags::empty(),
        message_id: Some(format!("<{name}@example.com>")),
        original_message_id: None,
        in_reply_to: answers.map(str::to_owned),
        references: references.iter().map(|id| (*id).to_owned()).collect(),
        thread_hint: None,
        size: None,
        attachments: Attachments::default(),
        draft_id: None,
        version: None,
        revised: false,
        list_id: None,
        category: crate::Category::Primary,
    }
}

fn names(headers: &[Header]) -> Vec<&str> {
    headers.iter().map(|header| header.reference.as_str()).collect()
}

fn ids(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn mail_is_related_to_a_conversation_by_the_ids_it_carries_and_the_rest_left_out() {
    let found = vec![
        header("root", None, &[]),
        header("answer", Some("<root@example.com>"), &[]),
        header("later", None, &["<root@example.com>", "<middle@example.com>"]),
        header("stranger", Some("<elsewhere@example.com>"), &["<other@example.com>"]),
    ];
    let related = related(found, &ids(&["root@example.com"]));
    assert_eq!(names(&related), ["root", "answer", "later"], "its own id, the one it answers, those it references");
}

#[test]
fn mail_is_related_through_other_mail_found_with_it_whatever_order_it_comes_in() {
    let found = vec![
        header("grandchild", Some("<child@example.com>"), &[]),
        header("child", Some("<known@example.com>"), &[]),
        header("cousin", Some("<grandchild@example.com>"), &[]),
    ];
    let related = related(found, &ids(&["known@example.com"]));
    assert_eq!(names(&related), ["grandchild", "child", "cousin"], "in the order the server gave them");
}

#[test]
fn ids_match_as_message_ids_compare_without_brackets_in_any_case() {
    let found = vec![header("answer", Some(" <Root@EXAMPLE.com> "), &[])];
    assert_eq!(names(&related(found, &ids(&["<root@example.com>"]))), ["answer"]);
}

#[test]
fn mail_is_related_to_no_conversation_that_names_nothing() {
    let found = vec![header("root", None, &[]), header("answer", Some("<root@example.com>"), &[])];
    assert!(related(found.clone(), &[]).is_empty());
    assert!(related(found, &ids(&["", "  "])).is_empty(), "a blank id names nothing");
}
