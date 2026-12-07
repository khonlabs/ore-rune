use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ore_core::{SyncCursor, SyncState, Timestamp};

use super::*;
use crate::Session;
use crate::gmail::GmailSession;
use crate::gmail::testing::{self, Gmail, message};

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_796_600_000 + second).unwrap()
}

/// Ploy's answer to the message known by `original`, known by `id`, as RFC 5322 source.
fn answer(subject: &str, id: &str, original: &str) -> Vec<u8> {
    format!(
        "From: Ploy <ploy@example.com>\r\nTo: Me <me@gmail.com>\r\nSubject: {subject}\r\n\
         Date: Mon, 7 Dec 2026 09:00:00 +0700\r\nMessage-ID: <{id}>\r\nIn-Reply-To: <{original}>\r\n\
         References: <{original}>\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nAbout {subject}.\r\n"
    )
    .into_bytes()
}

/// Gmail with a conversation about the launch, three messages long, beside a note about lunch:
/// the conversation's messages' ids, oldest first.
fn launch() -> (Arc<Gmail>, Vec<String>) {
    let gmail = Gmail::new();
    let ids = vec![
        gmail.put(&message("Ploy <ploy@example.com>", "Launch", "launch@example.com"), &["INBOX"], at(0)),
        gmail.put(&answer("Re: Launch", "answer@example.com", "launch@example.com"), &["INBOX"], at(60)),
        gmail.put(&answer("Re: Re: Launch", "again@example.com", "answer@example.com"), &["INBOX"], at(120)),
    ];
    gmail.put(&message("Mika <mika@example.com>", "Lunch", "lunch@example.com"), &["INBOX"], at(30));
    (gmail, ids)
}

/// What Ore holds of the account once synced to the present, and how far it read.
fn synced(session: &mut GmailSession) -> (HashSet<RemoteRef>, SyncCursor) {
    let mut state = SyncState::default();
    loop {
        let changes = session.sync(&SyncScope::Account, &state).unwrap();
        state.known.extend(changes.upserts.iter().map(|header| header.reference.clone()));
        state.progress.cursor = changes.cursor.clone();
        if !changes.more() {
            return (state.known, state.progress.cursor.unwrap());
        }
    }
}

/// What the session is asked of the conversation Gmail calls `hint`, Ore holding `known` and
/// having read to `cursor`.
fn asking(hint: Option<&str>, known: HashSet<RemoteRef>, cursor: Option<SyncCursor>) -> ThreadSearch {
    ThreadSearch {
        hint: hint.map(str::to_owned),
        message_ids: vec!["launch@example.com".to_owned()],
        mailboxes: Vec::new(),
        cursors: cursor.map(|cursor| (SyncScope::Account, cursor)).into_iter().collect::<HashMap<_, _>>(),
        known,
    }
}

fn subjects(found: &[ChangeSet]) -> Vec<String> {
    found.iter().flat_map(|changes| changes.upserts.iter().map(|header| header.subject.clone())).collect()
}

#[test]
fn the_conversation_gmail_names_is_asked_for_whole_and_what_ore_lacks_of_it_listed() {
    let (gmail, ids) = launch();
    let mut session = testing::account(&gmail).session();
    let (mut known, cursor) = synced(&mut session);
    known.remove(&RemoteRef::new(ids[0].as_str()));
    known.remove(&RemoteRef::new(ids[1].as_str()));
    let thread = gmail.thread_of(&ids[2]).unwrap();

    let found = session.search_thread(&asking(Some(&thread), known, Some(cursor))).unwrap();

    assert_eq!(subjects(&found), ["Launch", "Re: Launch"], "oldest first, the held one passed over");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].scope, SyncScope::Account);
    assert!(found[0].cursor.is_none() && !found[0].reset, "the account moves no further on");
    assert_eq!(found[0].upserts[0].thread_hint.as_deref(), Some(thread.as_str()));
    let asked = gmail.asked();
    let last = &asked.last().unwrap().url;
    assert!(last.contains(&format!("/gmail/v1/users/me/threads/{thread}?format=full&fields=messages")), "{last}");
}

#[test]
fn mail_in_spam_and_trash_and_mail_since_sync_last_read_are_passed_over() {
    let (gmail, ids) = launch();
    let mut session = testing::account(&gmail).session();
    let (mut known, cursor) = synced(&mut session);
    known.clear();
    gmail.relabel(&ids[0], &["TRASH"], &["INBOX"]);
    gmail.relabel(&ids[1], &["SPAM"], &["INBOX"]);
    let later = gmail.put(&answer("Re: Launch, later", "later@example.com", "again@example.com"), &["INBOX"], at(180));
    assert_eq!(gmail.thread_of(&later), gmail.thread_of(&ids[2]));
    let thread = gmail.thread_of(&ids[2]).unwrap();

    let found = session.search_thread(&asking(Some(&thread), known, Some(cursor))).unwrap();

    assert_eq!(subjects(&found), ["Re: Re: Launch"], "the later answer is sync’s to bring");
}

#[test]
fn without_gmails_name_for_it_or_under_a_cursor_of_other_words_nothing_is_asked() {
    let (gmail, ids) = launch();
    let mut session = testing::account(&gmail).session();
    let thread = gmail.thread_of(&ids[0]).unwrap();
    session.mailboxes().unwrap();
    let before = gmail.asked().len();

    assert_eq!(session.search_thread(&asking(None, HashSet::new(), None)).unwrap(), Vec::new());
    let elsewhere = Some(SyncCursor::new("imap1:1:2"));
    assert_eq!(session.search_thread(&asking(Some(&thread), HashSet::new(), elsewhere)).unwrap(), Vec::new());
    assert_eq!(gmail.asked().len(), before);
}

#[test]
fn a_conversation_gmail_no_longer_has_holds_nothing_more() {
    let (gmail, _) = launch();
    let mut session = testing::account(&gmail).session();

    assert_eq!(session.search_thread(&asking(Some("t-gone"), HashSet::new(), None)).unwrap(), Vec::new());
}
