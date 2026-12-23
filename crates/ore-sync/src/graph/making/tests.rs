use std::sync::Arc;

use ore_net::FetchError;

use super::*;
use crate::graph::testing::{Failure, Graph, Pace, account, at, message};

/// A draft on `graph`, made by Ore.
fn draft(graph: &Arc<Graph>) -> RemoteRef {
    let id = graph.put(&message("me@outlook.com", "Lunch", "lunch@x"), "f-drafts", at(0));
    graph.set_draft(&id);
    RemoteRef::new(id)
}

#[test]
fn a_draft_is_deleted_as_the_person_would_delete_it() {
    let graph = Graph::new();
    let draft = draft(&graph);
    let api = account(&graph).api;

    assert_eq!(delete(&api, &draft), Ok(Kept::Draft));

    assert_eq!(graph.asked_for(), [format!("Get /me/messages/{draft}"), format!("Delete /me/messages/{draft}")]);
    assert!(graph.ids_in("f-drafts").is_empty());
    assert!(graph.source_of(draft.as_str()).is_some(), "to be brought back for a while");
    delete(&api, &draft).expect("asked again, it does no more");
}

#[test]
fn a_draft_sent_from_another_device_is_mail_and_stays() {
    let graph = Graph::new();
    let draft = draft(&graph);
    graph.send_elsewhere(draft.as_str());

    let kept = delete(&account(&graph).api, &draft);

    assert_eq!(kept, Ok(Kept::Mail { message_id: Some("lunch@x".to_owned()) }));
    assert_eq!(graph.ids_in("f-sentitems"), [draft.as_str()]);
}

#[test]
fn a_draft_being_sent_stays_and_one_not_marked_so_reads_as_any_draft() {
    for (marked, kept) in [(true, Kept::Going), (false, Kept::Draft)] {
        let graph = Graph::new();
        graph.send_at(Pace::Later { marked });
        let (api, draft) = (account(&graph).api, draft(&graph));
        api.entrust(&format!("/me/messages/{draft}/send")).unwrap();

        assert_eq!(look(&api, &draft), Ok(kept));
        if marked {
            assert_eq!(delete(&api, &draft), Ok(Kept::Going));
            assert_eq!(graph.ids_in("f-drafts"), [draft.as_str()]);
        }
    }
}

#[test]
fn a_draft_gone_for_good_leaves_nothing_to_delete() {
    let graph = Graph::new();
    let draft = draft(&graph);
    graph.purge(draft.as_str());
    assert_eq!(delete(&account(&graph).api, &draft), Ok(Kept::Nothing));
}

#[test]
fn a_draft_that_couldnt_be_looked_at_is_not_deleted() {
    let graph = Graph::new();
    let draft = draft(&graph);
    graph.fail(Failure::cut_off(FetchError::Unreachable("offline".to_owned())).times(1));

    assert_eq!(discard(&account(&graph).api, draft.clone()), Left::Spoiled(draft.clone()));

    assert_eq!(graph.ids_in("f-drafts"), [draft.as_str()]);
    assert_eq!(discard(&account(&graph).api, draft), Left::Nothing);
}

#[test]
fn messages_are_found_by_their_message_id_in_one_folder() {
    let graph = Graph::new();
    let draft = draft(&graph);
    graph.put(&message("me@outlook.com", "Lunch", "lunch@x"), "f-sentitems", at(0));
    graph.put(&message("me@outlook.com", "Dinner", "o'clock@x"), "f-drafts", at(1));
    let api = account(&graph).api;

    assert_eq!(identified(&api, "drafts", "lunch@x"), Ok(vec![draft]));
    assert_eq!(identified(&api, "drafts", "o'clock@x").map(|found| found.len()), Ok(1));
    assert_eq!(identified(&api, "drafts", "tea@x"), Ok(Vec::new()));
}
