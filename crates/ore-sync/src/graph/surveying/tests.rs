use ore_core::{RemoteMailboxId, SyncCursor};

use super::*;
use crate::Session;
use crate::graph::testing::{Failure, Graph, account, at, message};
use crate::session::learn;

const INBOX: &str = "f-inbox";

fn put(graph: &Graph, subject: &str, folder: &str, second: i64) -> String {
    graph.put(&message("Ploy <ploy@example.com>", subject, &format!("{subject}@example.com")), folder, at(second))
}

fn named(ids: &[&String]) -> Vec<RemoteRef> {
    ids.iter().map(|id| RemoteRef::new(id.as_str())).collect()
}

/// How far `folder` was read, up to the present and back to what came at `back`.
fn read_back_to(state: &mut SyncState, folder: &str, back: i64) {
    let json = format!(r#"graph1:{{"back":{back},"phase":{{"Rounds":{{"link":"https://graph.microsoft.com/d"}}}}}}"#);
    let progress = Progress {
        cursor: Some(SyncCursor::new(json)),
        reached_end: false,
        new_since: Some(at(back)),
        ..Progress::default()
    };
    state.mailboxes.insert(RemoteMailboxId::new(folder), progress);
}

#[test]
fn an_account_stands_as_its_mail_is_filed_and_flagged_in_the_folders_ore_shows() {
    let graph = Graph::new();
    let read = put(&graph, "Read", INBOX, 10);
    let flagged = put(&graph, "Flagged", "f-archive", 20);
    let hidden = put(&graph, "Going", "f-outbox", 30);
    graph.set_read(&read, true);
    graph.set_flagged(&flagged, true);

    let survey = account(&graph).session().survey(&SyncState::default()).unwrap().unwrap();

    let standing =
        |folder: &str, flags| Standing { mailboxes: vec![RemoteMailboxId::new(folder)], flags, category: None };
    assert_eq!(survey.standings.len(), 2);
    assert_eq!(survey.standings[&RemoteRef::new(read.as_str())], standing(INBOX, Flags::SEEN));
    assert_eq!(survey.standings[&RemoteRef::new(flagged.as_str())], standing("f-archive", Flags::FLAGGED));
    assert!(!survey.standings.contains_key(&RemoteRef::new(hidden.as_str())));
    assert!(survey.unsaid.is_empty());
}

#[test]
fn what_ore_lacks_of_what_a_folder_was_read_back_to_is_lacking_and_what_is_flagged() {
    let graph = Graph::new();
    put(&graph, "Old", INBOX, 10);
    let old_flagged = put(&graph, "Old and flagged", INBOX, 20);
    graph.set_flagged(&old_flagged, true);
    let thrown_away = put(&graph, "Flagged and thrown away", "f-deleteditems", 30);
    graph.set_flagged(&thrown_away, true);
    let passed_over = put(&graph, "Passed over", INBOX, 40);
    let known = put(&graph, "Known", INBOX, 50);
    let deleted = put(&graph, "Deleted here", INBOX, 60);
    put(&graph, "Yet to be read", "f-archive", 70);
    let mut state = SyncState::default();
    learn(&mut state.known, [RemoteRef::new(known.as_str())]);
    state.let_go.insert(RemoteRef::new(deleted.as_str()));
    read_back_to(&mut state, INBOX, 40);

    let survey = account(&graph).session().survey(&state).unwrap().unwrap();

    assert_eq!(survey.lacking, named(&[&passed_over, &old_flagged]), "the newest first");
}

#[test]
fn a_large_account_is_listed_page_after_page_behind_what_the_person_asks() {
    let graph = Graph::new();
    let count = 1_100;
    for n in 0..count {
        put(&graph, &format!("Note {n}"), INBOX, n);
    }
    let mut session = account(&graph).session();
    session.mailboxes().unwrap();
    let asked = graph.asked().len();

    let survey = session.survey(&SyncState::default()).unwrap().unwrap();

    assert_eq!(survey.standings.len(), usize::try_from(count).unwrap());
    assert_eq!(graph.asked().len(), asked + 3);
}

/// Half a list would have everything it left out read again.
#[test]
fn a_list_outlook_loses_its_place_in_says_nothing() {
    let graph = Graph::new();
    for n in 0..600 {
        put(&graph, &format!("Note {n}"), INBOX, n);
    }
    graph.fail(Failure::refusing(410, "syncStateNotFound").at("skip"));
    assert!(matches!(account(&graph).session().survey(&SyncState::default()), Err(ServerError::Garbled(_))));
}
