use std::sync::Arc;

use jiff::SignedDuration;
use ore_core::{Action, DraftId, DraftVersion, Flags, OutgoingAttachment};
use ore_net::{FetchError, Method};
use serde_json::json;

use super::{is_as_known, read_whole};
use crate::graph::messages::Message;
use crate::graph::testing::in_step::{ACCOUNT, InStep};
use crate::graph::testing::{Dropped, Failure, Graph, account, note};

/// Has draft `id` say `text` where it said `was`, as written on in Outlook on another device.
fn write_on(graph: &Graph, id: &str, was: &str, text: &str) {
    let source = String::from_utf8(graph.source_of(id).unwrap()).unwrap();
    assert!(source.contains(was), "{source}");
    graph.rewrite(id, source.replace(was, text).as_bytes());
}

/// The draft "D-1" written in Ore, saying `text`, and as Outlook has it: its id there.
fn uploaded(graph: &Arc<Graph>, text: &str) -> (InStep, String) {
    let mut ore = InStep::with(graph);
    ore.writes(text);
    ore.hands_over();
    let [draft] = graph.ids_in("f-drafts").try_into().unwrap();
    (ore, draft)
}

fn named(drafts: &[(&str, &str)]) -> Vec<(String, String)> {
    drafts.iter().map(|(name, text)| ((*name).to_owned(), (*text).to_owned())).collect()
}

#[test]
fn a_draft_sent_on_another_device_stays_sent_whatever_is_done_with_it_here_before_ore_hears() {
    type Does = fn(&mut InStep);
    let then: [(&str, Does); 3] = [
        ("written on", |ore| {
            ore.writes("Friday at noon?");
        }),
        ("thrown away", |ore| ore.store.discard_draft(&DraftId::new("D-1"), None, ore.now)),
        ("sent", |ore| {
            let id = ore.store.draft_message(&DraftId::new("D-1")).unwrap();
            let draft = ore.store.draft(id).unwrap().clone();
            ore.store.queue(draft, ore_core::Stamp { date: ore.now, unique: 9 }, ore.now).unwrap();
        }),
    ];
    for (what, does) in then {
        let graph = Graph::new();
        let (mut ore, draft) = uploaded(&graph, "Friday?");
        graph.send_elsewhere(&draft);

        does(&mut ore);
        let turn = ore.hands_over();
        assert_eq!(graph.folder_of(&draft).as_deref(), Some("f-sentitems"), "{what}");
        assert_eq!(turn.refused, [], "{what}");
        assert!(ore.is_in(&draft, "f-sentitems"), "{what}: read back at once");
        assert_eq!(ore.store.pending_work(ACCOUNT).changes, 0, "{what}");
        ore.refresh();
        assert!(ore.is_in(&draft, "f-sentitems"), "{what}");
        let written_on = if what == "written on" { 1 } else { 0 };
        assert_eq!(ore.drafts().len(), written_on, "{what}: what was written here since is a draft still");
    }
}

#[test]
fn a_draft_written_on_elsewhere_takes_the_place_of_what_it_said_here_and_nothing_is_deleted() {
    let graph = Graph::new();
    let (mut ore, draft) = uploaded(&graph, "Friday?");
    // Before Ore ever listed it.
    write_on(&graph, &draft, "Friday?", "Saturday?");
    ore.refresh();
    assert_eq!(ore.drafts(), named(&[(&draft, "Saturday?")]));
    ore.hands_over();
    assert_eq!(graph.ids_in("f-drafts"), [draft]);
}

#[test]
fn a_draft_written_on_here_and_elsewhere_is_kept_as_both() {
    // Heard of before the save here goes up, or by the copy it takes the place of being looked at.
    for hears_first in [true, false] {
        let graph = Graph::new();
        let (mut ore, draft) = uploaded(&graph, "Friday?");
        ore.refresh();
        ore.writes("Friday at noon?");
        write_on(&graph, &draft, "Friday?", "Saturday?");
        if hears_first {
            ore.refresh();
        }
        ore.hands_over();
        ore.refresh();
        let [_, saved] = graph.ids_in("f-drafts").try_into().unwrap();
        assert_eq!(ore.drafts(), named(&[(&draft, "Saturday?"), (&saved, "Friday at noon?")]), "{hears_first}");
    }
}

/// Outlook lists how a draft starts, no more.
#[test]
fn a_draft_written_on_elsewhere_past_where_its_listing_ends_is_kept_too() {
    let long = "Could we move lunch to Friday?\n".repeat(12);
    let graph = Graph::new();
    let (mut ore, draft) = uploaded(&graph, &format!("{long}Ploy"));
    write_on(&graph, &draft, "Ploy", "Ploy and Bob");
    ore.writes("Never mind.");
    ore.hands_over();
    let source = String::from_utf8(graph.source_of(&draft).unwrap()).unwrap();
    assert!(source.contains("Ploy and Bob"));
    assert_eq!(ore.drafts().len(), 2);
}

/// A flag is no writing on, and nor is what Exchange does by itself: neither leaves a draft behind.
#[test]
fn a_draft_in_another_version_that_says_the_same_is_still_the_one_written_here() {
    let graph = Graph::new();
    let (mut ore, draft) = uploaded(&graph, "Friday?");
    graph.touch(&draft);
    ore.does(Action::Flag(true), &[&draft]);
    ore.wake();
    ore.refresh();
    assert_eq!(ore.drafts(), named(&[(&draft, "Friday?")]));
    let id = ore.id(&draft).unwrap();
    assert!(ore.store.draft(id).is_some(), "written here still");
    assert!(ore.message(&draft).flags.contains(Flags::FLAGGED));

    graph.touch(&draft);
    ore.writes("Friday at noon?");
    ore.hands_over();
    ore.refresh();
    let [saved] = graph.ids_in("f-drafts").try_into().unwrap();
    assert_eq!(ore.drafts(), named(&[(&saved, "Friday at noon?")]));
    assert_eq!(ore.id(&saved), Some(id));
}

#[test]
fn a_copy_outlook_wont_delete_shows_again_and_the_person_is_told_of_nothing_they_didnt_ask() {
    let graph = Graph::new();
    let (mut ore, draft) = uploaded(&graph, "Friday?");
    graph.fail(Failure::refusing(403, "ErrorAccessDenied").at(&draft).by(Method::Delete));
    ore.writes("Friday at noon?");
    let turn = ore.hands_over();
    assert_eq!(turn.refused, []);
    assert_eq!(ore.drafts().len(), 2);
}

#[test]
fn a_draft_is_kept_though_it_cant_be_read_back() {
    let graph = Graph::new();
    let mut ore = InStep::with(&graph);
    graph.fail(Failure::cut_off(FetchError::Unreachable("offline".to_owned())).at("$batch"));
    ore.writes("Friday?");
    ore.hands_over();
    let [draft] = graph.ids_in("f-drafts").try_into().unwrap();
    assert_eq!(ore.drafts(), named(&[(&draft, "Friday?")]));

    graph.heal();
    ore.refresh();
    ore.writes("Friday at noon?");
    ore.hands_over();
    ore.refresh();
    assert_eq!((graph.ids_in("f-drafts").len(), ore.drafts().len()), (1, 1));
}

/// Not read back, it is known by what Outlook answered as it made it.
#[test]
fn a_draft_written_on_elsewhere_before_it_was_ever_read_back_is_kept() {
    type Does = fn(&mut InStep);
    let then: [(&str, Does); 3] = [
        ("thrown away", |ore| ore.store.discard_draft(&DraftId::new("D-1"), None, ore.now)),
        ("written on", |ore| {
            ore.writes("Friday at noon?");
        }),
        ("left", |_| {}),
    ];
    for (what, does) in then {
        for hears_first in [true, false] {
            let graph = Graph::new();
            let mut ore = InStep::with(&graph);
            graph.fail(Failure::cut_off(FetchError::Unreachable("offline".to_owned())).at("$batch"));
            ore.writes("Friday?");
            ore.hands_over();
            graph.heal();
            let [draft] = graph.ids_in("f-drafts").try_into().unwrap();

            write_on(&graph, &draft, "Friday?", "Saturday?");
            if hears_first {
                ore.refresh();
            }
            does(&mut ore);
            ore.hands_over();
            ore.refresh();
            let source = String::from_utf8(graph.source_of(&draft).unwrap()).unwrap();
            assert!(source.contains("Saturday?"), "{what}, heard first: {hears_first}");
            assert_eq!(graph.folder_of(&draft).as_deref(), Some("f-drafts"), "{what}, heard first: {hears_first}");
            assert!(ore.drafts().contains(&(draft, "Saturday?".to_owned())), "{what}, heard first: {hears_first}");
        }
    }
}

#[test]
fn what_a_draft_says_is_whom_it_goes_to_its_subject_its_text_and_its_files() {
    let graph = Graph::new();
    let said = |to: &str, subject: &str, text: &str| {
        let source = format!("To: {to}\r\nSubject: {subject}\r\n\r\n{text}\r\n");
        let id = graph.put(source.as_bytes(), "f-drafts", crate::graph::testing::at(0));
        graph.set_draft(&id);
        read_whole(&account(&graph).api, &[&id]).unwrap()[0].as_ref().unwrap().as_ref().unwrap().version().unwrap()
    };
    let draft = said("ploy@example.com", "Lunch", "Friday?");
    assert_eq!(draft.says_as(&said("ploy@example.com", "Lunch", " Friday?")), Some(true));
    for other in [
        said("ploy@example.com, bob@example.com", "Lunch", "Friday?"),
        said("ploy@example.com", "Dinner", "Friday?"),
        said("ploy@example.com", "Lunch", "Saturday?"),
    ] {
        assert_eq!(draft.says_as(&other), Some(false));
    }
}

/// Outlook lists the files of a message a page at a time.
#[test]
fn a_file_added_to_a_draft_that_carries_many_is_something_else_said() {
    let graph = Graph::new();
    let carrying = |count: usize| {
        let file = |number: usize| OutgoingAttachment {
            name: format!("{number}.txt"),
            mime_type: "text/plain".to_owned(),
            data: vec![b'x'; 10].into(),
        };
        let note = note((0..count).map(file).collect());
        let id = graph.put(&note.bytes(), "f-drafts", crate::graph::testing::at(0));
        graph.set_draft(&id);
        read_whole(&account(&graph).api, &[&id]).unwrap()[0].as_ref().unwrap().as_ref().unwrap().version().unwrap()
    };
    let draft = carrying(25);
    assert_eq!(draft.says_as(&carrying(25)), Some(true));
    assert_eq!(draft.says_as(&carrying(26)), Some(false));
}

#[test]
fn html_says_its_words() {
    let read = |content: &str| {
        let body = json!({ "contentType": "html", "content": content });
        super::text_of(serde_json::from_value(body).ok().as_ref())
    };
    assert_eq!(read("<html><body><p>Friday\n at <b>noon</b>?</p></body></html>"), "Friday at noon?");
    assert_eq!(read("<div>Friday at noon?</div>"), "Friday at noon?");
}

#[test]
fn what_was_sent_is_no_draft_in_any_version() {
    let read = |is_draft: bool| -> Message {
        serde_json::from_value(json!({ "id": "m1", "changeKey": "CQAAABYA7", "isDraft": is_draft })).unwrap()
    };
    let (known, before) = (DraftVersion::new("CQAAABYA7"), DraftVersion::new("CQAAABYA6 says"));
    assert_eq!(is_as_known(&read(true), Some(&known)), Some(true));
    assert_eq!(is_as_known(&read(true), None), Some(true));
    let changed = |at: &str| Message {
        created_date_time: Some("2026-12-07T02:00:00Z".to_owned()),
        last_modified_date_time: Some(at.to_owned()),
        ..read(true)
    };
    assert_eq!(is_as_known(&changed("2026-12-07T02:00:03Z"), None), Some(true));
    assert_eq!(is_as_known(&changed("2026-12-07T09:00:00Z"), None), Some(false), "written on elsewhere, it may be");
    assert_eq!(is_as_known(&changed("2026-12-07T09:00:00Z"), Some(&known)), Some(true), "as it was known since");
    assert_eq!(is_as_known(&read(false), Some(&known)), Some(false));
    assert_eq!(is_as_known(&read(false), None), Some(false));

    assert_eq!(is_as_known(&read(true), Some(&before)), None, "what it carries now isn't said");
    let whole = |says: &str| Message { says: Some(says.to_owned()), ..read(true) };
    assert_eq!(is_as_known(&whole("says"), Some(&before)), Some(true));
    assert_eq!(is_as_known(&whole("else"), Some(&before)), Some(false));
    assert_eq!(is_as_known(&whole("says"), Some(&DraftVersion::new("CQAAABYA6"))), Some(false), "never told");
}

#[test]
fn a_draft_sent_elsewhere_that_cant_be_read_back_yet_comes_once_it_can() {
    let graph = Graph::new();
    let (mut ore, draft) = uploaded(&graph, "Friday?");
    graph.send_elsewhere(&draft);
    ore.store.discard_draft(&DraftId::new("D-1"), None, ore.now);
    graph.fail(Failure::cut_off(FetchError::Unreachable("offline".to_owned())).at("/mailFolders"));
    ore.hands_over();
    assert_eq!(ore.id(&draft), None);

    graph.heal();
    ore.now += SignedDuration::from_mins(5);
    ore.refresh();
    assert!(ore.is_in(&draft, "f-sentitems"));
    assert_eq!(ore.store.pending_work(ACCOUNT).changes, 0);
}

/// Every way Exchange may keep the headers of a draft it makes.
const KEPT: [&[Dropped]; 4] =
    [&[], &[Dropped::DraftId], &[Dropped::MessageId], &[Dropped::DraftId, Dropped::MessageId]];

/// The next draft made is made, but Ore isn't told.
fn lose_an_answer(graph: &Graph) {
    let lost = Failure::cut_off(FetchError::Unanswered("reset".to_owned()));
    graph.fail(lost.by(Method::Post).at("/mailFolders").though_done().times(1));
}

#[test]
fn a_draft_stays_the_one_written_here_whatever_of_its_headers_outlook_keeps() {
    for dropped in KEPT {
        let graph = Graph::new();
        graph.drop_of_drafts(dropped);
        let (mut ore, draft) = uploaded(&graph, "Friday?");
        ore.refresh();
        assert_eq!(ore.drafts(), named(&[(&draft, "Friday?")]), "{dropped:?}");
        ore.writes("Friday at noon?");
        ore.hands_over();
        ore.refresh();
        let [draft] = graph.ids_in("f-drafts").try_into().unwrap();
        assert_eq!(ore.drafts(), named(&[(&draft, "Friday at noon?")]), "{dropped:?}");
        assert!(ore.store.draft(ore.id(&draft).unwrap()).is_some(), "{dropped:?}: with all Ore knows of it");
    }
}

#[test]
fn a_draft_uploaded_without_an_answer_is_there_once_in_the_end() {
    for dropped in KEPT {
        let graph = Graph::new();
        graph.drop_of_drafts(dropped);
        let mut ore = InStep::with(&graph);
        ore.writes("Friday?");
        lose_an_answer(&graph);
        ore.hands_over();
        assert_eq!(graph.ids_in("f-drafts").len(), 1);
        ore.refresh();
        ore.now += SignedDuration::from_mins(1);
        ore.wake();
        ore.refresh();
        // Under a Message-ID Ore never gave it, nothing tells it from one written elsewhere: it stays.
        let once = if dropped.contains(&Dropped::MessageId) { 2 } else { 1 };
        assert_eq!(graph.ids_in("f-drafts").len(), once, "{dropped:?}");
        assert_eq!(ore.drafts().len(), once, "{dropped:?}");
        let id = ore.store.draft_message(&DraftId::new("D-1")).unwrap();
        assert!(ore.store.server_copy(id).is_some_and(|_| ore.store.upload(id).is_none()), "{dropped:?}");
    }
}

#[test]
fn a_draft_thrown_away_whose_upload_was_never_answered_doesnt_come_back() {
    for dropped in [&[][..], &[Dropped::DraftId]] {
        let graph = Graph::new();
        graph.drop_of_drafts(dropped);
        let mut ore = InStep::with(&graph);
        ore.writes("Friday?");
        lose_an_answer(&graph);
        ore.hands_over();
        ore.store.discard_draft(&DraftId::new("D-1"), None, ore.now);
        ore.refresh();
        assert_eq!((ore.drafts(), graph.ids_in("f-drafts")), (vec![], vec![]), "{dropped:?}");
    }
}

/// The copy written on elsewhere, let be, carries the draft's id still while an upload before it is in
/// doubt.
#[test]
fn a_draft_written_on_elsewhere_is_never_taken_for_what_a_lost_upload_left() {
    let graph = Graph::new();
    let mut ore = InStep::with(&graph);
    ore.writes("Friday?");
    lose_an_answer(&graph);
    ore.hands_over();
    ore.now += SignedDuration::from_mins(1);
    ore.wake();
    ore.refresh();
    let [draft] = graph.ids_in("f-drafts").try_into().unwrap();

    write_on(&graph, &draft, "Friday?", "Saturday?");
    ore.writes("Friday at noon?");
    ore.hands_over();
    ore.refresh();
    let said: Vec<String> = ore.drafts().into_iter().map(|(_, text)| text).collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said.contains(&"Saturday?".to_owned()) && said.contains(&"Friday at noon?".to_owned()), "{said:?}");
    assert_eq!(graph.ids_in("f-drafts").len(), 2);
}

/// What the other device did with it is what came last, but for what was written here since.
#[test]
fn a_draft_another_device_got_to_before_ore_heard_that_it_was_made_is_as_that_device_left_it() {
    type Does = fn(&mut InStep);
    let then: [(&str, Does, usize); 3] = [
        ("left", |_| {}, 0),
        ("thrown away", |ore| ore.store.discard_draft(&DraftId::new("D-1"), None, ore.now), 0),
        (
            "written on",
            |ore| {
                ore.writes("Friday at noon?");
            },
            1,
        ),
    ];
    for (what, does, drafts_here) in then {
        for sent in [true, false] {
            let graph = Graph::new();
            let mut ore = InStep::with(&graph);
            ore.writes("Friday?");
            lose_an_answer(&graph);
            ore.hands_over();
            let [draft] = graph.ids_in("f-drafts").try_into().unwrap();
            ore.now += SignedDuration::from_mins(5);
            graph.turn_to(ore.now);
            if sent {
                graph.send_elsewhere(&draft);
            } else {
                write_on(&graph, &draft, "Friday?", "Saturday?");
            }

            does(&mut ore);
            ore.refresh();
            ore.now += SignedDuration::from_mins(5);
            ore.refresh();
            let (folder, drafts_there) = if sent { ("f-sentitems", 0) } else { ("f-drafts", 1) };
            assert!(ore.is_in(&draft, folder), "{what}, sent: {sent}");
            assert!(graph.folder_of(&draft).as_deref() == Some(folder), "{what}, sent: {sent}");
            assert_eq!(ore.drafts().len(), drafts_there + drafts_here, "{what}, sent: {sent}: {:?}", ore.drafts());
            assert_eq!(graph.ids_in("f-drafts").len(), drafts_there + drafts_here, "{what}, sent: {sent}");
        }
    }
}
