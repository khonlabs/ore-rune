use std::collections::HashMap;
use std::sync::Arc;

use ore_core::{Known, RemoteMailboxId, SyncCursor, SyncScope, SyncState, Timestamp};

use super::*;
use crate::Session;
use crate::graph::GraphSession;
use crate::graph::testing::{Graph, account, message};
use crate::session::{known, learn};

const INBOX: &str = "f-inbox";
const ROOT: &str = "conv:launch@example.com";

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_796_600_000 + second).unwrap()
}

/// Ploy's answer in the conversation about the launch, known by `id`, as RFC 5322 source.
fn answer(subject: &str, id: &str) -> Vec<u8> {
    format!(
        "From: Ploy <ploy@example.com>\r\nTo: Me <me@outlook.com>\r\nSubject: {subject}\r\n\
         Date: Mon, 7 Dec 2026 09:00:00 +0700\r\nMessage-ID: <{id}>\r\nIn-Reply-To: <launch@example.com>\r\n\
         References: <launch@example.com>\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nAbout {subject}.\r\n"
    )
    .into_bytes()
}

/// Outlook with the start of a conversation about the launch in the Inbox, beside a note about
/// lunch: the start's id.
fn launch() -> (Arc<Graph>, String) {
    let graph = Graph::new();
    let start = graph.put(&message("Ploy <ploy@example.com>", "Launch", "launch@example.com"), INBOX, at(0));
    graph.put(&message("Mika <mika@example.com>", "Lunch", "lunch@example.com"), INBOX, at(30));
    (graph, start)
}

/// What Ore holds of the Inbox once synced to the present, and how far it read it.
fn synced(session: &mut GraphSession) -> (Known, HashMap<SyncScope, SyncCursor>) {
    let scope = SyncScope::Mailbox(RemoteMailboxId::new(INBOX));
    let mut state = SyncState::default();
    loop {
        let changes = session.sync(&scope, &state).unwrap();
        learn(&mut state.known, changes.upserts.iter().map(|header| header.reference.clone()));
        state.progress.cursor = changes.cursor.clone().or(state.progress.cursor);
        if !changes.more() {
            return (state.known, HashMap::from([(scope, state.progress.cursor.unwrap())]));
        }
    }
}

fn asking(hint: Option<&str>, known: Known, cursors: HashMap<SyncScope, SyncCursor>) -> ThreadSearch {
    ThreadSearch {
        hint: hint.map(str::to_owned),
        message_ids: vec!["launch@example.com".to_owned()],
        mailboxes: Vec::new(),
        cursors,
        known,
    }
}

/// What Outlook has of the conversation asked for, which Ore keeps the mailboxes `session` lists of.
fn found(session: &mut GraphSession, asked: ThreadSearch) -> Vec<ChangeSet> {
    let mailboxes = session.mailboxes().unwrap();
    session.search_thread(&ThreadSearch { mailboxes, ..asked }).unwrap()
}

fn subjects(found: &[ChangeSet]) -> Vec<String> {
    let mut subjects: Vec<String> =
        found.iter().flat_map(|changes| changes.upserts.iter().map(|header| header.subject.clone())).collect();
    subjects.sort();
    subjects
}

#[test]
fn the_conversation_outlook_names_is_listed_from_every_folder_ore_shows_but_junk_and_trash() {
    let (graph, _) = launch();
    graph.put(&answer("Re: Launch (archived)", "archived@example.com"), "f-archive", at(-600));
    graph.put(&answer("Re: Launch (mine)", "mine@example.com"), "f-sentitems", at(-300));
    graph.put(&answer("Re: Launch (junk)", "junk@example.com"), "f-junkemail", at(-200));
    graph.put(&answer("Re: Launch (deleted)", "deleted@example.com"), "f-deleteditems", at(-100));
    let mut session = account(&graph).session();
    let (known, cursors) = synced(&mut session);

    let found = found(&mut session, asking(Some(ROOT), known, cursors));

    assert_eq!(subjects(&found), ["Re: Launch (archived)", "Re: Launch (mine)"], "the Inbox’s start is held");
    let folders: Vec<&SyncScope> = found.iter().map(|changes| &changes.scope).collect();
    let folder = |id: &str| SyncScope::Mailbox(RemoteMailboxId::new(id));
    assert_eq!(folders, [&folder("f-archive"), &folder("f-sentitems")], "each read on by sync apart");
    assert!(found.iter().all(|changes| changes.cursor.is_none() && !changes.reset), "no folder moves on");
    let mut headers = found.iter().flat_map(|changes| &changes.upserts);
    assert!(headers.all(|header| header.thread_hint.as_deref() == Some(ROOT)));
    let asked = graph.asked();
    let url = &asked.last().unwrap().url;
    assert!(url.contains("/me/messages?$filter=conversationId%20eq%20%27conv%3Alaunch%40example.com%27"), "{url}");
    assert!(!url.contains("orderby"), "Outlook won’t sort a list filtered by another field: {url}");
}

/// Whether it came since, sync says as it gets to it.
#[test]
fn mail_that_came_since_sync_read_its_folder_is_listed_too() {
    let (graph, _) = launch();
    let mut session = account(&graph).session();
    let (known, cursors) = synced(&mut session);
    graph.put(&answer("Re: Launch, since", "since@example.com"), INBOX, at(60));

    assert_eq!(subjects(&found(&mut session, asking(Some(ROOT), known, cursors))), ["Re: Launch, since"]);
}

/// Mail in one Ore has yet to list would be filed nowhere here.
#[test]
fn mail_in_folders_thrown_away_or_yet_to_be_listed_is_passed_over() {
    let (graph, _) = launch();
    graph.folder("f-old", "Old", "f-deleteditems");
    graph.put(&answer("Re: Launch (old)", "old@example.com"), "f-old", at(60));
    let mut session = account(&graph).session();
    let (known, cursors) = synced(&mut session);
    let mailboxes = session.mailboxes().unwrap();
    graph.folder("f-new", "New", "f-inbox");
    graph.put(&answer("Re: Launch (new)", "new@example.com"), "f-new", at(90));

    let asked = ThreadSearch { mailboxes, ..asking(Some(ROOT), known, cursors) };
    assert_eq!(session.search_thread(&asked), Ok(Vec::new()));
}

#[test]
fn a_long_conversation_is_listed_page_by_page() {
    let (graph, start) = launch();
    for n in 0..105 {
        graph.put(&answer(&format!("Re: Launch {n:03}"), &format!("answer-{n}@example.com")), INBOX, at(60 + n));
    }
    let mut session = account(&graph).session();
    let known = known([RemoteRef::new(start.as_str())]);

    let found = found(&mut session, asking(Some(ROOT), known, HashMap::new()));

    assert_eq!(subjects(&found).len(), 105);
}

#[test]
fn without_outlooks_name_for_it_nothing_is_asked() {
    let (graph, _) = launch();
    let mut session = account(&graph).session();
    session.mailboxes().unwrap();
    let before = graph.asked().len();

    let asked = asking(None, Known::default(), HashMap::new());
    assert_eq!(session.search_thread(&asked), Ok(Vec::new()));
    assert_eq!(graph.asked().len(), before);
}
