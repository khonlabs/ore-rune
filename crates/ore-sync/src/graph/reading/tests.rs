use std::sync::Arc;

use ore_core::sync::mail::Event;
use ore_core::{Draft, DraftId, Flags, Prefill, RemoteMailboxId, Rest, ServerError, Stamp, SyncCursor};
use ore_net::{FetchError, Method};
use serde_json::Value;

use super::*;
use crate::graph::cursor::FIRST_READ;
use crate::graph::testing::in_step::{ACCOUNT, InStep};
use crate::graph::testing::{Failure, Graph, account, at, message};
use crate::session::learn;
use crate::{Kept, Session, run};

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

    /// The folder `folder` read up to the present, and what came to it since `since` new.
    fn read(graph: &Arc<Graph>, folder: &str, since: i64) -> Self {
        let mut held = Self::of(folder);
        held.sync(graph);
        held.state.progress.new_since = Some(at(since));
        held
    }

    /// Takes `changes` in as the store applies them.
    fn take(&mut self, changes: &ChangeSet) {
        for header in &changes.upserts {
            let (reference, is_here) = (&header.reference, header.mailboxes.contains(&self.folder));
            self.hold(reference, is_here);
            if is_here && header.flags.contains(Flags::DRAFT) {
                self.state.drafts.insert(reference.clone());
            } else {
                self.state.drafts.remove(reference);
            }
            self.state.stand_ins.remove(reference);
        }
        for gone in &changes.vanished {
            self.state.known.remove(gone);
        }
        for (moved, to) in &changes.placements {
            self.hold(moved, to.contains(&self.folder));
        }
        if let Some(cursor) = &changes.cursor {
            self.state.progress.cursor = Some(cursor.clone());
        }
        self.state.progress.reached_end |= changes.reached_end;
    }

    fn hold(&mut self, reference: &RemoteRef, is_here: bool) {
        if is_here {
            learn(&mut self.state.known, [reference.clone()]);
        } else {
            self.state.known.remove(reference);
        }
    }

    /// Reads one change set.
    fn step(&mut self, graph: &Arc<Graph>) -> Result<ChangeSet, ServerError> {
        let account = account(graph);
        let changes = sync(&account.api, &account.cabinet, &self.folder, &self.state)?;
        self.take(&changes);
        Ok(changes)
    }

    /// Reads on until Graph has no more to say: each change set read.
    fn sync(&mut self, graph: &Arc<Graph>) -> Vec<ChangeSet> {
        let mut read = vec![self.step(graph).unwrap()];
        while read.last().unwrap().more() {
            read.push(self.step(graph).unwrap());
        }
        read
    }

    fn older(&mut self, graph: &Arc<Graph>) -> ChangeSet {
        let account = account(graph);
        let changes = older(&account.api, &account.cabinet, &self.folder, &self.state).unwrap();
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

/// `count` messages come to the Inbox a minute apart from minute `first` on, the newest last: their ids.
fn arrive(graph: &Graph, first: i64, count: usize) -> Vec<String> {
    let minutes = (first..).take(count);
    let note = |n: i64| message("Ploy <ploy@example.com>", &format!("Note {n}"), &format!("{n}@x"));
    minutes.map(|n| graph.put(&note(n), INBOX, at(60 * n))).collect()
}

/// Graph with `count` messages in the Inbox, a minute apart, the newest last: their ids.
fn filled(count: usize) -> (Arc<Graph>, Vec<String>) {
    let graph = Graph::new();
    let ids = arrive(&graph, 0, count);
    (graph, ids)
}

fn named(ids: &[&str]) -> Vec<RemoteRef> {
    ids.iter().map(|id| RemoteRef::new(*id)).collect()
}

fn upserted(read: &[ChangeSet]) -> Vec<String> {
    read.iter().flat_map(|changes| changes.upserts.iter().map(|header| header.reference.as_str().to_owned())).collect()
}

fn vanished(read: &[ChangeSet]) -> Vec<RemoteRef> {
    read.iter().flat_map(|changes| changes.vanished.clone()).collect()
}

fn placed(read: &[ChangeSet]) -> Vec<(RemoteRef, Vec<RemoteMailboxId>)> {
    read.iter().flat_map(|changes| changes.placements.clone()).collect()
}

fn came(read: &[ChangeSet]) -> Vec<RemoteRef> {
    read.iter().flat_map(|changes| changes.came.clone().unwrap()).collect()
}

/// What `read` says of the flags of message `id`, one thing after the other: those set, and those
/// cleared.
fn flags_said(read: &[ChangeSet], id: &str) -> Vec<(Flags, Flags)> {
    let changed = read.iter().flat_map(|changes| &changes.changed);
    changed.filter(|(named, _)| named.as_str() == id).map(|(_, said)| (said.set, said.clear)).collect()
}

const UNFLAGGED: Flags = Flags::empty();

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
    assert_eq!(flags_said(&read, &ids[0]), vec![(Flags::SEEN.union(Flags::FLAGGED), UNFLAGGED)]);
    assert_eq!(placed(&read), vec![(RemoteRef::new(ids[1].as_str()), vec![RemoteMailboxId::new("f-ore")])]);
    assert_eq!(vanished(&read), named(&[&ids[2]]));
    assert!(held.holds(&new) && held.holds(&ids[0]) && !held.holds(&ids[1]));
}

#[test]
fn mail_moved_where_ore_doesnt_show_vanishes() {
    let (graph, ids) = filled(1);
    let mut held = Held::of(INBOX);
    held.sync(&graph);

    graph.move_to(&ids[0], "f-outbox");
    let read = held.sync(&graph);

    assert_eq!(vanished(&read), named(&[&ids[0]]));
}

/// Graph may say of a message whose reading alone changed nothing else: what it leaves out changed no
/// more than what it doesn't name.
#[test]
fn what_an_entry_leaves_out_of_a_message_stays_as_it_is() {
    let (graph, ids) = filled(1);
    graph.set_flagged(&ids[0], true);
    let mut held = Held::of(INBOX);
    held.sync(&graph);

    graph.set_read(&ids[0], true);
    let read = held.sync(&graph);

    assert_eq!(flags_said(&read, &ids[0]), vec![(Flags::SEEN, UNFLAGGED)], "nothing of its being flagged");
}

/// A round says of a message that left only that it did: how it stands is asked with where it is.
#[test]
fn a_message_read_and_moved_elsewhere_is_both_here() {
    let (graph, ids) = filled(2);
    let mut held = Held::of(INBOX);
    held.sync(&graph);

    graph.set_read(&ids[0], true);
    graph.set_flagged(&ids[0], true);
    graph.move_to(&ids[0], "f-archive");
    let read = held.sync(&graph);

    assert_eq!(placed(&read), vec![(RemoteRef::new(ids[0].as_str()), vec![RemoteMailboxId::new("f-archive")])]);
    assert_eq!(flags_said(&read, &ids[0]), vec![(Flags::SEEN.union(Flags::FLAGGED), UNFLAGGED)]);
}

/// Graph names a message that left and came back in between as gone alone.
#[test]
fn a_message_moved_out_and_back_stays_as_it_is_now() {
    let (graph, ids) = filled(2);
    let mut held = Held::of(INBOX);
    held.sync(&graph);

    graph.move_to(&ids[0], "f-archive");
    graph.set_read(&ids[0], true);
    graph.move_to(&ids[0], INBOX);
    let read = held.sync(&graph);

    assert!(held.holds(&ids[0]) && vanished(&read).is_empty() && placed(&read).is_empty());
    assert_eq!(flags_said(&read, &ids[0]), vec![(Flags::SEEN, Flags::FLAGGED)]);

    // Gone from here for a while, it comes back so named too.
    held.state.known.remove(&RemoteRef::new(ids[0].as_str()));
    graph.move_to(&ids[0], "f-archive");
    graph.move_to(&ids[0], INBOX);
    assert_eq!(upserted(&held.sync(&graph)), vec![ids[0].clone()]);
}

/// Older than the folder was read back to, what is moved into it by hand is what someone looks for here.
#[test]
fn old_mail_moved_into_a_folder_by_hand_is_brought_and_a_mailbox_tidied_left_to_reading_back() {
    let (graph, _) = filled(FIRST_READ + 1);
    let mut held = Held::read(&graph, INBOX, 60 * FIRST_READ as i64);

    let old = arrive(&graph, -10, 2);
    let read = held.sync(&graph);
    let mut brought = upserted(&read);
    brought.sort();
    assert_eq!(brought, old);
    assert!(came(&read).is_empty(), "it was there already, elsewhere");

    arrive(&graph, -500, BY_HAND + 1);
    assert!(upserted(&held.sync(&graph)).is_empty());
}

#[test]
fn many_messages_that_came_are_read_a_lot_at_a_time_the_newest_first() {
    let (graph, _) = filled(1);
    let mut held = Held::read(&graph, INBOX, 0);

    let new = arrive(&graph, 1, 2 * BATCH + 20);
    // Outlook fails at one of the last lot, once the others are kept.
    graph.fail(Failure::cut_off(FetchError::Unreachable("no route to host".to_owned())).after(1 + 2 * 4));
    let first = held.step(&graph).unwrap();
    assert_eq!((first.upserts.len(), first.rest(at(0))), (BATCH, Rest::New));
    assert_eq!(held.step(&graph).unwrap().upserts.len(), BATCH);
    assert!(held.step(&graph).is_err());

    graph.heal();
    let last = held.sync(&graph);
    assert_eq!(upserted(&last).len(), 20, "it goes on from what it kept");
    assert!(new.iter().all(|id| held.holds(id)));
    assert_eq!(first.upserts[0].reference.as_str(), new.last().unwrap());
}

#[test]
fn a_message_outlook_wont_describe_keeps_no_other_from_being_read() {
    let (graph, ids) = filled(1);
    let mut held = Held::read(&graph, INBOX, 0);

    let new = arrive(&graph, 1, 3);
    graph.move_to(&ids[0], "f-archive");
    for id in [&new[1], &ids[0]] {
        graph.fail(Failure::refusing(500, "ErrorInternalServerError").at(&format!("/me/messages/{id}?")));
    }
    let read = held.sync(&graph);

    assert_eq!(upserted(&read), vec![new[2].clone(), new[0].clone()]);
    let mut left_out: Vec<RemoteRef> = read.iter().flat_map(|changes| changes.left_out.clone()).collect();
    left_out.sort();
    assert_eq!(left_out, named(&[&ids[0], &new[1]]), "each to be asked for again by itself");
    assert!(held.holds(&ids[0]), "and stays as it is until then");
}

/// The first round names all the folder holds, however long that takes.
/// A list describes each message it names: one that Outlook fails at breaks off the whole page it is on.
#[test]
fn a_page_outlook_cant_describe_is_listed_by_name_and_each_message_asked_for() {
    let (graph, ids) = filled(3);
    let broken = Failure::midway().at("/messages?$top=100&$orderby=receivedDateTime%20desc&$select=parentFolderId");
    graph.fail(broken);
    graph.fail(Failure::refusing(500, "ErrorInternalServerError").at(&format!("/me/messages/{}?", ids[1])));
    let mut held = Held::of(INBOX);

    let changes = held.step(&graph).unwrap();

    assert_eq!(upserted(std::slice::from_ref(&changes)), [ids[2].clone(), ids[0].clone()]);
    assert_eq!(changes.left_out, named(&[&ids[1]]), "asked for by itself later");
    assert!(changes.reached_end);
}

#[test]
fn older_mail_outlook_cant_list_is_asked_for_by_name_too() {
    let (graph, ids) = filled(FIRST_READ + 3);
    let mut held = Held::read(&graph, INBOX, 0);
    graph.fail(Failure::midway().at("$select=parentFolderId%2CconversationId").by(Method::Get).times(3));

    let changes = held.older(&graph);

    assert_eq!(upserted(&[changes]), [ids[2].clone(), ids[1].clone(), ids[0].clone()]);
}

#[test]
fn what_comes_during_a_long_first_round_comes_with_its_next_page() {
    let count = DELTA_PAGE * 2 + 10;
    let (graph, _) = filled(count);
    let mut held = Held::of(INBOX);
    while !matches!(
        held.state.progress.cursor.as_ref().and_then(Cursor::of),
        Some(Cursor { phase: Phase::FirstRound { .. }, .. })
    ) {
        held.step(&graph).unwrap();
    }
    let started = held.step(&graph).unwrap();
    assert!(started.upserts.is_empty());

    let newest = 60 * count as i64;
    let new = arrive(&graph, count as i64, 1);
    let page = held.step(&graph).unwrap();
    assert_eq!(upserted(std::slice::from_ref(&page)), new);
    // All that came lately is in: the rest is old mail, for which no other folder waits.
    assert_eq!(page.rest(at(newest + 5 * 86_400)), Rest::Old);
    held.sync(&graph);
    assert!(held.cursor().has_caught_up());
}

/// Graph may answer a page with nothing in it and a link to more.
#[test]
fn an_empty_page_is_no_word_that_nothing_came() {
    // Which of the lists asked for starts with one is another each time.
    for asked_before in 0..3 {
        let count = DELTA_PAGE * 2 + 10;
        let (graph, _) = filled(count);
        let mut held = Held::of(INBOX);
        while !matches!(
            held.state.progress.cursor.as_ref().and_then(Cursor::of),
            Some(Cursor { phase: Phase::FirstRound { .. }, .. })
        ) {
            held.step(&graph).unwrap();
        }
        held.step(&graph).unwrap();
        let new = arrive(&graph, count as i64, 1);
        for _ in 0..asked_before {
            account(&graph).api.get::<Value>("/me/mailFolders/inbox?%24select=id").unwrap();
        }
        graph.answer_sparingly();
        assert_eq!(upserted(&[held.step(&graph).unwrap()]), new, "{asked_before}");
    }
}

/// Read a second time before the round it came with is, it came all the same.
#[test]
fn what_came_since_the_folder_was_read_is_said_to_have_come_whoever_brought_it_here() {
    let (graph, _) = filled(2);
    let mut held = Held::read(&graph, INBOX, 60);

    let new = arrive(&graph, 2, 2);
    // A search found one of them first.
    learn(&mut held.state.known, [RemoteRef::new(new[0].as_str())]);
    let read = held.sync(&graph);

    let mut came = came(&read);
    came.sort();
    assert_eq!(came, named(&[&new[0], &new[1]]));
}

/// The copy Ore files as a message goes is its own until Outlook says how it sent it.
#[test]
fn a_message_ore_filed_itself_as_it_was_sent_is_read_whole() {
    let graph = Graph::new();
    let mut held = Held::of("f-sentitems");
    held.sync(&graph);

    let sent = graph.put(&message("Me <me@outlook.com>", "Plans", "sent@x"), "f-sentitems", at(60));
    learn(&mut held.state.known, [RemoteRef::new(sent.as_str())]);
    held.state.stand_ins.insert(RemoteRef::new(sent.as_str()));

    assert_eq!(upserted(&held.sync(&graph)), vec![sent]);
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
    assert_eq!(held.cursor().telling, Telling::Drafts);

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
    graph.set_draft(&draft);
    held.sync(&graph);

    // Sent from a phone, say: Outlook keeps its name, and what it says may have changed on the way.
    graph.send_elsewhere(&draft);
    let read = held.sync(&graph);

    assert_eq!(upserted(&read), vec![draft.clone()], "not only placed there");
    assert_eq!(read[0].upserts[0].mailboxes, vec![RemoteMailboxId::new("f-sentitems")]);
    assert!(read.iter().all(|changes| changes.placements.is_empty()));
}

#[test]
fn messages_that_left_the_folder_before_its_first_round_are_found_where_they_went() {
    let (graph, ids) = filled(3);
    let mut held = Held::of(INBOX);
    // The listing reads the folder whole; the first round comes next.
    held.step(&graph).unwrap();

    graph.set_read(&ids[0], true);
    graph.move_to(&ids[0], "f-archive");
    graph.delete(&ids[1]);
    let read = held.sync(&graph);

    assert_eq!(placed(&read), vec![(RemoteRef::new(ids[0].as_str()), vec![RemoteMailboxId::new("f-archive")])]);
    assert_eq!(flags_said(&read, &ids[0]), vec![(Flags::SEEN, Flags::FLAGGED)]);
    assert_eq!(vanished(&read), named(&[&ids[1]]));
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
    assert!(flags_said(&read, &ids[1]).contains(&(Flags::SEEN, Flags::FLAGGED)));
    assert!(held.holds(&ids[0]) && held.holds(&ids[1]));
    assert!(held.cursor().has_caught_up());
}

/// Refused for whatever reason, a link is no way on: asked for with every pass, it would keep the folder as
/// it was for good.
#[test]
fn a_link_graph_wont_go_on_from_starts_the_first_round_again() {
    let (graph, ids) = filled(2);
    let mut held = Held::of(INBOX);
    held.sync(&graph);

    graph.set_read(&ids[1], true);
    graph.fail(Failure::refusing(400, "ErrorInvalidIdMalformed").at("$deltatoken=").times(1));
    let read = held.sync(&graph);

    assert!(flags_said(&read, &ids[1]).contains(&(Flags::SEEN, Flags::FLAGGED)));
    assert!(held.cursor().has_caught_up());
}

/// A mailbox with no room left may have none for what Outlook keeps of a round, and is read all the same.
#[test]
fn a_folder_outlook_starts_no_round_of_is_told_of_once_what_came_to_it_is_in() {
    let (graph, ids) = filled(2);
    let mut held = Held::read(&graph, INBOX, 1);
    let read_up_to = held.cursor();

    let came = graph.put(&message("ploy@example.com", "New", "new@x"), INBOX, at(10));
    graph.set_read(&ids[1], true);
    graph.fail(Failure::refusing(403, "ErrorQuotaExceeded").at("/messages/delta"));

    let brought = held.step(&graph).unwrap();
    assert!(brought.more() && brought.came.unwrap().iter().any(|new| new.as_str() == came));
    assert!(matches!(brought.refused, Some(ServerError::Refused(why)) if why.contains("full")), "told with it");
    assert!(held.holds(&came));
    for _ in 0..2 {
        assert!(matches!(held.step(&graph), Err(ServerError::Refused(why)) if why.contains("full")));
    }

    graph.heal();
    assert_eq!(held.cursor(), read_up_to, "and it goes on from where it was once there is room");
    assert_eq!(flags_said(&held.sync(&graph), &ids[1]), [(Flags::SEEN, Flags::empty())]);
}

/// The draft a message is sent as is one Ore lacks and never takes in: it is no news to read on for.
#[test]
fn a_folder_outlook_starts_no_round_of_isnt_read_on_and_on_for_a_message_on_its_way() {
    let graph = Graph::new();
    let mut ore = InStep::with(&graph);
    let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), ore.store.account(ACCOUNT).unwrap());
    draft.to = "ploy@example.com".to_owned();
    let sent = ore.store.queue(draft, Stamp { date: ore.now, unique: 7 }, ore.now).unwrap();
    ore.store.ask_due(ore.now);
    let id = graph.put(&message("Me <me@outlook.com>", "Lunch", "d@x"), "f-drafts", ore.now);
    graph.set_draft(&id);
    assert!(ore.store.prepared(sent, RemoteRef::new(id.as_str()), ore.now));
    graph.fail(Failure::refusing(403, "ErrorQuotaExceeded").at("/messages/delta"));

    let before = graph.asked().len();
    let mut job = ore.syncing.handle(&mut ore.store, Event::Refresh, ore.now);
    while let Some(next) = job {
        let done = run(&mut ore.session as &mut dyn Session, next);
        job = ore.syncing.finished(&mut ore.store, done, ore.now).job;
        assert!(graph.asked().len() - before < 100, "Drafts is read again and again: {:?}", graph.asked_for());
    }
    assert_eq!(ore.id(&id), None, "it is in the outbox");
}

/// Graph names a message as one of the fields its rounds were started for changes: what was started for
/// flags alone never names a draft written on.
#[test]
fn drafts_whose_rounds_told_of_flags_alone_are_read_in_rounds_that_tell_of_more() {
    let graph = Graph::new();
    let plans = message("Me <me@outlook.com>", "Plans", "d@x");
    let id = graph.put(&plans, "f-drafts", at(0));
    graph.set_draft(&id);
    let mut held = Held::of("f-drafts");
    held.sync(&graph);
    // As an Ore before wrote it.
    let old = Cursor { telling: Telling::Flags, ..held.cursor() };
    held.state.progress.cursor = Some(old.write());

    graph.rewrite(&id, &message("Me <me@outlook.com>", "Other plans", "d@x"));
    let read = held.sync(&graph);

    assert!(read.iter().flat_map(|changes| &changes.upserts).any(|header| header.subject == "Other plans"));
    assert_eq!(held.cursor().telling, Telling::Drafts);
    assert!(held.cursor().has_caught_up());
}

#[test]
fn a_folder_gone_is_refused() {
    let graph = Graph::new();
    graph.folder("f-ore", "Ore", "f-msgfolderroot");
    let mut held = Held::of("f-ore");
    held.sync(&graph);
    graph.remove_folder("f-ore");

    assert_eq!(held.step(&graph), Err(ServerError::Refused("Outlook no longer has this folder.".to_owned())));
}

#[test]
fn an_archive_yet_to_be_holds_nothing() {
    let graph = Graph::new();
    graph.remove_folder("f-archive");
    let mut held = Held::of("archive");

    let read = held.sync(&graph);

    assert!(upserted(&read).is_empty() && held.state.progress.reached_end);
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

/// Graph says when a message came to the second alone.
#[test]
fn mail_that_came_within_the_same_second_as_the_oldest_read_is_read_back_too() {
    let (graph, _) = filled(FIRST_READ);
    let twin = |n: usize| graph.put(&message("Ploy <ploy@example.com>", "Twin", &format!("t{n}@x")), INBOX, at(-60));
    let twins: Vec<String> = (0..BATCH + 2).map(twin).collect();
    let mut held = Held::of(INBOX);
    held.sync(&graph);

    let (first, second) = (held.older(&graph), held.older(&graph));

    assert_eq!((first.upserts.len(), second.upserts.len()), (BATCH, 2));
    assert!(second.reached_end && twins.iter().all(|id| held.holds(id)));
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
    let (graph, ids) = filled(4);
    let account = account(&graph);
    graph.move_to(&ids[1], "f-syncissues");
    graph.delete(&ids[2]);
    graph.fail(Failure::refusing(500, "ErrorInternalServerError").at(&format!("/me/messages/{}?", ids[3])));

    let references: Vec<RemoteRef> = ids.iter().map(|id| RemoteRef::new(id.as_str())).collect();
    let read = refetch(&account.api, &account.cabinet, &references).unwrap();

    assert_eq!(upserted(&read), vec![ids[0].clone()]);
    assert_eq!(read[0].scope, SyncScope::Mailbox(RemoteMailboxId::new(INBOX)), "where sync reads it");
    let mut gone = vanished(&read);
    gone.sort();
    assert_eq!(gone, named(&[&ids[1], &ids[2]]));
    assert_eq!(read.iter().flat_map(|changes| changes.left_out.clone()).collect::<Vec<_>>(), named(&[&ids[3]]));
}

/// The account's folders are listed as a pass starts: mail may be moved to one made since.
#[test]
fn mail_in_a_folder_made_since_they_were_listed_has_them_listed_again() {
    let (graph, ids) = filled(1);
    let account = account(&graph);
    account.cabinet.list(&account.api).unwrap();
    graph.folder("f-trips", "Trips", "f-msgfolderroot");
    graph.move_to(&ids[0], "f-trips");

    let read = refetch(&account.api, &account.cabinet, &named(&[&ids[0]])).unwrap();

    assert_eq!(read[0].scope, SyncScope::Mailbox(RemoteMailboxId::new("f-trips")));
    assert!(vanished(&read).is_empty());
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
