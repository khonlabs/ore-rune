use std::collections::BTreeSet;

use ore_core::{RemoteMailboxId, RemoteRef, ServerError, Survey, SyncScope, SyncState};

use crate::Session;
use crate::imap::testing::gmail::{ALL_MAIL, SPAM, TRASH, in_all_mail, in_spam, in_trash};
use crate::imap::testing::{Held, TestServer, note};
use crate::session::learn;

/// What `session`'s server says of all it holds, asked by an Ore that holds `state`.
fn survey(session: &mut impl Session, state: &SyncState) -> Survey {
    session.survey(state).expect("Gmail answers").expect("it says how its mail stands")
}

/// Gmail with a note in the Inbox, labelled Work, one starred and archived, one in Trash and one in
/// Spam.
fn gmail() -> TestServer {
    let server = TestServer::gmail();
    server.add_label("Work");
    server.deliver_labelled(ALL_MAIL, &note(1), &["\\Seen"], &["\\Inbox", "\\Important", "Work"]);
    server.deliver_labelled(ALL_MAIL, &note(2), &["\\Flagged"], &["\\Starred"]);
    server.deliver_labelled(TRASH, &note(3), &[], &["Work"]);
    server.deliver_labelled(SPAM, &note(4), &[], &[]);
    server
}

#[test]
fn a_survey_says_of_every_message_what_listing_it_does() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    let said = survey(&mut session, &held.state);
    assert_eq!(said.standings.len(), 4);
    assert!(said.lacking.is_empty(), "{:?}", said.lacking);
    for (reference, header) in &held.messages {
        let there = &said.standings[reference];
        let sorted = |mailboxes: &[RemoteMailboxId]| mailboxes.iter().cloned().collect::<BTreeSet<_>>();
        assert_eq!(sorted(&there.mailboxes), sorted(&header.mailboxes), "{reference}");
        assert_eq!((there.flags, there.category), (header.flags, None), "{reference}");
    }
}

#[test]
fn what_no_pass_was_told_of_a_message_shows_in_a_survey() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    held.state.known.remove(&in_all_mail(1));
    learn(&mut held.state.known, [in_trash(9)]);
    let said = survey(&mut session, &held.state);
    assert_eq!(said.lacking, [in_all_mail(1)], "read, and gone astray here");
    assert!(!said.standings.contains_key(&in_trash(9)), "Gmail has no such message any more");
}

#[test]
fn only_what_was_read_back_and_what_is_starred_is_asked_of() {
    let server = TestServer::gmail();
    server.deliver_labelled(ALL_MAIL, &note(1), &["\\Flagged"], &["\\Starred"]);
    for n in 2..=205 {
        server.deliver_labelled(ALL_MAIL, &note(n), &[], &[]);
    }
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    // A search brought one older than was read back.
    learn(&mut held.state.known, [in_all_mail(3)]);
    let said = survey(&mut session, &held.state);
    assert_eq!(said.lacking, [in_all_mail(1)], "starred, however old");
    let mut said: Vec<RemoteRef> = said.standings.into_keys().collect();
    said.sort();
    let mut asked: Vec<RemoteRef> = [1, 3].into_iter().chain(6..=205).map(in_all_mail).collect();
    asked.sort();
    assert_eq!(said, asked);
}

#[test]
fn mail_still_to_be_listed_isnt_said_to_lack() {
    let server = TestServer::gmail();
    for n in 1..=60 {
        server.deliver_labelled(ALL_MAIL, &note(n), &[], &[]);
    }
    let mut session = server.gmail_session();
    let mut held = Held::default();
    assert!(held.sync(&mut session, &SyncScope::Account).more());
    server.deliver_labelled(ALL_MAIL, &note(61), &[], &[]);
    assert!(survey(&mut session, &held.state).lacking.is_empty(), "it is on its way");
    assert!(survey(&mut session, &SyncState::default()).lacking.is_empty(), "nothing was read yet");
}

#[test]
fn what_a_folder_that_wont_open_holds_is_left_unsaid() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    server.break_mailbox(SPAM);
    let said = survey(&mut session, &held.state);
    assert_eq!(said.unsaid, [in_spam(1)].into(), "there or gone, it can't be told");
    assert_eq!(said.standings.len(), 3, "the rest stands no less surely");
    server.break_mailbox(ALL_MAIL);
    let refused = session.survey(&held.state);
    assert!(matches!(refused, Err(ServerError::Refused(_))), "{refused:?}");
}

#[test]
fn a_folder_no_longer_shown_has_nothing_to_say() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    server.hide(SPAM);
    session.mailboxes().unwrap();
    let said = survey(&mut session, &held.state);
    assert!(!said.standings.contains_key(&in_spam(1)) && said.unsaid.is_empty(), "{said:?}");
}
