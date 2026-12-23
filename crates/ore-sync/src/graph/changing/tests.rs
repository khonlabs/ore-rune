use std::sync::Arc;

use ore_core::{
    AccountId, Address, Change, DraftId, DraftSave, Flags, MessageId, OutgoingAttachment, OutgoingMessage,
    RemoteMailboxId, Stamp,
};
use ore_mime::builder::{self, Purpose};
use ore_mime::message::{HeaderSummary, ParsedMessage};
use ore_net::FetchError;

use super::*;
use crate::graph::testing::{Failure, Graph, account, at, message};

fn call(work: Work, references: &[&str]) -> Call {
    Call {
        account: AccountId(1),
        work,
        references: references.iter().map(|id| RemoteRef::new(*id)).collect(),
        tries: 1,
    }
}

fn change(set: Flags, clear: Flags, refile: Option<Refile<RemoteMailboxId>>) -> Work {
    Work::Change(Change { set, clear, refile })
}

fn to(folders: &[&str]) -> Option<Refile<RemoteMailboxId>> {
    Some(Refile::To(folders.iter().map(|folder| RemoteMailboxId::new(*folder)).collect()))
}

fn arrived(graph: &Arc<Graph>, count: usize) -> Vec<String> {
    (0..count)
        .map(|n| graph.put(&message("ploy@example.com", "Hi", &format!("{n}@x")), "f-inbox", at(n as i64)))
        .collect()
}

fn file(name: &str, size: usize) -> OutgoingAttachment {
    let data: Vec<u8> = (0..size).map(|n| (n % 251) as u8).collect();
    OutgoingAttachment { name: name.to_owned(), mime_type: "application/pdf".to_owned(), data: data.into() }
}

#[test]
fn flags_are_set_on_each_message_and_one_gone_passed_over() {
    let graph = Graph::new();
    let ids = arrived(&graph, 2);
    let api = account(&graph).api;

    let renamed = perform(
        &api,
        &call(change(Flags::SEEN.union(Flags::FLAGGED), Flags::empty(), None), &[&ids[0], &ids[1], "gone"]),
    );

    assert_eq!(renamed, Ok(Vec::new()));
    assert_eq!(graph.flags_of(&ids[0]), Some((true, true)));
    assert_eq!(graph.flags_of(&ids[1]), Some((true, true)));
    assert_eq!(graph.asked().len(), 1);

    perform(&api, &call(change(Flags::empty(), Flags::FLAGGED, None), &[&ids[0]])).unwrap();
    assert_eq!(graph.flags_of(&ids[0]), Some((true, false)));
}

#[test]
fn flags_outlook_doesnt_keep_ask_nothing_of_it() {
    let graph = Graph::new();
    let ids = arrived(&graph, 1);

    perform(&account(&graph).api, &call(change(Flags::ANSWERED.union(Flags::DRAFT), Flags::empty(), None), &[&ids[0]]))
        .unwrap();

    assert!(graph.asked().is_empty());
}

#[test]
fn a_message_moved_keeps_its_name_and_its_flags_are_set_first() {
    let graph = Graph::new();
    let ids = arrived(&graph, 2);
    let api = account(&graph).api;
    let moving = call(change(Flags::SEEN, Flags::empty(), to(&["f-archive"])), &[&ids[0], &ids[1]]);

    assert_eq!(perform(&api, &moving), Ok(Vec::new()));
    // Asked again, it does no more.
    assert_eq!(perform(&api, &moving), Ok(Vec::new()));

    assert_eq!(graph.folder_of(&ids[0]).as_deref(), Some("f-archive"));
    assert_eq!(graph.flags_of(&ids[1]), Some((true, false)));
}

#[test]
fn outlook_keeps_a_message_in_one_folder_and_has_no_labels() {
    let graph = Graph::new();
    let ids = arrived(&graph, 1);
    let api = account(&graph).api;
    let labels = Some(Refile::Labels { add: vec![RemoteMailboxId::new("f-archive")], remove: Vec::new() });

    for work in [
        change(Flags::empty(), Flags::empty(), to(&["f-archive", "f-inbox"])),
        change(Flags::empty(), Flags::empty(), labels),
    ] {
        assert!(matches!(perform(&api, &call(work, &[&ids[0]])), Err(ServerError::Refused(_))));
    }
    assert!(graph.asked().is_empty());
}

#[test]
fn mail_deleted_for_good_is_gone_and_one_gone_already_passed_over() {
    let graph = Graph::new();
    let ids = arrived(&graph, 1);

    perform(&account(&graph).api, &call(Work::DeleteForever, &[&ids[0], "gone"])).unwrap();

    assert_eq!(graph.folder_of(&ids[0]), None);
}

fn save(graph: &Arc<Graph>, files: Vec<OutgoingAttachment>) -> Result<RemoteRef, ServerError> {
    let copy = OutgoingMessage {
        from: Address::new("Me", "me@outlook.com"),
        to: vec![Address::email("ploy@example.com")],
        subject: "Plans".to_owned(),
        text: "Draft text".to_owned(),
        draft: Some(DraftId::new("draft-1")),
        attachments: files,
        ..OutgoingMessage::default()
    };
    let stamp = Stamp { date: at(1_796_428_800), unique: 7 };
    let message = builder::build(&copy, Purpose::Draft, stamp);
    let save = DraftSave {
        account: AccountId(1),
        message: MessageId(1),
        copy,
        stamp,
        mailbox: RemoteMailboxId::new("f-drafts"),
        flags: Flags::FLAGGED,
        tries: 1,
    };
    save_draft(&account(graph).api, &save, &message)
}

#[test]
fn a_draft_is_made_in_drafts_with_one_request_and_named_whatever_comes_after() {
    let graph = Graph::new();
    let draft = save(&graph, Vec::new()).unwrap();
    assert_eq!(graph.folder_of(draft.as_str()).as_deref(), Some("f-drafts"));
    assert_eq!(graph.flags_of(draft.as_str()), Some((true, false)), "read and unflagged, as Outlook makes one");
    let summary = HeaderSummary::of_message(&graph.source_of(draft.as_str()).unwrap());
    assert_eq!(summary.draft_id.as_deref(), Some("draft-1"));
    assert_eq!(graph.asked().len(), 1);
}

#[test]
fn a_draft_too_large_for_a_request_is_made_then_given_its_files() {
    let graph = Graph::new();
    let files = vec![file("small.pdf", 1_000), file("large.pdf", 5_000_000)];

    let draft = save(&graph, files.clone()).unwrap();

    let kept: Vec<(String, usize)> =
        graph.files_of(draft.as_str()).unwrap().into_iter().map(|file| (file.name, file.data.len())).collect();
    assert_eq!(kept, vec![("small.pdf".to_owned(), 1_000), ("large.pdf".to_owned(), 5_000_000)]);
    let source = graph.source_of(draft.as_str()).unwrap();
    assert!(ParsedMessage::parse(&source).attachments().is_empty(), "its source carries no files");
}

#[test]
fn a_draft_whose_answer_never_came_is_saved_again_later() {
    let graph = Graph::new();
    graph.fail(Failure::cut_off(FetchError::Unanswered("reset".to_owned())));

    assert!(matches!(save(&graph, Vec::new()), Err(ServerError::Unavailable(_))));

    graph.heal();
    let saved = save(&graph, Vec::new()).unwrap();
    assert_eq!(graph.ids_in("f-drafts"), vec![saved.as_str().to_owned()]);
}
