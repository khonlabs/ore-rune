use std::sync::Arc;

use ore_core::{Header, Progress, Timestamp};

use super::*;
use crate::Session;
use crate::gmail::testing::{self, Gmail, message};
use crate::session;

fn put(gmail: &Gmail, n: i64, labels: &[&str]) -> RemoteRef {
    let source = message("Ploy <ploy@example.com>", "Hi", &format!("{n}@example.com"));
    RemoteRef::new(gmail.put(&source, labels, Timestamp::from_second(1_796_600_000 + n).unwrap()))
}

#[test]
fn a_survey_says_of_every_message_what_reading_it_whole_does() {
    let gmail = Gmail::new();
    gmail.label("Label_1", "Travel/Japan");
    let filed: [&[&str]; 8] = [
        &["INBOX", "UNREAD", "IMPORTANT", "CATEGORY_UPDATES"],
        &["INBOX", "STARRED", "Label_1", "CATEGORY_PERSONAL"],
        &["SENT"],
        &["DRAFT"],
        &["SPAM", "UNREAD", "CATEGORY_PROMOTIONS"],
        &["TRASH", "Label_1"],
        &["YELLOW_STAR"],
        &[],
    ];
    let put: Vec<RemoteRef> = (0..).zip(filed).map(|(n, labels)| put(&gmail, n, labels)).collect();

    let mut session = testing::account(&gmail).session();
    let survey = session.survey(&SyncState::default()).unwrap().expect("Gmail says how its mail stands");
    assert_eq!(survey.standings.len(), put.len());
    let read = session.refetch(&put).unwrap().remove(0).upserts;
    assert_eq!(read.len(), put.len());
    for Header { reference, mailboxes, flags, category, .. } in read {
        let there = &survey.standings[&reference];
        let sorted = |mailboxes: &[_]| mailboxes.iter().cloned().collect::<BTreeSet<ore_core::RemoteMailboxId>>();
        assert_eq!(sorted(&there.mailboxes), sorted(&mailboxes), "{reference}");
        assert_eq!((there.flags, there.category), (flags, Some(category)), "{reference}");
    }
}

/// What Ore holds of `gmail`, having read back to the message `n` and past `known`.
fn read_to(gmail: &Arc<Gmail>, n: i64, known: &[&RemoteRef], reached_end: bool) -> SyncState {
    let back = Timestamp::from_second(1_796_600_000 + n).unwrap().as_millisecond();
    let cursor = Cursor { history: 1, back: Some(back), left: Left::Nothing, sorted: true, failing: Vec::new() };
    let progress = Progress {
        cursor: Some(cursor.write()),
        reached_end,
        new_since: Some(Timestamp::UNIX_EPOCH),
        ..Progress::default()
    };
    assert!(!gmail.ids().is_empty());
    SyncState {
        progress,
        known: session::known(known.iter().map(|message| (*message).clone())),
        ..SyncState::default()
    }
}

#[test]
fn a_survey_says_what_ore_lacks_of_what_it_read_back_and_of_what_is_starred() {
    let gmail = Gmail::new();
    let starred = put(&gmail, 1, &["STARRED"]);
    let older = put(&gmail, 2, &["INBOX"]);
    let oldest = put(&gmail, 3, &["INBOX"]);
    let missed = put(&gmail, 4, &["INBOX"]);
    let held = put(&gmail, 5, &["INBOX", "STARRED"]);
    let new = put(&gmail, 6, &["SPAM"]);
    let mut session = testing::account(&gmail).session();
    let mut lacking = |state: &SyncState| session.survey(state).unwrap().unwrap().lacking;

    let state = read_to(&gmail, 3, &[&oldest, &held], false);
    assert_eq!(lacking(&state), [new.clone(), missed.clone(), starred.clone()], "newest first");
    let whole = read_to(&gmail, 3, &[&oldest, &held], true);
    assert_eq!(lacking(&whole), [new, missed, older, starred], "read to its end, it lacks nothing");

    // What is on its way isn't lacking.
    assert_eq!(lacking(&SyncState::default()), []);
    let mut reading = Cursor::of(state.progress.cursor.as_ref().unwrap()).unwrap();
    reading.left = Left::Gap(None);
    let progress = Progress { cursor: Some(reading.write()), ..state.progress.clone() };
    assert_eq!(lacking(&SyncState { progress, ..state }), []);
}

#[test]
fn a_survey_lists_every_page_and_reads_no_message() {
    let gmail = Gmail::new();
    let put: Vec<RemoteRef> = (0..501).map(|n| put(&gmail, n, &["INBOX", "UNREAD"])).collect();
    let survey = testing::account(&gmail).session().survey(&SyncState::default()).unwrap().unwrap();
    assert!(put.iter().all(|message| survey.standings[message].flags.is_empty()), "the second page's too");
    let asked = gmail.asked();
    let names_alone = |url: &str| url.contains("/messages?") && url.contains("&fields=messages%2Fid%2C");
    assert!(asked.iter().all(|request| request.url.contains("/labels") || names_alone(&request.url)));
    // The labels, two pages of all the mail, two each of the Inbox and Unread, and one of the chats
    // and of each of the other places, flags and categories, which hold none.
    assert_eq!(asked.len(), 1 + 2 + 2 * 2 + 1 + 5 + 1 + 4);
}
