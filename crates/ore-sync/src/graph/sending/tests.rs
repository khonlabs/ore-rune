use std::sync::Arc;

use ore_core::{Address, InlineImage, OutgoingAttachment, OutgoingMessage, Timestamp};
use ore_mime::message::{HeaderSummary, ParsedMessage};
use ore_net::FetchError;

use super::*;
use crate::graph::attaching::MOST_INLINE;
use crate::graph::testing::{Copy, Failure, Graph, Pace, UPLOADS, account, built, note, note_showing};

/// The Message-ID Outlook sends mail under where it gives it one of its own.
const ITS_OWN: &str = "OUTLOOKS-OWN@prod.outlook.test";

fn file(name: &str, size: usize) -> OutgoingAttachment {
    let data: Vec<u8> = (0..size).map(|n| (n % 251) as u8).collect();
    OutgoingAttachment { name: name.to_owned(), mime_type: "application/pdf".to_owned(), data: data.into() }
}

fn picture(id: &str, size: usize) -> InlineImage {
    let data = file(id, size).data;
    InlineImage { content_id: format!("{id}@ore"), mime_type: "image/png".to_owned(), data }
}

/// A connection that broke off once the request had gone out.
fn cut_off() -> Failure {
    Failure::cut_off(FetchError::Unanswered("reset".to_owned()))
}

/// A connection that couldn't be made.
fn offline() -> Failure {
    Failure::cut_off(FetchError::Unreachable("offline".to_owned()))
}

/// `message` as it is looked for.
fn sought(message: &Built) -> Sought {
    Sought { message_id: message.message_id.clone(), since: Timestamp::UNIX_EPOCH, sent: None, goes_in_doubt: false }
}

/// The draft `message` is put together as on `graph`, with nothing of it there before.
fn prepared(graph: &Arc<Graph>, message: &Built) -> RemoteRef {
    match prepare(&account(graph).api, message, &Left::Nothing, &sought(message)) {
        Ok(Prepared::Ready(draft)) => draft,
        other => panic!("put together: {other:?}"),
    }
}

/// `message` put together on `graph` and sent: the name of its copy.
fn sent(graph: &Arc<Graph>, message: &Built) -> RemoteRef {
    let draft = prepared(graph, message);
    send(&account(graph).api, &draft, false).unwrap();
    draft
}

fn went(message_id: &str, kept_as: &RemoteRef) -> Receipt {
    Receipt { message_id: message_id.to_owned(), kept_as: Some(kept_as.clone()) }
}

#[test]
fn mail_is_put_together_as_a_draft_naming_its_bcc_recipients_and_sent_by_its_name() {
    let graph = Graph::new();
    let note = note(Vec::new());

    let draft = prepared(&graph, &note);
    assert_eq!(graph.ids_in("f-drafts"), [draft.as_str()]);
    assert_eq!(graph.asked().len(), 1);
    assert!(graph.sent().is_empty(), "nothing goes yet");

    send(&account(&graph).api, &draft, false).unwrap();
    assert_eq!(graph.asked().len(), 2);
    let sent = graph.sent();
    assert_eq!(sent.len(), 1);
    let summary = HeaderSummary::of_message(&sent[0].source);
    assert_eq!(summary.bcc, vec![Address::new("Anan", "anan@example.org")]);
    assert_eq!(summary.message_id.as_deref(), Some(note.message_id.as_str()));
    assert!(graph.ids_in("f-drafts").is_empty());
    assert_eq!(graph.ids_in("f-sentitems"), [draft.as_str()], "its copy keeps the draft's name");
}

#[test]
fn mail_too_large_for_a_request_is_given_its_files_before_it_goes() {
    let graph = Graph::new();
    let note = note(vec![file("small.pdf", 2_000), file("large.pdf", 9_000_000)]);

    sent(&graph, &note);

    let sent = graph.sent();
    assert_eq!(sent.len(), 1);
    let summary = HeaderSummary::of_message(&sent[0].source);
    assert_eq!(summary.message_id.as_deref(), Some(note.message_id.as_str()));
    assert_eq!(summary.bcc.len(), 1);
    let sizes: Vec<usize> = sent[0].files.iter().map(|file| file.data.len()).collect();
    assert_eq!(sizes, vec![2_000, 9_000_000]);
    let uploads = graph.asked().into_iter().filter(|request| request.url.starts_with(UPLOADS)).count();
    assert_eq!(uploads, 3);
}

#[test]
fn mail_whose_pictures_are_too_large_for_a_request_is_given_them_too() {
    let graph = Graph::new();
    let pictures = vec![picture("small", 2_000), picture("large", 5_000_000)];
    let note = built(note_showing(pictures.clone(), vec![file("terms.pdf", 1_000)]));

    sent(&graph, &note);

    let sent = graph.sent();
    assert_eq!(sent.len(), 1);
    let source = ParsedMessage::parse(&sent[0].source);
    let html = source.body().html.as_deref().unwrap_or_default();
    assert!(html.contains("cid:small@ore") && html.contains("cid:large@ore"), "shown where they were: {html}");
    assert!(source.body().attachments.is_empty(), "too large to go with it");
    let given: Vec<_> = sent[0].files.iter().map(|f| (f.name.as_str(), f.shown_as.as_deref(), f.data.len())).collect();
    let large = ("image.png", Some("large@ore"), 5_000_000);
    assert_eq!(given, [("image.png", Some("small@ore"), 2_000), large, ("terms.pdf", None, 1_000)]);
    assert_eq!(sent[0].files[1].data, pictures[1].data.to_vec());
}

#[test]
fn mail_too_large_for_its_files_alone_goes_with_its_pictures_in_it() {
    let graph = Graph::new();
    let note = built(note_showing(vec![picture("logo", 2_000)], vec![file("large.pdf", 5_000_000)]));

    sent(&graph, &note);

    let sent = graph.sent();
    assert_eq!(ParsedMessage::parse(&sent[0].source).content().body.images.len(), 1);
    assert_eq!(sent[0].files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["large.pdf"]);
}

#[test]
fn a_message_too_large_without_its_files_is_refused_before_outlook_is_asked() {
    let graph = Graph::new();
    let long = built(OutgoingMessage { text: "a".repeat(MOST_INLINE), ..note_showing(Vec::new(), Vec::new()) });

    let unfinished = prepare(&account(&graph).api, &long, &Left::Nothing, &sought(&long)).unwrap_err();

    assert!(matches!(&unfinished.why, SendError::TurnedBack(ServerError::Refused(why)) if why.contains("larger")));
    assert!(graph.asked().is_empty());
}

#[test]
fn a_message_that_couldnt_be_put_together_says_what_is_left_of_it() {
    let large = note(vec![file("large.pdf", 5_000_000)]);
    let refused = || SendError::TurnedBack(ServerError::Refused("detail".to_owned()));
    let at_making = |failure: Failure| failure.at("/me/mailFolders/drafts/messages");

    let graph = Graph::new();
    let fails = |failure: Failure| {
        graph.fail(failure);
        let unfinished = prepare(&account(&graph).api, &large, &Left::Nothing, &sought(&large)).unwrap_err();
        graph.heal();
        unfinished
    };
    let turned_back = fails(at_making(Failure::refusing(400, "ErrorMimeContentInvalid")));
    assert_eq!(turned_back, Unfinished { why: refused(), left: Some(Left::Nothing) });
    for unheard in [cut_off(), Failure::refusing(500, "InternalServerError")] {
        let unfinished = fails(at_making(unheard));
        assert!(matches!(unfinished.why, SendError::Uncertain(_)), "{unfinished:?}");
        assert_eq!(unfinished.left, Some(Left::Unnamed), "it may be there");
    }

    let unfinished = fails(offline().at(UPLOADS));
    assert!(matches!(unfinished.why, SendError::TurnedBack(ServerError::Unavailable(_))), "{unfinished:?}");
    assert_eq!(unfinished.left, Some(Left::Nothing));
    assert!(graph.ids_in("f-drafts").is_empty(), "without its file, it is deleted");

    // Everything fails from the file on.
    graph.fail(offline().at("/me/messages/"));
    let unfinished = fails(offline().at(UPLOADS));
    let [half] = &graph.ids_in("f-drafts")[..] else { panic!("one is left") };
    assert_eq!(unfinished.left, Some(Left::Spoiled(RemoteRef::new(half.as_str()))));
    assert!(graph.sent().is_empty());
}

#[test]
fn what_an_earlier_try_left_is_taken_away_before_another_is_made() {
    let note = note(Vec::new());
    for left in [|_| Left::Unnamed, Left::Spoiled] {
        let graph = Graph::new();
        let before = prepared(&graph, &note);
        // Ore closed as another was made, too, whose name it never heard.
        prepared(&graph, &note);

        let again = prepare(&account(&graph).api, &note, &left(before.clone()), &sought(&note)).unwrap();

        let [draft] = &graph.ids_in("f-drafts")[..] else { panic!("one draft: {:?}", graph.ids_in("f-drafts")) };
        assert_eq!(again, Prepared::Ready(RemoteRef::new(draft.as_str())));
        assert_ne!(draft, before.as_str());
    }
}

#[test]
fn a_message_that_turns_out_to_have_gone_isnt_put_together_again() {
    let note = note(Vec::new());
    for copy in [Copy::Alike, Copy::Renamed, Copy::Anew] {
        let graph = Graph::new();
        graph.file_copies(copy);
        let draft = sent(&graph, &note);

        let again = prepare(&account(&graph).api, &note, &Left::Spoiled(draft), &sought(&note));

        let copy_id = RemoteRef::new(graph.ids_in("f-sentitems")[0].as_str());
        let message_id = if copy == Copy::Renamed { ITS_OWN } else { &note.message_id };
        assert_eq!(again, Ok(Prepared::Went(went(message_id, &copy_id))), "{copy:?}");
        assert!(graph.ids_in("f-drafts").is_empty());
    }
}

#[test]
fn a_message_isnt_put_together_again_while_outlook_is_still_sending_it_or_cant_say() {
    let graph = Graph::new();
    graph.send_at(Pace::Later { marked: true });
    let note = note(Vec::new());
    let left = Left::Spoiled(sent(&graph, &note));

    let untold = Ok(Prepared::Untold("Outlook is still sending it.".to_owned()));
    assert_eq!(prepare(&account(&graph).api, &note, &left, &sought(&note)), untold);
    for failure in [offline(), Failure::refusing(500, "InternalServerError").at("/me/messages/")] {
        graph.fail(failure);
        let unfinished = prepare(&account(&graph).api, &note, &left, &sought(&note)).unwrap_err();
        graph.heal();
        assert!(matches!(unfinished.why, SendError::TurnedBack(ServerError::Unavailable(_))), "{unfinished:?}");
        assert_eq!(unfinished.left, None, "as it was");
    }
    assert_eq!(graph.ids_in("f-drafts").len(), 1);

    let in_doubt = Sought { goes_in_doubt: true, ..sought(&note) };
    let another = prepare(&account(&graph).api, &note, &left, &in_doubt);
    assert!(matches!(another, Ok(Prepared::Ready(_))), "the person has it go all the same: {another:?}");
}

#[test]
fn a_draft_outlook_wont_send_is_deleted_and_says_why() {
    let graph = Graph::new();
    let draft = prepared(&graph, &note(Vec::new()));
    let refusal = || Failure::refusing(400, "ErrorInvalidRecipients").at("/send");
    let why = || SendError::TurnedBack(ServerError::Refused("detail".to_owned()));

    graph.fail(Failure::refusing(500, "InternalServerError").at(&format!("messages/{draft}")));
    graph.fail(refusal());
    // It can't even be looked at: whether an earlier try sent it isn't known.
    assert!(matches!(send(&account(&graph).api, &draft, true).unwrap_err().why, SendError::Uncertain(_)));
    graph.heal();

    graph.fail(refusal());
    let refused = send(&account(&graph).api, &draft, true).unwrap_err();
    assert_eq!(refused, Unfinished { why: why(), left: Some(Left::Nothing) });
    assert!(graph.ids_in("f-drafts").is_empty());
    assert!(graph.sent().is_empty());
}

#[test]
fn a_draft_turned_back_for_now_stays_to_be_sent_by_its_name() {
    let graph = Graph::new();
    let draft = prepared(&graph, &note(Vec::new()));
    for failure in [offline(), Failure::refusing(429, "ApplicationThrottled").retry_after(1)] {
        graph.fail(failure.at("/send"));
        let unfinished = send(&account(&graph).api, &draft, true).unwrap_err();
        graph.heal();
        assert!(matches!(&unfinished.why, SendError::TurnedBack(error) if error.stops_all()), "{unfinished:?}");
        assert_eq!(unfinished.left, None);
        assert_eq!(graph.ids_in("f-drafts"), [draft.as_str()]);
    }
    assert_eq!(send(&account(&graph).api, &draft, true), Ok(()));
}

#[test]
fn a_draft_whose_sending_went_unanswered_or_found_nothing_may_have_gone() {
    let graph = Graph::new();
    let draft = prepared(&graph, &note(Vec::new()));
    let unsure = [
        cut_off(),
        Failure::refusing(500, "InternalServerError"),
        Failure::refusing(503, "ServiceUnavailable"),
        Failure::refusing(200, ""),
        // What was sent is found nowhere for a while.
        Failure::refusing(404, "ErrorItemNotFound"),
    ];
    for failure in unsure {
        graph.fail(failure.at(&format!("/me/messages/{draft}")));
        let unfinished = send(&account(&graph).api, &draft, true).unwrap_err();
        graph.heal();
        assert!(matches!(unfinished.why, SendError::Uncertain(_)), "{unfinished:?}");
        assert_eq!(unfinished.left, None);
        assert_eq!(graph.ids_in("f-drafts"), [draft.as_str()]);
    }
}

#[test]
fn a_draft_outlook_never_was_asked_to_send_and_no_longer_has_is_made_anew() {
    let graph = Graph::new();
    let draft = prepared(&graph, &note(Vec::new()));
    graph.purge(draft.as_str());

    let unfinished = send(&account(&graph).api, &draft, false).unwrap_err();
    assert!(matches!(unfinished.why, SendError::TurnedBack(ServerError::Unavailable(_))), "{unfinished:?}");
    assert_eq!(unfinished.left, Some(Left::Spoiled(draft.clone())));

    let maybe_gone = send(&account(&graph).api, &draft, true).unwrap_err();
    assert!(matches!(maybe_gone.why, SendError::Uncertain(_)), "asked before: {maybe_gone:?}");
}

#[test]
fn a_draft_outlook_doesnt_find_to_send_and_still_has_is_no_fault_of_the_message() {
    let graph = Graph::new();
    let draft = prepared(&graph, &note(Vec::new()));
    graph.fail(Failure::refusing(404, "ErrorItemNotFound").at("/send"));
    let unfinished = send(&account(&graph).api, &draft, true).unwrap_err();
    assert!(matches!(unfinished.why, SendError::TurnedBack(ServerError::Unavailable(_))), "{unfinished:?}");
    assert_eq!(unfinished.left, Some(Left::Nothing));
    assert!(graph.ids_in("f-drafts").is_empty(), "to be made anew");
}

#[test]
fn a_draft_sent_already_isnt_sent_twice_where_outlook_refuses_it() {
    let graph = Graph::new();
    let draft = prepared(&graph, &note(Vec::new()));
    graph.fail(cut_off().at("/send").times(1).though_done());
    assert!(matches!(send(&account(&graph).api, &draft, true).unwrap_err().why, SendError::Uncertain(_)));

    assert_eq!(send(&account(&graph).api, &draft, true), Ok(()), "it went");

    assert_eq!(graph.sent().len(), 1);
}

#[test]
fn what_became_of_a_message_is_told_by_its_name_and_then_by_its_message_id() {
    let note = note(Vec::new());
    for copy in [Copy::Alike, Copy::Renamed, Copy::Anew] {
        let graph = Graph::new();
        graph.file_copies(copy);
        let draft = sent(&graph, &note);

        let settled = settle(&account(&graph).api, &draft, &note.message_id);

        let copy_id = RemoteRef::new(graph.ids_in("f-sentitems")[0].as_str());
        let message_id = if copy == Copy::Renamed { ITS_OWN } else { &note.message_id };
        assert_eq!(settled, Ok(Settled::Went(went(message_id, &copy_id))), "{copy:?}");
    }
}

#[test]
fn a_message_yet_to_go_is_a_draft_being_sent_or_found_nowhere() {
    let note = note(Vec::new());
    let paces = [
        (Pace::Later { marked: true }, Settled::Going),
        (Pace::Later { marked: false }, Settled::Draft),
        (Pace::OutOfSight, Settled::Nothing),
    ];
    for (pace, meanwhile) in paces {
        let graph = Graph::new();
        graph.send_at(pace);
        let draft = sent(&graph, &note);
        let api = account(&graph).api;

        assert_eq!(settle(&api, &draft, &note.message_id), Ok(meanwhile), "{pace:?}");
        graph.deliver();
        assert_eq!(settle(&api, &draft, &note.message_id), Ok(Settled::Went(went(&note.message_id, &draft))));
    }
}

#[test]
fn what_a_message_left_is_taken_away_unless_it_is_mail_or_being_sent() {
    let graph = Graph::new();
    let note = note(Vec::new());
    let api = account(&graph).api;
    let draft = prepared(&graph, &note);
    assert_eq!(clear(&api, &Left::Unnamed, &note.message_id), Ok(()));
    assert_eq!(clear(&api, &Left::Ready(draft), &note.message_id), Ok(()), "gone already");
    assert!(graph.ids_in("f-drafts").is_empty());

    let draft = prepared(&graph, &note);
    graph.send_elsewhere(draft.as_str());
    assert_eq!(clear(&api, &Left::Ready(draft.clone()), &note.message_id), Ok(()));
    assert_eq!(graph.ids_in("f-sentitems"), [draft.as_str()]);

    graph.send_at(Pace::Later { marked: true });
    let going = sent(&graph, &note);
    let still_there = clear(&api, &Left::Spoiled(going.clone()), &note.message_id);
    assert!(matches!(still_there, Err(ServerError::Refused(_))), "{still_there:?}");
    assert_eq!(graph.ids_in("f-drafts"), [going.as_str()]);
}
