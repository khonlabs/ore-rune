use std::collections::BTreeMap;

use ore_core::{Flags, RemoteRef};

use super::super::outline;
use super::super::testing::{Held, TestServer, Trouble, named, note, scope};
use super::PASSED_OVER;
use crate::Session;
use crate::dice::Dice;

const INBOX: &str = "INBOX";

/// What the server was asked: each command by the word that says what it does.
fn asked(server: &TestServer) -> Vec<String> {
    let verb = |command: String| command.trim_start_matches("UID ").split(' ').next().unwrap_or_default().to_owned();
    server.take_commands().into_iter().map(verb).collect()
}

/// A server with `count` messages in its Inbox, and Ore holding them, with nothing left to read.
fn settled(server: &TestServer, count: u32) -> (impl Session + use<>, Held) {
    (1..=count).for_each(|n| {
        server.deliver(INBOX, &note(n), &[]);
    });
    let (mut session, mut held) = (server.session(), Held::default());
    held.sync_through(&mut session, &scope(INBOX));
    held.sync(&mut session, &scope(INBOX));
    held.sync(&mut session, &scope(INBOX));
    asked(server);
    (session, held)
}

#[test]
fn a_mailbox_nothing_changed_in_is_chosen_and_no_more() {
    let server = TestServer::new();
    let (mut session, mut held) = settled(&server, 3);
    let quiet = held.sync(&mut session, &scope(INBOX));
    assert_eq!(asked(&server), ["SELECT"]);
    assert!(!quiet.more() && quiet.cursor.is_some(), "it is read up to the present");

    server.deliver(INBOX, &note(4), &[]);
    held.sync(&mut session, &scope(INBOX));
    assert_eq!(asked(&server), ["SELECT", "SEARCH", "FETCH", "FETCH", "FETCH"], "one search says all there is to list");
    assert_eq!(held.subjects(), ["Note 4", "Note 3", "Note 2", "Note 1"]);
}

#[test]
fn a_message_gone_from_a_server_that_doesnt_count_it_as_a_change_vanishes() {
    let server = TestServer::new();
    let (mut session, mut held) = settled(&server, 3);
    server.expunge_uncounted(INBOX, 2);
    held.sync(&mut session, &scope(INBOX));
    assert_eq!(held.subjects(), ["Note 3", "Note 1"]);
}

/// iCloud's searches find mail deleted a while ago, which it says nothing more of.
#[test]
fn a_message_gone_that_a_search_finds_still_vanishes() {
    // Read whole, and read back only so far.
    for count in [3, 230] {
        let server = TestServer::icloud();
        let (mut session, mut held) = settled(&server, count);
        let names = held.messages.len();
        server.expunge(INBOX, count - 1);
        let changes = held.sync(&mut session, &scope(INBOX));
        assert_eq!(changes.vanished, [named(INBOX, 101, count - 1)]);
        assert!(changes.is_through, "none is there that Ore lacks");
        assert_eq!(held.messages.len(), names - 1);
        // Found still, and passed over all the same once every change was read twice.
        held.sync(&mut session, &scope(INBOX));
        held.sync(&mut session, &scope(INBOX));
        asked(&server);
        let quiet = held.sync(&mut session, &scope(INBOX));
        assert!(quiet.vanished.is_empty() && quiet.upserts.is_empty());
        assert_eq!(asked(&server), ["SELECT"]);
    }
}

#[test]
fn mail_a_search_passes_over_stays_while_its_mailbox_says_its_flags() {
    let server = TestServer::new();
    let (mut session, mut held) = settled(&server, 3);
    server.set_flags(INBOX, 1, &["\\Seen"]);
    server.set_flags(INBOX, 2, &["\\Deleted"]);
    server.turn_down("UID SEARCH", &["* SEARCH", "OK Done"]);
    let changes = held.sync(&mut session, &scope(INBOX));
    assert_eq!(changes.vanished, [named(INBOX, 101, 2)], "marked to be deleted, it is as good as gone");
    assert_eq!(held.messages[&named(INBOX, 101, 1)].flags, Flags::SEEN);
    assert_eq!(held.subjects(), ["Note 3", "Note 1"]);
}

#[test]
fn a_server_that_wont_say_what_changed_is_asked_for_it_all() {
    let server = TestServer::new();
    let (mut session, mut held) = settled(&server, 2);
    server.set_flags(INBOX, 1, &["\\Seen"]);
    server.turn_down("UID FETCH", &["BAD Unknown modifier CHANGEDSINCE"]);
    held.sync(&mut session, &scope(INBOX));
    assert_eq!(held.messages[&named(INBOX, 101, 1)].flags, Flags::SEEN);
    assert_eq!(asked(&server), ["SELECT", "SEARCH", "FETCH", "FETCH"]);
}

#[test]
fn a_mailbox_passed_over_long_enough_is_read_through_all_the_same() {
    let server = TestServer::new();
    let (mut session, mut held) = settled(&server, 3);
    for _ in 0..PASSED_OVER {
        held.sync(&mut session, &scope(INBOX));
    }
    assert!(asked(&server).iter().all(|verb| verb == "SELECT"));
    held.sync(&mut session, &scope(INBOX));
    assert_eq!(asked(&server), ["SELECT", "SEARCH"]);
    held.sync(&mut session, &scope(INBOX));
    assert_eq!(asked(&server), ["SELECT"], "and passed over again after");
}

#[test]
fn mail_the_server_counted_long_before_it_shows_it_is_here_once_it_does() {
    let server = TestServer::new();
    let (mut session, mut held) = settled(&server, 3);
    server.fall_behind(INBOX);
    server.deliver(INBOX, &note(4), &[]);
    for _ in 0..3 {
        held.sync(&mut session, &scope(INBOX));
    }
    assert_eq!(held.subjects(), ["Note 3", "Note 2", "Note 1"]);
    server.catch_up(INBOX);
    held.sync(&mut session, &scope(INBOX));
    assert_eq!(held.subjects(), ["Note 4", "Note 3", "Note 2", "Note 1"]);
}

#[test]
fn a_server_that_keeps_no_mod_sequences_has_every_mailbox_read_through_each_pass() {
    let server = TestServer::new().without("CONDSTORE");
    let (mut session, mut held) = settled(&server, 3);
    server.set_flags(INBOX, 2, &["\\Flagged"]);
    held.sync(&mut session, &scope(INBOX));
    assert_eq!(asked(&server), ["SELECT", "SEARCH", "FETCH"]);
    assert_eq!(held.messages[&named(INBOX, 101, 2)].flags, Flags::FLAGGED);
}

/// What the Inbox holds on `server`, by name, each as it is flagged: what is marked to be deleted is
/// no mail.
fn there(server: &TestServer) -> BTreeMap<RemoteRef, Flags> {
    let validity = server.validity(INBOX);
    let uids = server.uids(INBOX).into_iter().map(|uid| (uid, server.flags(INBOX, uid)));
    let kept = uids.filter(|(_, flags)| !flags.iter().any(|flag| flag == "\\Deleted"));
    kept.map(|(uid, flags)| (named(INBOX, validity, uid), outline::flags(&flags))).collect()
}

fn here(held: &Held) -> BTreeMap<RemoteRef, Flags> {
    held.messages.iter().map(|(name, header)| (name.clone(), header.flags)).collect()
}

/// Something changes in the Inbox elsewhere: what, to say when a run ends wrong.
fn change_there(server: &TestServer, dice: &mut Dice, made: &mut u32) -> String {
    let uids = server.uids(INBOX);
    let arrives = |made: &mut u32| {
        *made += 1;
        format!("{} arrives", server.deliver(INBOX, &note(*made), &[]))
    };
    if uids.is_empty() {
        return arrives(made);
    }
    let uid = *dice.one_of(&uids);
    match dice.below(8) {
        0..=2 => arrives(made),
        3 => {
            server.expunge(INBOX, uid);
            format!("{uid} goes")
        }
        4 => {
            server.expunge_uncounted(INBOX, uid);
            format!("{uid} goes, uncounted")
        }
        5 => {
            server.set_flags(INBOX, uid, &["\\Seen", "\\Deleted"]);
            format!("{uid} is marked to be deleted")
        }
        6 if dice.below(6) == 0 => {
            server.renumber(INBOX);
            "all are numbered afresh".to_owned()
        }
        _ => {
            let flags: [&[&str]; 4] = [&[], &["\\Seen"], &["\\Flagged"], &["\\Seen", "\\Answered"]];
            let flags = *dice.one_of(&flags);
            server.set_flags(INBOX, uid, flags);
            format!("{uid} is flagged {flags:?}")
        }
    }
}

/// Other devices change the Inbox in orders drawn at random, Ore reads it now and then, and opens
/// anew now and then: after each pass, all it says stands here.
#[test]
fn whatever_changed_in_a_mailbox_is_here_after_the_next_pass() {
    for seed in 0..120 {
        let mut dice = Dice::of(seed);
        let server = if seed % 4 == 0 { TestServer::new().without("CONDSTORE") } else { TestServer::new() };
        let (mut session, mut held, mut made) = (server.session(), Held::default(), 0);
        let mut log = Vec::new();
        for _ in 0..40 {
            for _ in 0..dice.below(3) {
                log.push(change_there(&server, &mut dice, &mut made));
            }
            if dice.below(12) == 0 {
                log.push("Ore opens anew".to_owned());
                session = server.session();
            }
            log.push("a pass".to_owned());
            held.sync_through(&mut session, &scope(INBOX));
            assert_eq!(here(&held), there(&server), "seed {seed}: {log:#?}");
        }
    }
}

/// The same, on a server that shows some mail long after it numbered it, and won't say what some is
/// for a while.
#[test]
fn what_a_server_shows_late_is_here_once_the_mailbox_is_read_through_again() {
    for seed in 0..60 {
        let mut dice = Dice::of(seed);
        let server = TestServer::new();
        let (mut session, mut held, mut made) = (server.session(), Held::default(), 0);
        for _ in 0..40 {
            if dice.below(3) == 0 {
                change_there(&server, &mut dice, &mut made);
            }
            if let Some(&uid) = server.uids(INBOX).last() {
                let trouble = [None, None, Some(Trouble::Unseen), Some(Trouble::Refused)];
                server.trouble(INBOX, uid, *dice.one_of(&trouble));
            }
            // Where it won't say what any of the new mail is, the pass fails, and the next tries again.
            if let Ok(changes) = session.sync(&scope(INBOX), &held.state) {
                held.take(&changes);
            }
        }
        server.uids(INBOX).into_iter().for_each(|uid| server.trouble(INBOX, uid, None));
        for _ in 0..PASSED_OVER + 3 {
            held.sync_through(&mut session, &scope(INBOX));
        }
        assert_eq!(here(&held), there(&server), "seed {seed}");
    }
}
