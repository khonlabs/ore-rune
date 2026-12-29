use ore_core::{
    Attachments, ChangeSet, Flags, Header, Progress, Reading, RemoteRef, ServerError, SyncCursor, SyncState, Timestamp,
};

use super::super::names::Name;
use super::super::testing::{Held, TestServer, Trouble, named, note, scope};
use super::BATCH;
use crate::Session;
use crate::session::{known, learn};

/// The UIDs `headers` name, as listed.
fn uids(headers: &[Header]) -> Vec<u32> {
    headers.iter().map(|header| Name::of(&header.reference).expect("a name the session wrote").uid).collect()
}

/// A server whose INBOX holds notes 1 to `count`, and Ore holding all of it, read to the end, and
/// once more to know that nothing changed meanwhile.
fn read_through(count: u32) -> (TestServer, Held) {
    let server = TestServer::new();
    for n in 1..=count {
        server.deliver("INBOX", &note(n), &[]);
    }
    let mut held = Held::default();
    let mut session = server.session();
    held.sync_through(&mut session, &scope("INBOX"));
    held.sync(&mut session, &scope("INBOX"));
    server.take_commands();
    (server, held)
}

#[test]
fn a_first_read_lists_the_newest_mail_first_a_batch_at_a_time() {
    let server = TestServer::new();
    server.deliver("INBOX", &note(1), &["\\Seen", "\\Flagged"]);
    for n in 2..=120 {
        server.deliver("INBOX", &note(n), &[]);
    }
    let mut held = Held::default();
    let batches = held.sync_through(&mut server.session(), &scope("INBOX"));

    let listed: Vec<Vec<u32>> = batches.iter().map(|changes| uids(&changes.upserts)).collect();
    let expected: Vec<Vec<u32>> = vec![(71..=120).collect(), (21..=70).collect(), (1..=20).collect()];
    assert_eq!(listed, expected);
    assert!(batches.iter().all(|changes| !changes.reset));
    assert_eq!(held.messages.len(), 120);
    assert!(held.state.progress.reached_end, "every message was listed");

    let newest = &held.messages[&named("INBOX", 101, 120)];
    assert_eq!((newest.subject.as_str(), newest.from.email.as_str()), ("Note 120", "ploy@example.com"));
    assert_eq!(newest.preview, "What note 120 says.");
    assert_eq!(newest.message_id.as_deref(), Some("note-120@example.com"));
    assert_eq!(newest.received, Timestamp::from_second(1_790_000_120).unwrap(), "when the server took it in");
    assert_eq!(newest.mailboxes, vec![super::super::testing::mailbox("INBOX")]);
    assert_eq!(held.messages[&named("INBOX", 101, 1)].flags, Flags::SEEN.union(Flags::FLAGGED));
}

#[test]
fn a_big_mailbox_is_read_back_only_so_far_at_first() {
    let (_, held) = read_through(230);
    assert_eq!(held.messages.len(), 200);
    assert_eq!(held.subjects().last().map(String::as_str), Some("Note 31"));
    assert!(!held.state.progress.reached_end, "older mail is on the server still");
}

#[test]
fn older_mail_is_read_back_a_batch_at_a_time_down_to_the_first() {
    let (server, mut held) = read_through(260);
    let mut session = server.session();
    let inbox = scope("INBOX");

    let back = held.older(&mut session, &inbox);
    assert_eq!(back.reading, Reading::Back);
    assert_eq!(uids(&back.upserts), (11..=60).collect::<Vec<_>>(), "the newest of the older");
    assert!(!back.reached_end);
    let back = held.older(&mut session, &inbox);
    assert_eq!(uids(&back.upserts), (1..=10).collect::<Vec<_>>());
    assert!(back.reached_end, "down to the first message");
    assert_eq!(held.messages.len(), 260);

    let nothing = held.older(&mut session, &inbox);
    assert!(nothing.upserts.is_empty() && nothing.cursor.is_none() && nothing.reached_end);

    // What was read back is held like the rest: gone from the server, it vanishes.
    server.expunge("INBOX", 5);
    server.deliver("INBOX", &note(261), &[]);
    let synced = held.sync(&mut session, &inbox);
    assert_eq!(uids(&synced.upserts), vec![261]);
    assert_eq!(synced.vanished, vec![named("INBOX", 101, 5)]);
}

#[test]
fn older_mail_is_looked_for_near_what_was_read_before_everywhere() {
    let (server, mut held) = read_through(2_000);
    let mut session = server.session();
    let mut searches = |held: &mut Held| {
        server.take_commands();
        let back = held.older(&mut session, &scope("INBOX"));
        let asked = server.take_commands().into_iter().filter(|command| command.starts_with("UID SEARCH")).collect();
        (uids(&back.upserts), asked)
    };
    let near = "UID SEARCH UID 800:1800 UNDELETED".to_owned();
    assert_eq!(searches(&mut held), ((1_751..=1_800).collect(), vec![near]));

    // Most of what was near is gone since: the rest is further down.
    (741..=1_740).for_each(|uid| server.expunge("INBOX", uid));
    let asked = ["UID SEARCH UID 750:1750 UNDELETED", "UID SEARCH UID 1:1750 UNDELETED"].map(str::to_owned);
    assert_eq!(searches(&mut held), ((701..=740).chain(1_741..=1_750).collect(), asked.to_vec()));
}

#[test]
fn nothing_older_is_read_from_a_mailbox_numbered_afresh_or_never_read() {
    let (server, mut held) = read_through(230);
    server.renumber("INBOX");
    let back = held.older(&mut server.session(), &scope("INBOX"));
    assert!(back.upserts.is_empty() && back.cursor.is_none() && !back.reset, "the next sync reads it anew");

    let never = server.session().older(&scope("INBOX"), &SyncState::default()).unwrap();
    assert!(never.upserts.is_empty() && never.cursor.is_none());
}

#[test]
fn new_mail_is_listed_after_what_was_read() {
    let (server, mut held) = read_through(3);
    server.deliver("INBOX", &note(4), &[]);
    server.deliver("INBOX", &note(5), &[]);
    let synced = held.sync(&mut server.session(), &scope("INBOX"));
    assert!(!synced.more());
    assert_eq!(uids(&synced.upserts), vec![4, 5]);
    assert_eq!(held.subjects(), ["Note 5", "Note 4", "Note 3", "Note 2", "Note 1"]);

    let again = held.sync(&mut server.session(), &scope("INBOX"));
    assert!(again.upserts.is_empty() && again.flags.iter().all(|(_, flags)| flags.is_empty()), "{again:?}");
    let quiet = held.sync(&mut server.session(), &scope("INBOX"));
    assert!(quiet.upserts.is_empty() && quiet.flags.is_empty() && quiet.vanished.is_empty());
}

#[test]
fn flags_changed_elsewhere_are_read_since_the_last_pass() {
    let (server, mut held) = read_through(3);
    server.set_flags("INBOX", 2, &["\\Seen", "\\Answered"]);
    let synced = held.sync(&mut server.session(), &scope("INBOX"));
    assert_eq!(synced.flags, vec![(named("INBOX", 101, 2), Flags::SEEN.union(Flags::ANSWERED))]);
    let again = held.sync(&mut server.session(), &scope("INBOX"));
    assert_eq!(again.flags, synced.flags, "read by the next pass too, for what the server didn't show the first");
    let reads: Vec<String> =
        server.take_commands().into_iter().filter(|command| command.contains("(UID FLAGS)")).collect();
    assert!(reads.len() == 2 && reads.iter().all(|command| command.contains("(CHANGEDSINCE")), "{reads:?}");

    held.sync(&mut server.session(), &scope("INBOX"));
    let commands = server.take_commands();
    assert!(!commands.iter().any(|command| command.contains("(UID FLAGS)")), "nothing changed: {commands:?}");
}

#[test]
fn what_the_server_counts_before_it_shows_it_is_read_once_it_does() {
    let (server, mut held) = read_through(3);
    let mut session = server.session();
    server.fall_behind("INBOX");
    server.deliver("INBOX", &note(4), &[]);
    server.set_flags("INBOX", 2, &["\\Seen"]);
    let synced = held.sync(&mut session, &scope("INBOX"));
    assert!(synced.upserts.is_empty() && synced.flags.is_empty(), "not shown yet: {synced:?}");

    server.catch_up("INBOX");
    let synced = held.sync(&mut session, &scope("INBOX"));
    assert_eq!(uids(&synced.upserts), [4]);
    assert_eq!(synced.flags, [(named("INBOX", 101, 2), Flags::SEEN)]);
}

#[test]
fn an_empty_mailbox_is_read_without_asking_of_any_message() {
    let (server, mut held) = read_through(0);
    let mut session = server.session();
    held.sync(&mut session, &scope("INBOX"));
    let commands = server.take_commands();
    assert!(!commands.iter().any(|command| command.starts_with("UID FETCH")), "{commands:?}");
    server.deliver("INBOX", &note(1), &[]);
    assert_eq!(uids(&held.sync(&mut session, &scope("INBOX")).upserts), [1]);
}

#[test]
fn a_server_keeping_no_mod_sequences_has_every_flag_read_each_pass() {
    let server = TestServer::new().without("CONDSTORE");
    for n in 1..=3 {
        server.deliver("INBOX", &note(n), &[]);
    }
    let mut held = Held::default();
    held.sync_through(&mut server.session(), &scope("INBOX"));
    server.set_flags("INBOX", 3, &["$Forwarded"]);
    let synced = held.sync(&mut server.session(), &scope("INBOX"));
    let mut flags = synced.flags;
    flags.sort_by(|a, b| a.0.cmp(&b.0));
    let expected = vec![
        (named("INBOX", 101, 1), Flags::empty()),
        (named("INBOX", 101, 2), Flags::empty()),
        (named("INBOX", 101, 3), Flags::FORWARDED),
    ];
    assert_eq!(flags, expected);
}

#[test]
fn mail_deleted_elsewhere_vanishes() {
    let (server, mut held) = read_through(3);
    server.expunge("INBOX", 2);
    let synced = held.sync(&mut server.session(), &scope("INBOX"));
    assert_eq!(synced.vanished, vec![named("INBOX", 101, 2)]);
    assert_eq!(held.subjects(), ["Note 3", "Note 1"]);
}

#[test]
fn a_name_of_another_mailbox_or_numbering_has_the_mailbox_read_anew() {
    for stale in [named("Archive", 104, 1), named("INBOX", 99, 1)] {
        let (server, mut held) = read_through(1);
        learn(&mut held.state.known, [stale]);
        let synced = held.sync(&mut server.session(), &scope("INBOX"));
        assert!(synced.reset && synced.is_through, "each message is found again by what it is");
        assert_eq!(uids(&synced.upserts), vec![1]);
    }
}

#[test]
fn a_mailbox_mail_is_sought_in_is_read_through_whatever_changed() {
    let (server, mut held) = read_through(2);
    let mut session = server.session();
    for _ in 0..2 {
        held.sync(&mut session, &scope("INBOX"));
    }
    server.take_commands();
    assert!(!held.sync(&mut session, &scope("INBOX")).is_through);
    assert_eq!(server.take_commands().len(), 1, "nothing changed in it");
    held.state.sought = 1;
    assert!(held.sync(&mut session, &scope("INBOX")).is_through);
}

#[test]
fn mail_a_mailbox_was_read_past_is_listed_whole_where_some_is_sought_among_it() {
    let (server, mut held) = read_through(BATCH as u32 + 10);
    held.messages.clear();
    held.state.known = known([]);
    let listed = |state: &SyncState| {
        let synced = server.session().sync(&scope("INBOX"), state).unwrap();
        (synced.upserts.len(), synced.is_through)
    };
    assert_eq!(listed(&held.state), (BATCH, false));
    held.state.sought = 1;
    assert_eq!(listed(&held.state), (BATCH + 10, true));
}

/// Mail sought in a mailbox isn't said not to be there while the server has some there it won't say what
/// it is: that may be it.
#[test]
fn a_mailbox_is_read_through_only_once_the_server_says_what_each_message_is() {
    let (server, mut held) = read_through(3);
    held.messages.clear();
    held.state.sought = 1;
    let is_through = |state: &SyncState| server.session().sync(&scope("INBOX"), state).unwrap().is_through;
    let refuse = |uids: &[u32], trouble: Option<Trouble>| {
        uids.iter().for_each(|&uid| server.trouble("INBOX", uid, trouble));
    };
    for (missing, refused) in [(1..=2, &[1, 2][..]), (1..=2, &[2]), (3..=3, &[3])] {
        let known_uids = (1..=3).filter(|uid| !missing.contains(uid));
        held.state.known = known(known_uids.map(|uid| named("INBOX", 101, uid)));
        refuse(refused, Some(Trouble::Refused));
        assert!(!is_through(&held.state), "{refused:?} refused");
        refuse(refused, None);
        assert!(is_through(&held.state), "{refused:?} said");
    }
    // Numbered afresh too.
    server.renumber("INBOX");
    refuse(&[2], Some(Trouble::Refused));
    let read = held.sync(&mut server.session(), &scope("INBOX"));
    assert!(read.reset && !read.is_through);
    refuse(&[2], None);
    assert!(is_through(&held.state));
}

#[test]
fn a_mailbox_numbered_afresh_is_read_back_past_all_ore_had_of_it() {
    let server = TestServer::new();
    (1..=250).for_each(|n| {
        server.deliver("INBOX", &note(n), &[]);
    });
    let (mut session, mut held) = (server.session(), Held::default());
    held.sync_through(&mut session, &scope("INBOX"));
    held.older(&mut session, &scope("INBOX"));
    assert_eq!(held.messages.len(), 250);
    server.renumber("INBOX");
    let read = held.sync_through(&mut session, &scope("INBOX"));
    assert_eq!((held.messages.len(), read.len()), (250, 5));
    let is_through: Vec<bool> = read.iter().map(|changes| changes.is_through).collect();
    assert_eq!(is_through, [false, false, false, false, true], "once every batch is in");
}

#[test]
fn a_mailbox_numbered_afresh_is_read_anew() {
    let (server, mut held) = read_through(3);
    server.renumber("INBOX");
    let synced = held.sync(&mut server.session(), &scope("INBOX"));
    assert!(synced.reset, "what the scope held is forgotten");
    let validity = server.validity("INBOX");
    let mut references: Vec<RemoteRef> = held.messages.keys().cloned().collect();
    references.sort();
    assert_eq!(references, (1..=3).map(|uid| named("INBOX", validity, uid)).collect::<Vec<_>>());
}

#[test]
fn a_cursor_the_session_didnt_write_has_the_mailbox_read_anew() {
    let server = TestServer::new();
    server.deliver("INBOX", &note(1), &[]);
    let state = SyncState {
        progress: Progress {
            cursor: Some(SyncCursor::new("imap0 7")),
            reached_end: true,
            new_since: Some(Timestamp::UNIX_EPOCH),
            read_to: None,
        },
        known: known([named("INBOX", 101, 1)]),
        ..SyncState::default()
    };
    let synced = server.session().sync(&scope("INBOX"), &state).unwrap();
    assert!(synced.reset);
    assert_eq!(uids(&synced.upserts), vec![1]);
    assert!(synced.vanished.is_empty(), "the reset forgets what was held");
}

#[test]
fn a_mailbox_deleted_elsewhere_has_no_mail_and_one_that_wont_open_is_refused() {
    let (server, held) = read_through(1);
    let gone = server.session().sync(&scope("Gone"), &held.state).unwrap();
    let vanished = vec![named("INBOX", 101, 1)];
    assert_eq!(gone, ChangeSet { vanished, is_through: true, ..ChangeSet::new(scope("Gone")) });
    server.break_mailbox("INBOX");
    let broken = server.session().sync(&scope("INBOX"), &held.state);
    assert!(matches!(broken, Err(ServerError::Refused(_))), "{broken:?}");
}

#[test]
fn mail_marked_to_be_deleted_is_gone_until_it_is_unmarked() {
    let server = TestServer::new();
    server.deliver("INBOX", &note(1), &["\\Deleted"]);
    server.deliver("INBOX", &note(2), &[]);
    let mut held = Held::default();
    let mut session = server.session();
    held.sync_through(&mut session, &scope("INBOX"));
    assert_eq!(held.subjects(), ["Note 2"], "a first read passes it over");

    server.deliver("INBOX", &note(3), &["\\Seen", "\\Deleted"]);
    server.set_flags("INBOX", 2, &["\\Deleted"]);
    let synced = held.sync(&mut session, &scope("INBOX"));
    assert_eq!((synced.vanished, held.messages.len()), (vec![named("INBOX", 101, 2)], 0));

    server.set_flags("INBOX", 1, &[]);
    server.set_flags("INBOX", 2, &["\\Flagged"]);
    held.sync(&mut session, &scope("INBOX"));
    assert_eq!(held.subjects(), ["Note 2", "Note 1"], "unmarked elsewhere, each is mail again");
    assert_eq!(held.messages[&named("INBOX", 101, 2)].flags, Flags::FLAGGED);
}

#[test]
fn older_mail_marked_to_be_deleted_isnt_read_back() {
    let (server, mut held) = read_through(210);
    server.set_flags("INBOX", 4, &["\\Deleted"]);
    let back = held.older(&mut server.session(), &scope("INBOX"));
    assert_eq!(uids(&back.upserts), [1, 2, 3, 5, 6, 7, 8, 9, 10]);
}

#[test]
fn mail_shown_late_is_listed_by_the_next_pass() {
    let (server, mut held) = read_through(1);
    let mut session = server.session();
    let late = server.deliver("INBOX", &note(2), &[]);
    server.trouble("INBOX", late, Some(Trouble::Unseen));
    server.deliver("INBOX", &note(3), &[]);
    held.sync(&mut session, &scope("INBOX"));
    assert_eq!(held.subjects(), ["Note 3", "Note 1"], "the server hadn't shown it yet");

    server.trouble("INBOX", late, None);
    held.sync(&mut session, &scope("INBOX"));
    assert_eq!(held.subjects(), ["Note 3", "Note 2", "Note 1"]);
}

/// A message read past lies among mail Ore knows: found, it may be old mail unmarked for deletion as
/// well as mail that came and wasn't shown.
#[test]
fn of_the_mail_read_past_only_what_was_received_since_is_said_to_have_come() {
    let (server, mut held) = read_through(4);
    let mut session = server.session();
    let received = |held: &Held, uid| held.messages[&named("INBOX", 101, uid)].received;
    held.state.progress.new_since = Some(received(&held, 3));
    server.set_flags("INBOX", 2, &["\\Deleted"]);
    server.set_flags("INBOX", 4, &["\\Deleted"]);
    held.sync(&mut session, &scope("INBOX"));
    server.set_flags("INBOX", 2, &[]);
    server.set_flags("INBOX", 4, &[]);
    server.deliver("INBOX", &note(5), &[]);

    let changes = held.sync(&mut session, &scope("INBOX"));
    assert_eq!(uids(&changes.upserts), [5, 2, 4]);
    let came = Some(vec![named("INBOX", 101, 5), named("INBOX", 101, 4)]);
    assert_eq!(changes.came, came, "the older one was there all along");
    assert_eq!(held.sync(&mut session, &scope("INBOX")).came, None, "nothing was missing");
}

#[test]
fn mail_deleted_for_good_here_isnt_missed() {
    let (server, held) = read_through(2);
    let mut state = held.state.clone();
    let deleted = named("INBOX", 101, 1);
    state.known.remove(&deleted);
    state.let_go.insert(deleted);
    let synced = server.session().sync(&scope("INBOX"), &state).unwrap();
    assert!(synced.upserts.is_empty(), "{:?}", synced.upserts);
}

#[test]
fn a_message_the_server_wont_read_costs_the_others_nothing() {
    let (server, mut held) = read_through(1);
    let mut session = server.session();
    for n in 2..=9 {
        server.deliver("INBOX", &note(n), &[]);
    }
    server.trouble("INBOX", 5, Some(Trouble::Refused));
    let synced = held.sync(&mut session, &scope("INBOX"));
    assert_eq!(uids(&synced.upserts), [2, 3, 4, 6, 7, 8, 9]);
    assert!(held.messages.values().all(|header| !header.preview.is_empty()));

    server.trouble("INBOX", 5, None);
    let synced = held.sync(&mut session, &scope("INBOX"));
    assert_eq!(uids(&synced.upserts), [5], "it is asked for again until the server reads it");
}

#[test]
fn a_mailbox_none_of_whose_new_mail_can_be_read_is_refused() {
    let (server, held) = read_through(1);
    for n in 2..=3 {
        server.deliver("INBOX", &note(n), &[]);
        server.trouble("INBOX", n, Some(Trouble::Refused));
    }
    let synced = server.session().sync(&scope("INBOX"), &held.state);
    assert!(matches!(synced, Err(ServerError::Refused(_))), "{synced:?}");
}

#[test]
fn a_message_without_a_header_or_a_date_is_listed_all_the_same() {
    let server = TestServer::new();
    server.deliver("INBOX", &note(1), &["\\Seen"]);
    server.trouble("INBOX", 1, Some(Trouble::Blank));
    let mut held = Held::default();
    held.sync_through(&mut server.session(), &scope("INBOX"));
    let blank = &held.messages[&named("INBOX", 101, 1)];
    assert_eq!((blank.subject.as_str(), blank.flags), ("", Flags::SEEN));
    assert_eq!(blank.received, Timestamp::UNIX_EPOCH, "no one dates it");
    assert_eq!(server.connections(), 1);
}

#[test]
fn a_server_put_back_from_a_backup_has_every_flag_read_again() {
    let (server, mut held) = read_through(2);
    server.set_flags("INBOX", 1, &["\\Seen"]);
    server.count_from("INBOX", 1);
    held.sync(&mut server.session(), &scope("INBOX"));
    assert_eq!(held.messages[&named("INBOX", 101, 1)].flags, Flags::SEEN);
}

/// A note with a file: its words quoted-printable, its file base64.
fn with_file() -> String {
    "From: Anan <anan@example.org>\r\nTo: Me <me@example.com>\r\nSubject: Plan\r\n\
     Date: Wed, 2 Jan 2030 09:00:00 +0000\r\nMessage-ID: <plan@example.org>\r\nMIME-Version: 1.0\r\n\
     Content-Type: multipart/mixed; boundary=\"b1\"\r\n\r\n\
     --b1\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n\
     Lunch at the caf=C3=A9 on Friday?\r\n\
     --b1\r\nContent-Type: application/pdf; name=\"plan.pdf\"\r\n\
     Content-Disposition: attachment; filename=\"plan.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\n\
     JVBERi0xLjQK\r\n--b1--\r\n"
        .to_owned()
}

/// A note written in HTML only, its words after a style sheet.
fn in_html() -> String {
    "From: News <news@example.net>\r\nTo: Me <me@example.com>\r\nSubject: News\r\n\
     Date: Thu, 3 Jan 2030 09:00:00 +0000\r\nMessage-ID: <news@example.net>\r\nMIME-Version: 1.0\r\n\
     Content-Type: text/html; charset=utf-8\r\n\r\n\
     <html><head><style>p { color: red }</style></head><body><p>Hello <b>there</b>, the news.</p></body></html>\r\n"
        .to_owned()
}

#[test]
fn a_list_shows_files_and_previews_without_the_whole_message_read() {
    let server = TestServer::new();
    server.deliver("INBOX", &with_file(), &[]);
    server.deliver("INBOX", &in_html(), &[]);
    let mut held = Held::default();
    held.sync_through(&mut server.session(), &scope("INBOX"));

    let plan = &held.messages[&named("INBOX", 101, 1)];
    assert_eq!(plan.preview, "Lunch at the café on Friday?");
    assert_eq!(plan.size, Some(with_file().len() as u64), "weighed as the server keeps it");
    let files: Vec<(&str, &str, &str, u64)> = plan
        .attachments
        .listed()
        .iter()
        .map(|file| (file.part.as_str(), file.name.as_str(), file.mime_type.as_str(), file.size))
        .collect();
    assert_eq!(files, vec![("2", "plan.pdf", "application/pdf", 9)]);
    assert_eq!(held.messages[&named("INBOX", 101, 2)].preview, "Hello there, the news.");

    let commands = server.take_commands();
    assert!(commands.iter().any(|command| command.contains("BODY.PEEK[1]<0.4096>")), "{commands:?}");
    assert!(commands.iter().any(|command| command.contains("BODY.PEEK[1]<0.16384>")), "{commands:?}");
    let read_whole =
        commands.iter().find(|command| command.contains("BODY.PEEK[]") || command.contains("BODY.PEEK[2]"));
    assert_eq!(read_whole, None, "neither a message nor its file is read whole");
}

/// A note with another message attached, as a bounce carries the one it returns: written to two
/// people, in two versions.
fn with_a_message_attached() -> String {
    "From: Mail System <mailer@example.org>\r\nTo: Me <me@example.com>\r\nSubject: Returned\r\n\
     Date: Fri, 4 Jan 2030 09:00:00 +0000\r\nMessage-ID: <returned@example.org>\r\nMIME-Version: 1.0\r\n\
     Content-Type: multipart/mixed; boundary=\"b1\"\r\n\r\n\
     --b1\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nIt didn't arrive.\r\n\
     --b1\r\nContent-Type: message/rfc822\r\n\
     Content-Disposition: attachment; filename=\"plan.eml\"\r\n\r\n\
     From: Me <me@example.com>\r\nTo: Anan <anan@example.org>, Ploy <ploy@example.com>\r\n\
     Subject: Plan\r\nMessage-ID: <plan@example.com>\r\nMIME-Version: 1.0\r\n\
     Content-Type: multipart/alternative; boundary=\"b2\"\r\n\r\n\
     --b2\r\nContent-Type: text/plain\r\n\r\nLunch?\r\n\
     --b2\r\nContent-Type: text/html\r\n\r\n<p>Lunch?</p>\r\n--b2--\r\n\
     --b1--\r\n"
        .to_owned()
}

#[test]
fn a_message_with_another_attached_is_listed_with_it_as_a_file() {
    let server = TestServer::new();
    server.deliver("INBOX", &with_a_message_attached(), &[]);
    let mut held = Held::default();
    held.sync_through(&mut server.session(), &scope("INBOX"));
    let returned = &held.messages[&named("INBOX", 101, 1)];
    assert_eq!(returned.preview, "It didn't arrive.");
    let files: Vec<(&str, &str)> =
        returned.attachments.listed().iter().map(|file| (file.name.as_str(), file.mime_type.as_str())).collect();
    assert_eq!(files, [("plan.eml", "message/rfc822")]);
}

#[test]
fn a_message_whose_structure_cant_be_read_is_listed_from_its_header_and_costs_the_others_nothing() {
    let server = TestServer::new();
    server.deliver("INBOX", &note(1), &[]);
    server.deliver("INBOX", &note(2), &["\\Seen"]);
    server.deliver("INBOX", &with_file(), &[]);
    server.deliver("INBOX", &note(4), &[]);
    server.garble_structure("INBOX", 2);
    server.garble_structure("INBOX", 3);
    let mut held = Held::default();
    held.sync_through(&mut server.session(), &scope("INBOX"));

    assert_eq!(held.subjects(), ["Note 4", "Plan", "Note 2", "Note 1"]);
    assert_eq!(server.connections(), 1, "the conversation goes on");
    let listed = |uid| &held.messages[&named("INBOX", 101, uid)];
    assert_eq!(listed(1).preview, "What note 1 says.");
    assert_eq!((listed(2).flags, listed(2).size), (Flags::SEEN, Some(note(2).len() as u64)));
    assert_eq!(listed(2).attachments, Attachments::Unlisted { files: false }, "its header says it is text alone");
    assert_eq!(listed(3).attachments, Attachments::Unlisted { files: true }, "its header says it carries more");
}

/// iCloud's structures leave quotes in a name as they are, and end a list past a space.
#[test]
fn mail_on_icloud_is_listed_with_its_preview_and_its_files() {
    let server = TestServer::icloud();
    let named_so = with_file().replace("filename=\"plan.pdf\"", "filename=\"The \\\"big\\\" plan.pdf\"");
    server.deliver("INBOX", &named_so.replace("name=\"plan.pdf\"", "name=\"The \\\"big\\\" plan.pdf\""), &[]);
    let mut held = Held::default();
    held.sync_through(&mut server.session(), &scope("INBOX"));
    let listed = &held.messages[&named("INBOX", 101, 1)];
    assert_eq!(listed.preview, "Lunch at the café on Friday?");
    let Attachments::Listed(files) = &listed.attachments else { panic!("{:?}", listed.attachments) };
    assert_eq!(files.iter().map(|file| &file.name[..]).collect::<Vec<_>>(), ["The \"big\" plan.pdf"]);
}

#[test]
fn messages_deleted_on_a_phone_are_gone_though_a_search_finds_them_still() {
    let server = TestServer::icloud();
    for n in 1..=2 {
        server.deliver("INBOX", &note(n), &[]);
    }
    let names = [1, 2].map(|uid| named("INBOX", 101, uid));
    server.expunge("INBOX", 2);
    let sets = server.session().refetch(&names).unwrap();
    assert_eq!((uids(&sets[0].upserts), &sets[0].vanished[..]), (vec![1], &names[1..]));
}

#[test]
fn messages_are_read_again_by_name() {
    let (server, _) = read_through(3);
    server.expunge("INBOX", 3);
    let asked = [named("INBOX", 101, 1), named("INBOX", 101, 3), named("Gone", 7, 1), RemoteRef::new("not a name")];
    let sets = server.session().refetch(&asked).unwrap();
    let read: Vec<(String, Vec<u32>, Vec<RemoteRef>)> = sets
        .into_iter()
        .map(|changes| (format!("{:?}", changes.scope), uids(&changes.upserts), changes.vanished))
        .collect();
    let expected = vec![
        (format!("{:?}", scope("Gone")), Vec::new(), vec![named("Gone", 7, 1)]),
        (format!("{:?}", scope("INBOX")), vec![1], vec![named("INBOX", 101, 3)]),
        (format!("{:?}", ore_core::SyncScope::Account), Vec::new(), vec![RemoteRef::new("not a name")]),
    ];
    assert_eq!(read, expected);
}

#[test]
fn messages_read_again_by_names_that_no_longer_hold_have_their_mailbox_read_anew() {
    let (server, _) = read_through(3);
    let sets = server.session().refetch(&[named("INBOX", 101, 1), named("INBOX", 99, 2)]).unwrap();
    assert_eq!(sets, [ChangeSet { reset: true, ..ChangeSet::new(scope("INBOX")) }], "none of them is gone for it");
}

#[test]
fn messages_of_a_mailbox_the_server_fails_to_read_dont_vanish() {
    let (server, _) = read_through(3);
    server.break_mailbox("INBOX");
    let refetched = server.session().refetch(&[named("INBOX", 101, 1)]);
    assert!(matches!(refetched, Err(ServerError::Refused(_))), "{refetched:?}");
}

#[test]
fn a_message_the_server_has_and_wont_say_what_it_is_doesnt_vanish() {
    let (server, _) = read_through(3);
    server.trouble("INBOX", 2, Some(Trouble::Refused));
    server.expunge("INBOX", 3);
    let mut session = server.session();
    let names = [1, 2, 3].map(|uid| named("INBOX", 101, uid));
    for asked in [&names[..], &names[1..2]] {
        let refetched = session.refetch(asked);
        assert!(matches!(refetched, Err(ServerError::Refused(_))), "{refetched:?}");
    }
    let sets = session.refetch(&[names[0].clone(), names[2].clone()]).unwrap();
    assert_eq!((uids(&sets[0].upserts), &sets[0].vanished[..]), (vec![1], &names[2..]), "asked of without it");
}

#[test]
fn a_message_of_a_mailbox_the_server_fails_to_read_isnt_said_to_be_gone() {
    let (server, _) = read_through(1);
    server.break_mailbox("INBOX");
    let source = server.session().source(&named("INBOX", 101, 1));
    let Err(ServerError::Refused(why)) = source else { panic!("refused: {source:?}") };
    assert!(why.contains("Something went wrong with that mailbox"), "{why}");
}

#[test]
fn a_message_is_read_whole_by_name() {
    let (server, _) = read_through(3);
    let mut session = server.session();
    assert_eq!(session.source(&named("INBOX", 101, 2)).unwrap(), note(2).into_bytes());

    server.expunge("INBOX", 2);
    let gone = Err(ServerError::Refused("The server no longer has that message.".to_owned()));
    assert_eq!(session.source(&named("INBOX", 101, 2)), gone);
    assert_eq!(session.source(&named("INBOX", 99, 1)), gone, "numbered afresh since");
    assert_eq!(session.source(&named("Gone", 7, 1)), gone);
}

#[test]
fn a_message_the_server_gives_nothing_of_isnt_read_as_an_empty_one() {
    let server = TestServer::new();
    server.deliver("INBOX", "", &[]);
    let nothing = Err(ServerError::Refused("The server has nothing of that message.".to_owned()));
    assert_eq!(server.session().source(&named("INBOX", 101, 1)), nothing);
}

#[test]
fn a_mailbox_of_more_than_the_server_looks_through_at_a_time_loses_none_of_its_mail() {
    let server = TestServer::new().taking_at_a_time(10);
    for n in 1..=25 {
        server.deliver("INBOX", &note(n), &[]);
    }
    let mut session = server.session();
    let mut held = Held::default();
    held.sync_through(&mut session, &scope("INBOX"));
    assert_eq!(held.messages.len(), 25);

    server.deliver("INBOX", &note(26), &[]);
    server.set_flags("INBOX", 2, &["\\Flagged"]);
    held.sync_through(&mut session, &scope("INBOX"));
    assert_eq!(held.messages.len(), 26, "one not looked through isn’t gone");
    assert_eq!(held.messages[&named("INBOX", 101, 2)].flags, Flags::FLAGGED);

    let survey = session.survey(&held.state).unwrap().expect("an IMAP server says");
    assert_eq!(survey.standings.len(), 26);
}
