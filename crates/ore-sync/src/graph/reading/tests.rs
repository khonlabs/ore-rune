use std::sync::Arc;

use ore_core::{Flags, RemoteMailboxId, ServerError};
use ore_net::FetchError;

use super::*;
use crate::graph::folders;
use crate::graph::testing::{Failure, Graph, account, at, message};

const INBOX: &str = "f-inbox";

/// What the store holds of one folder, as far as reading goes: what it read, and how far.
struct Held {
    folder: RemoteMailboxId,
    state: SyncState,
}

impl Held {
    fn of(folder: &str) -> Self {
        Self { folder: RemoteMailboxId::new(folder), state: SyncState::default() }
    }

    /// Takes `changes` in as the store applies them.
    fn take(&mut self, changes: &ChangeSet) {
        self.state.known.extend(changes.upserts.iter().map(|header| header.reference.clone()));
        for gone in &changes.vanished {
            self.state.known.remove(gone);
        }
        for (moved, to) in &changes.placements {
            if !to.contains(&self.folder) {
                self.state.known.remove(moved);
            }
        }
        if let Some(cursor) = &changes.cursor {
            self.state.progress.cursor = Some(cursor.clone());
        }
        self.state.progress.reached_end |= changes.reached_end;
    }

    /// Reads on until Graph has no more to say: each change set read.
    fn sync(&mut self, graph: &Arc<Graph>) -> Vec<ChangeSet> {
        let api = account(graph).api;
        let folders = folders::list(&api).unwrap();
        let mut read = Vec::new();
        loop {
            let changes = sync(&api, &folders, &self.folder, &self.state).unwrap();
            self.take(&changes);
            let more = changes.more();
            read.push(changes);
            if !more {
                return read;
            }
        }
    }

    fn older(&mut self, graph: &Arc<Graph>) -> ChangeSet {
        let api = account(graph).api;
        let changes = older(&api, &folders::list(&api).unwrap(), &self.folder, &self.state).unwrap();
        self.take(&changes);
        changes
    }

    fn cursor(&self) -> Cursor {
        Cursor::of(self.state.progress.cursor.as_ref().unwrap()).unwrap()
    }

    fn holds(&self, id: &str) -> bool {
        self.state.known.contains(&RemoteRef::new(id))
    }
}

/// Graph with `count` messages in the Inbox, a minute apart, the newest last: their ids.
fn filled(count: usize) -> (Arc<Graph>, Vec<String>) {
    let graph = Graph::new();
    let ids = (0..count)
        .map(|n| {
            graph.put(
                &message("Ploy <ploy@example.com>", &format!("Note {n}"), &format!("{n}@x")),
                INBOX,
                at(60 * n as i64),
            )
        })
        .collect();
    (graph, ids)
}

fn upserted(read: &[ChangeSet]) -> Vec<String> {
    read.iter().flat_map(|changes| changes.upserts.iter().map(|header| header.reference.as_str().to_owned())).collect()
}

#[test]
fn a_folder_read_for_the_first_time_lists_its_newest_mail_a_batch_at_a_time() {
    let (graph, ids) = filled(FIRST_READ + 30);
    let mut held = Held::of(INBOX);

    let read = held.sync(&graph);

    let newest: Vec<&String> = ids.iter().rev().take(FIRST_READ).collect();
    assert_eq!(upserted(&read).iter().collect::<Vec<_>>(), newest);
    assert!(read.iter().all(|changes| changes.upserts.len() <= BATCH));
    assert!(!held.state.progress.reached_end);
    assert_eq!(held.cursor().back, Some(at(60 * 30).as_second()));
    assert!(matches!(held.cursor().phase, Phase::Rounds { .. }));
}

#[test]
fn a_small_folder_is_read_to_its_oldest_message() {
    let (graph, ids) = filled(3);
    let mut held = Held::of(INBOX);

    let read = held.sync(&graph);

    assert_eq!(upserted(&read), ids.iter().rev().cloned().collect::<Vec<_>>());
    assert!(held.state.progress.reached_end);
    assert!(read.iter().all(|changes| changes.vanished.is_empty() && changes.placements.is_empty()));
}

#[test]
fn what_changes_in_a_folder_is_read_in_rounds_after() {
    let (graph, ids) = filled(3);
    graph.folder("f-ore", "Ore", "f-msgfolderroot");
    let mut held = Held::of(INBOX);
    held.sync(&graph);

    let new = graph.put(&message("Anan <anan@example.org>", "New", "new@x"), INBOX, at(1_000));
    graph.set_read(&ids[0], true);
    graph.set_flagged(&ids[0], true);
    graph.move_to(&ids[1], "f-ore");
    graph.delete(&ids[2]);
    let read = held.sync(&graph);

    assert_eq!(upserted(&read), vec![new.clone()]);
    let flags: Vec<_> = read.iter().flat_map(|changes| changes.flags.clone()).collect();
    assert_eq!(flags, vec![(RemoteRef::new(ids[0].as_str()), Flags::SEEN.union(Flags::FLAGGED))]);
    let placements: Vec<_> = read.iter().flat_map(|changes| changes.placements.clone()).collect();
    assert_eq!(placements, vec![(RemoteRef::new(ids[1].as_str()), vec![RemoteMailboxId::new("f-ore")])]);
    let vanished: Vec<_> = read.iter().flat_map(|changes| changes.vanished.clone()).collect();
    assert_eq!(vanished, vec![RemoteRef::new(ids[2].as_str())]);
    assert!(held.holds(&new) && held.holds(&ids[0]) && !held.holds(&ids[1]));
}

#[test]
fn mail_moved_where_ore_doesnt_show_vanishes() {
    let (graph, ids) = filled(1);
    let mut held = Held::of(INBOX);
    held.sync(&graph);

    graph.move_to(&ids[0], "f-outbox");
    let read = held.sync(&graph);

    let vanished: Vec<_> = read.iter().flat_map(|changes| changes.vanished.clone()).collect();
    assert_eq!(vanished, vec![RemoteRef::new(ids[0].as_str())]);
}

#[test]
fn mail_older_than_the_folders_mail_here_is_left_to_reading_back() {
    let (graph, _) = filled(FIRST_READ + 1);
    let mut held = Held::of(INBOX);
    held.sync(&graph);

    let old = graph.put(&message("Ploy <ploy@example.com>", "Old", "old@x"), INBOX, at(-60));
    let read = held.sync(&graph);

    assert!(upserted(&read).is_empty());
    assert!(!held.holds(&old));
}

#[test]
fn a_draft_changed_in_place_is_read_again_whole() {
    let graph = Graph::new();
    let mut held = Held::of("f-drafts");
    let api = account(&graph).api;
    let draft = api.create(
        "/me/mailFolders/drafts/messages",
        "text/plain",
        b"RnJvbTogTWUgPG1lQG91dGxvb2suY29tPg0KU3ViamVjdDogRHJhZnQNCg0KSGkNCg==".to_vec(),
    );
    let draft: serde_json::Value = serde_json::from_slice(&draft.unwrap()).unwrap();
    held.sync(&graph);

    graph.set_flagged(draft["id"].as_str().unwrap(), true);
    let read = held.sync(&graph);

    assert_eq!(upserted(&read), vec![draft["id"].as_str().unwrap().to_owned()]);
    assert_eq!(read[0].upserts[0].flags, Flags::SEEN.union(Flags::FLAGGED).union(Flags::DRAFT));
}

/// Its listing says nothing of what changed past how it starts: its version says that something did.
#[test]
fn a_draft_written_on_in_elsewhere_comes_in_another_version() {
    let graph = Graph::new();
    let mut held = Held::of("f-drafts");
    let plans = message("Me <me@outlook.com>", "Plans", "d@x");
    let id = graph.put(&plans, "f-drafts", at(0));
    graph.set_draft(&id);
    let first = held.sync(&graph)[0].upserts[0].clone();
    assert!(first.version.is_some());

    graph.rewrite(&id, &plans);
    let read = held.sync(&graph);
    assert_eq!(upserted(&read), vec![id]);
    let second = read[0].upserts[0].clone();
    assert_ne!(second.version, first.version);
    assert_eq!(Header { version: None, ..second }, Header { version: None, ..first });
}

#[test]
fn a_draft_sent_elsewhere_is_read_again_whole_where_it_went() {
    let graph = Graph::new();
    let mut held = Held::of("f-drafts");
    let draft = graph.put(&message("Me <me@outlook.com>", "Plans", "d@x"), "f-drafts", at(0));
    held.sync(&graph);

    // Sent from a phone, say: Outlook keeps its name, and what it says may have changed on the way.
    graph.move_to(&draft, "f-sentitems");
    let read = held.sync(&graph);

    assert_eq!(upserted(&read), vec![draft.clone()], "not only placed there");
    assert_eq!(read[0].upserts[0].mailboxes, vec![RemoteMailboxId::new("f-sentitems")]);
    assert!(read.iter().all(|changes| changes.placements.is_empty()));
}

#[test]
fn messages_that_left_the_folder_before_its_first_round_are_found_where_they_went() {
    let (graph, ids) = filled(3);
    let mut held = Held::of(INBOX);
    let api = account(&graph).api;
    let folders = folders::list(&api).unwrap();
    // The listing reads the folder whole; the first round comes next.
    let listed = sync(&api, &folders, &held.folder, &held.state).unwrap();
    held.take(&listed);

    graph.move_to(&ids[0], "f-archive");
    graph.delete(&ids[1]);
    let read = held.sync(&graph);

    let placements: Vec<_> = read.iter().flat_map(|changes| changes.placements.clone()).collect();
    assert_eq!(placements, vec![(RemoteRef::new(ids[0].as_str()), vec![RemoteMailboxId::new("f-archive")])]);
    let vanished: Vec<_> = read.iter().flat_map(|changes| changes.vanished.clone()).collect();
    assert_eq!(vanished, vec![RemoteRef::new(ids[1].as_str())]);
    assert!(held.holds(&ids[2]));
}

#[test]
fn a_round_graph_forgot_starts_the_first_again_forgetting_nothing() {
    let (graph, ids) = filled(2);
    let mut held = Held::of(INBOX);
    held.sync(&graph);

    graph.forget_rounds();
    graph.set_read(&ids[1], true);
    let read = held.sync(&graph);

    assert!(read.iter().all(|changes| !changes.reset && changes.vanished.is_empty()));
    let flags: Vec<_> = read.iter().flat_map(|changes| changes.flags.clone()).collect();
    assert!(flags.contains(&(RemoteRef::new(ids[1].as_str()), Flags::SEEN)), "{flags:?}");
    assert!(held.holds(&ids[0]) && held.holds(&ids[1]));
    assert!(matches!(held.cursor().phase, Phase::Rounds { .. }));
}

#[test]
fn a_folder_gone_is_refused() {
    let graph = Graph::new();
    graph.folder("f-ore", "Ore", "f-msgfolderroot");
    let api = account(&graph).api;
    let folders = folders::list(&api).unwrap();
    graph.remove_folder("f-ore");

    let read = sync(&api, &folders, &RemoteMailboxId::new("f-ore"), &SyncState::default());

    assert_eq!(read, Err(ServerError::Refused("Outlook no longer has this folder.".to_owned())));
}

#[test]
fn older_mail_is_read_back_a_batch_at_a_time_to_the_oldest() {
    let (graph, ids) = filled(FIRST_READ + BATCH + 10);
    let mut held = Held::of(INBOX);
    held.sync(&graph);

    let first = held.older(&graph);
    let second = held.older(&graph);

    assert_eq!(first.reading, Reading::Back);
    assert_eq!(first.upserts.len(), BATCH);
    assert!(!first.reached_end);
    assert_eq!(first.upserts[0].reference.as_str(), ids[59]);
    assert_eq!(second.upserts.len(), 10);
    assert!(second.reached_end);
    assert!(ids.iter().all(|id| held.holds(id)));
    // Reading back leaves the rounds where they were.
    assert!(matches!(held.cursor().phase, Phase::Rounds { .. }));
}

#[test]
fn reading_back_under_a_cursor_this_session_didnt_write_changes_nothing() {
    let (graph, _) = filled(1);
    let mut held = Held::of(INBOX);
    held.state.progress.cursor = Some(SyncCursor::new("imap:1"));

    let changes = held.older(&graph);

    assert!(changes.upserts.is_empty() && changes.cursor.is_none() && !changes.reached_end);
}

#[test]
fn messages_read_again_are_upserts_where_ore_shows_them_and_vanished_elsewhere() {
    let (graph, ids) = filled(3);
    let api = account(&graph).api;
    let folders = folders::list(&api).unwrap();
    graph.move_to(&ids[1], "f-syncissues");
    graph.delete(&ids[2]);

    let references: Vec<RemoteRef> = ids.iter().map(|id| RemoteRef::new(id.as_str())).collect();
    let changes = refetch(&api, &folders, &references).unwrap();

    assert_eq!(changes.scope, SyncScope::Account);
    assert_eq!(changes.upserts.len(), 1);
    assert_eq!(changes.upserts[0].reference, references[0]);
    let mut vanished = changes.vanished;
    vanished.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    assert_eq!(vanished, vec![references[1].clone(), references[2].clone()]);
}

#[test]
fn a_message_is_read_whole_as_its_source() {
    let (graph, ids) = filled(1);
    let api = account(&graph).api;

    assert_eq!(source(&api, &RemoteRef::new(ids[0].as_str())).unwrap(), graph.source_of(&ids[0]).unwrap());
    assert!(matches!(source(&api, &RemoteRef::new("gone")), Err(ServerError::Refused(_))));

    assert_eq!(graph.asked()[0].takes, LONGEST_SOURCE);
    graph.fail(Failure::cut_off(FetchError::TooLarge));
    let refused = source(&api, &RemoteRef::new(ids[0].as_str()));
    assert_eq!(refused, Err(ServerError::Refused("It’s larger than Ore reads.".to_owned())));
}
