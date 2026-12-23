use std::sync::Arc;

use ore_core::{
    AccountId, Address, Change, DraftId, DraftSave, Flags, InlineImage, MessageId, OutgoingAttachment, OutgoingMessage,
    Stamp,
};
use ore_mime::builder::{self, Purpose};
use ore_mime::message::{HeaderSummary, ParsedMessage};
use ore_net::FetchError;

use super::*;
use crate::graph::testing::{Graph, UPLOADS, account, at, built, message, note, note_showing};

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

fn picture(id: &str, size: usize) -> InlineImage {
    let data = file(id, size).data;
    InlineImage { content_id: format!("{id}@ore"), mime_type: "image/png".to_owned(), data }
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

fn save(
    graph: &Arc<Graph>,
    flags: Flags,
    replacing: Option<RemoteRef>,
    files: Vec<OutgoingAttachment>,
) -> Result<RemoteRef, ServerError> {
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
        flags,
        replacing,
        tries: 1,
    };
    save_draft(&account(graph).api, &save, &message)
}

#[test]
fn a_draft_is_made_in_drafts_flagged_as_it_shows_and_the_copy_it_replaces_deleted() {
    let graph = Graph::new();

    let first = save(&graph, Flags::SEEN, None, Vec::new()).unwrap();
    assert_eq!(graph.folder_of(first.as_str()).as_deref(), Some("f-drafts"));
    assert_eq!(graph.flags_of(first.as_str()), Some((true, false)));
    let summary = HeaderSummary::of_message(&graph.source_of(first.as_str()).unwrap());
    assert_eq!(summary.draft_id.as_deref(), Some("draft-1"));
    // A read, unflagged draft is what Outlook makes: nothing more is asked.
    assert_eq!(graph.asked().len(), 1);

    let second = save(&graph, Flags::FLAGGED, Some(first.clone()), Vec::new()).unwrap();
    assert_eq!(graph.folder_of(first.as_str()), None);
    assert_eq!(graph.flags_of(second.as_str()), Some((false, true)));

    // The copy it replaces gone already is passed over.
    assert!(save(&graph, Flags::SEEN, Some(first), Vec::new()).is_ok());
}

#[test]
fn a_draft_too_large_for_a_request_is_made_then_given_its_files() {
    let graph = Graph::new();
    let files = vec![file("small.pdf", 1_000), file("large.pdf", 5_000_000)];

    let draft = save(&graph, Flags::SEEN, None, files.clone()).unwrap();

    let kept: Vec<(String, usize)> =
        graph.files_of(draft.as_str()).unwrap().into_iter().map(|file| (file.name, file.data.len())).collect();
    assert_eq!(kept, vec![("small.pdf".to_owned(), 1_000), ("large.pdf".to_owned(), 5_000_000)]);
    let source = graph.source_of(draft.as_str()).unwrap();
    assert!(ParsedMessage::parse(&source).attachments().is_empty(), "its source carries no files");
}

#[test]
fn a_draft_whose_answer_never_came_is_saved_again_later() {
    let graph = Graph::new();
    graph.cut_off(FetchError::Unanswered("reset".to_owned()));

    assert!(matches!(save(&graph, Flags::SEEN, None, Vec::new()), Err(ServerError::Unavailable(_))));

    graph.heal();
    let saved = save(&graph, Flags::SEEN, None, Vec::new()).unwrap();
    assert_eq!(graph.ids_in("f-drafts"), vec![saved.as_str().to_owned()]);
}

#[test]
fn mail_goes_from_its_source_naming_its_bcc_recipients_and_outlook_files_it_in_sent() {
    let graph = Graph::new();
    let built = note(Vec::new());

    assert_eq!(send(&account(&graph).api, &built), Ok(None), "Outlook doesn't say what it calls its copy");

    let sent = graph.sent();
    assert_eq!(sent.len(), 1);
    let summary = HeaderSummary::of_message(&sent[0].source);
    assert_eq!(summary.bcc, vec![Address::new("Anan", "anan@example.org")]);
    assert_eq!(summary.message_id.as_deref(), Some(built.message_id.as_str()));
    assert_eq!(graph.ids_in("f-sentitems").len(), 1);
}

#[test]
fn mail_outlook_wont_take_is_turned_back_saying_why() {
    let graph = Graph::new();
    graph.fail_at(
        "/me/sendMail",
        400,
        r#"{"error":{"code":"ErrorMimeContentInvalid","message":"The MIME content is invalid."}}"#,
    );

    let sent = send(&account(&graph).api, &note(Vec::new()));

    assert_eq!(sent, Err(SendError::TurnedBack(ServerError::Refused("The MIME content is invalid.".to_owned()))));
}

#[test]
fn mail_too_large_for_a_request_goes_as_a_draft_given_its_files() {
    let graph = Graph::new();
    let files = vec![file("small.pdf", 2_000), file("large.pdf", 9_000_000)];
    let built = note(files);

    let kept_as = send(&account(&graph).api, &built).unwrap().expect("the draft's name is the copy's");

    let sent = graph.sent();
    assert_eq!(sent.len(), 1);
    let summary = HeaderSummary::of_message(&sent[0].source);
    assert_eq!(summary.message_id.as_deref(), Some(built.message_id.as_str()));
    assert_eq!(summary.bcc.len(), 1);
    let sizes: Vec<usize> = sent[0].files.iter().map(|file| file.data.len()).collect();
    assert_eq!(sizes, vec![2_000, 9_000_000]);
    assert!(graph.ids_in("f-drafts").is_empty());
    assert_eq!(graph.ids_in("f-sentitems"), [kept_as.as_str()]);
    let uploads = graph.asked().into_iter().filter(|request| request.url.starts_with(UPLOADS)).count();
    assert_eq!(uploads, 3);
}

#[test]
fn mail_whose_pictures_are_too_large_for_a_request_goes_as_a_draft_given_them_too() {
    let graph = Graph::new();
    let pictures = vec![picture("small", 2_000), picture("large", 5_000_000)];
    let note = built(note_showing(pictures.clone(), vec![file("terms.pdf", 1_000)]));

    send(&account(&graph).api, &note).unwrap();

    let sent = graph.sent();
    assert_eq!(sent.len(), 1);
    let source = ParsedMessage::parse(&sent[0].source);
    let html = source.body().html.as_deref().unwrap_or_default();
    assert!(html.contains("cid:small@ore") && html.contains("cid:large@ore"), "shown where they were: {html}");
    assert!(source.inline_images().is_empty(), "too large to go with it");
    let given: Vec<_> = sent[0].files.iter().map(|f| (f.name.as_str(), f.shown_as.as_deref(), f.data.len())).collect();
    let large = ("image.png", Some("large@ore"), 5_000_000);
    assert_eq!(given, [("image.png", Some("small@ore"), 2_000), large, ("terms.pdf", None, 1_000)]);
    assert_eq!(sent[0].files[1].data, pictures[1].data.to_vec());
}

#[test]
fn mail_too_large_for_its_files_alone_goes_with_its_pictures_in_it() {
    let graph = Graph::new();
    let note = built(note_showing(vec![picture("logo", 2_000)], vec![file("large.pdf", 5_000_000)]));

    send(&account(&graph).api, &note).unwrap();

    let sent = graph.sent();
    assert_eq!(ParsedMessage::parse(&sent[0].source).inline_images().len(), 1);
    assert_eq!(sent[0].files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["large.pdf"]);
}

#[test]
fn a_large_message_whose_file_failed_to_go_is_turned_back_its_draft_deleted() {
    let graph = Graph::new();
    graph.cut_off_at(UPLOADS, FetchError::Unreachable("offline".to_owned()));

    let sent = send(&account(&graph).api, &note(vec![file("large.pdf", 5_000_000)]));

    assert!(matches!(sent, Err(SendError::TurnedBack(ServerError::Unavailable(_)))), "{sent:?}");
    assert!(graph.ids_in("f-drafts").is_empty());
    assert!(graph.sent().is_empty());
}

#[test]
fn a_large_message_sent_again_first_deletes_what_the_try_before_left() {
    let graph = Graph::new();
    let built = note(vec![file("large.pdf", 5_000_000)]);
    let mut left = built.senders_copy();
    left.take_files();
    let api = account(&graph).api;
    api.create("/me/mailFolders/drafts/messages", "text/plain", STANDARD.encode(left.bytes()).into_bytes()).unwrap();

    send(&api, &built).unwrap();

    assert!(graph.ids_in("f-drafts").is_empty());
    assert_eq!(graph.sent().len(), 1);
}

#[test]
fn a_large_message_whose_sending_went_unanswered_may_have_gone() {
    let graph = Graph::new();
    graph.cut_off_at("/send", FetchError::Unanswered("reset".to_owned()));

    let sent = send(&account(&graph).api, &note(vec![file("large.pdf", 5_000_000)]));

    assert!(matches!(sent, Err(SendError::Uncertain(_))), "{sent:?}");
}

#[test]
fn a_message_too_large_without_its_files_is_refused() {
    let graph = Graph::new();
    let long = OutgoingMessage { text: "a".repeat(MOST_INLINE), ..note_showing(Vec::new(), Vec::new()) };

    let sent = send(&account(&graph).api, &built(long));

    assert!(matches!(sent, Err(SendError::TurnedBack(ServerError::Refused(why))) if why.contains("larger")));
    assert!(graph.asked().is_empty());
}
