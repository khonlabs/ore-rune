use ore_core::{Header, Timestamp};

use super::*;
use crate::Session;
use crate::gmail::testing::{self, Gmail, message};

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
    let survey = session.survey().unwrap().expect("Gmail says how its mail stands");
    assert_eq!(survey.len(), put.len());
    let read = session.refetch(&put).unwrap().remove(0).upserts;
    assert_eq!(read.len(), put.len());
    for Header { reference, mailboxes, flags, category, .. } in read {
        let there = &survey[&reference];
        let sorted = |mailboxes: &[_]| mailboxes.iter().cloned().collect::<BTreeSet<ore_core::RemoteMailboxId>>();
        assert_eq!(sorted(&there.mailboxes), sorted(&mailboxes), "{reference}");
        assert_eq!((there.flags, there.category), (flags, category), "{reference}");
    }
}

#[test]
fn a_survey_lists_every_page_and_reads_no_message() {
    let gmail = Gmail::new();
    let put: Vec<RemoteRef> = (0..501).map(|n| put(&gmail, n, &["INBOX", "UNREAD"])).collect();
    let survey = testing::account(&gmail).session().survey().unwrap().unwrap();
    assert!(put.iter().all(|message| survey[message].flags.is_empty()), "the second page's too");
    let asked = gmail.asked();
    assert!(asked.iter().all(|request| request.url.contains("/labels") || request.url.contains("/messages?")));
    // The labels, two pages of all the mail, two each of the Inbox and Unread, and one of each of
    // the other places, flags and categories, which hold none.
    assert_eq!(asked.len(), 1 + 2 + 2 * 2 + 5 + 1 + 4);
}
