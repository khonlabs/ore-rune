use std::collections::HashSet;

use ore_core::{Flags, RemoteRef, Standing, Survey, SyncState};

use super::super::testing::{Held, TestServer, mailbox, named, note, scope};
use crate::Session;

/// What `server` says of an account Ore holds as `state` says.
fn survey(server: &TestServer, state: &SyncState) -> Survey {
    server.session().survey(state).unwrap().expect("an IMAP server says")
}

fn standing(at: &'static str, flags: Flags) -> Standing {
    Standing { mailboxes: vec![mailbox(at)], flags, category: None }
}

#[test]
fn a_survey_says_where_each_message_is_and_whether_it_is_read_and_flagged() {
    let server = TestServer::new();
    server.deliver("INBOX", &note(1), &["\\Seen", "\\Answered"]);
    server.deliver("INBOX", &note(2), &["\\Flagged"]);
    server.deliver("INBOX", &note(3), &["\\Deleted"]);
    server.deliver("Trash", &note(4), &["\\Seen", "\\Flagged"]);
    let survey = survey(&server, &SyncState::default());
    let expected = [
        (named("INBOX", 101, 1), standing("INBOX", Flags::SEEN)),
        (named("INBOX", 101, 2), standing("INBOX", Flags::FLAGGED)),
        (named("Trash", 106, 1), standing("Trash", Flags::SEEN.union(Flags::FLAGGED))),
    ];
    assert_eq!(survey.standings, expected.into(), "one marked to be deleted is as good as gone");
    assert_eq!(survey.lacking, [named("INBOX", 101, 2)], "what is thrown away isn't missed");
}

#[test]
fn a_flagged_message_older_than_its_mailbox_was_read_back_to_is_lacking() {
    let server = TestServer::new();
    for n in 1..=230 {
        server.deliver("INBOX", &note(n), if n % 20 == 0 { &["\\Flagged"] } else { &[] });
    }
    let mut held = Held::default();
    let mut session = server.session();
    held.sync_through(&mut session, &scope("INBOX"));
    let lacking = survey(&server, &held.state).lacking;
    assert_eq!(lacking, [named("INBOX", 101, 20)], "of those not read, the flagged one");

    // Read by itself, it stays: the mailbox's own passes hold on to it.
    for changes in session.refetch(&lacking).unwrap() {
        held.take(&changes);
    }
    held.sync_through(&mut session, &scope("INBOX"));
    assert!(held.messages.contains_key(&lacking[0]));
    assert_eq!(survey(&server, &held.state).lacking, []);
}

#[test]
fn a_mailbox_the_server_cant_read_leaves_the_rest_surveyed() {
    let server = TestServer::new();
    server.deliver("INBOX", &note(1), &[]);
    server.deliver("Archive", &note(2), &[]);
    server.break_mailbox("Archive");
    let known: HashSet<RemoteRef> = [named("INBOX", 101, 1), named("Archive", 104, 1)].into();
    let survey = survey(&server, &SyncState { known, ..SyncState::default() });
    assert!(survey.standings.contains_key(&named("INBOX", 101, 1)));
    assert_eq!(survey.unsaid, [named("Archive", 104, 1)].into(), "there or gone, it can't be told");
}
