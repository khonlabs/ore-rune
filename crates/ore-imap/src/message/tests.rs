use jiff::Timestamp;

use super::{Appended, Moved, Searched, Store, internal_date};
use crate::UidSet;
use crate::testing::{client, sent};

#[test]
fn search_gathers_what_it_found() {
    let mut client = client("", "* SEARCH 4 9\r\n* SEARCH 12 (MODSEQ 50)\r\na1 OK\r\n");
    let found = client.uid_search("UID 4:4294967295").unwrap();
    assert_eq!(sent(&client), "a1 UID SEARCH UID 4:4294967295\r\n");
    assert_eq!(found, Searched { uids: vec![4, 9, 12], highest_modseq: Some(50) });
}

#[test]
fn fetch_keeps_only_what_was_asked() {
    let mut client = client(
        "",
        "* 1 FETCH (UID 4 FLAGS (\\Seen))\r\n\
         * 2 FETCH (FLAGS (\\Flagged))\r\n\
         * 7 FETCH (UID 90 FLAGS ())\r\n\
         * 3 FETCH (UID 5 FLAGS ())\r\n\
         a1 OK\r\n",
    );
    let fetched = client.uid_fetch(&UidSet::of([4, 5]), "(UID FLAGS)", None).unwrap();
    assert_eq!(sent(&client), "a1 UID FETCH 4:5 (UID FLAGS)\r\n");
    let uids: Vec<_> = fetched.iter().map(|fetch| fetch.uid()).collect();
    assert_eq!(uids, [Some(4), Some(5)], "news of other messages is passed over");
}

#[test]
fn fetch_puts_together_what_came_in_pieces() {
    let mut client = client("", "* 1 FETCH (UID 4 FLAGS (\\Seen))\r\n* 1 FETCH (UID 4 RFC822.SIZE 99)\r\na1 OK\r\n");
    let fetched = client.uid_fetch(&UidSet::of([4]), "(UID FLAGS RFC822.SIZE)", None).unwrap();
    assert_eq!(fetched.len(), 1);
    assert_eq!((fetched[0].flags(), fetched[0].size()), (Some(&["\\Seen".to_owned()][..]), Some(99)));
}

#[test]
fn fetch_says_when_a_message_it_cant_name_went_unread() {
    let mut client =
        client("", "* 1 FETCH (BODYSTRUCTURE (\"TEXT\") UID 4)\r\n* 2 FETCH (UID 5 BODYSTRUCTURE ())\r\na1 OK\r\n");
    let fetched = client.uid_fetch(&UidSet::of([4, 5]), "(UID BODYSTRUCTURE)", None).unwrap();
    assert!(fetched.iter().all(|fetch| fetch.is_cut_short()));
    assert_eq!(fetched.iter().map(|fetch| fetch.uid()).collect::<Vec<_>>(), [None, Some(5)]);
}

#[test]
fn fetch_passes_over_the_newest_message_a_star_would_bring() {
    let mut client = client("", "* 30 FETCH (UID 80 FLAGS ())\r\na1 OK\r\n");
    let fetched = client.uid_fetch(&UidSet::starting_at(100), "(UID FLAGS)", None).unwrap();
    assert!(fetched.is_empty());
}

#[test]
fn fetch_asks_for_changes_since_a_mod_sequence() {
    let mut client = client("", "a1 OK\r\n");
    client.uid_fetch(&UidSet::starting_at(1), "(UID FLAGS)", Some(12345)).unwrap();
    assert_eq!(sent(&client), "a1 UID FETCH 1:4294967295 (UID FLAGS) (CHANGEDSINCE 12345)\r\n");
}

#[test]
fn nothing_is_asked_of_no_messages() {
    let mut client = client("", "");
    let none = UidSet::of([]);
    assert!(client.uid_fetch(&none, "(UID)", None).unwrap().is_empty());
    client.uid_store(&none, Store::Add, &["\\Seen"]).unwrap();
    client.uid_store_labels(&none, Store::Add, &[b"\\Inbox"]).unwrap();
    assert_eq!(client.uid_move(&none, b"Archive").unwrap(), []);
    client.uid_expunge(&none).unwrap();
    assert_eq!(sent(&client), "");
}

#[test]
fn store_adds_and_takes_away_flags_silently() {
    let mut client = client("", "a1 OK\r\na2 OK\r\n");
    client.uid_store(&UidSet::of([3, 4]), Store::Add, &["\\Seen", "\\Flagged"]).unwrap();
    client.uid_store(&UidSet::of([8]), Store::Remove, &["$Junk"]).unwrap();
    assert_eq!(
        sent(&client),
        "a1 UID STORE 3:4 +FLAGS.SILENT (\\Seen \\Flagged)\r\na2 UID STORE 8 -FLAGS.SILENT ($Junk)\r\n"
    );
}

#[test]
fn move_says_where_each_message_went() {
    let mut client = client(
        "MOVE UIDPLUS",
        "* OK [COPYUID 432 10:11 200:201] Moved\r\n* 2 EXPUNGE\r\n* 1 EXPUNGE\r\na1 OK Done\r\n",
    );
    let moved = client.uid_move(&UidSet::of([10, 11]), b"Archive").unwrap();
    assert_eq!(sent(&client), "a1 UID MOVE 10:11 \"Archive\"\r\n");
    assert_eq!(moved, [Moved { validity: 432, uids: vec![(10, 200), (11, 201)] }]);
}

#[test]
fn move_copies_then_deletes_where_the_server_cant_move() {
    let mut client = client("UIDPLUS", "a1 OK [COPYUID 432 7 300] Copied\r\na2 OK\r\na3 OK\r\n");
    let moved = client.uid_move(&UidSet::of([7]), b"Trash").unwrap();
    assert_eq!(
        sent(&client),
        "a1 UID COPY 7 \"Trash\"\r\na2 UID STORE 7 +FLAGS.SILENT (\\Deleted)\r\na3 UID EXPUNGE 7\r\n"
    );
    assert_eq!(moved, [Moved { validity: 432, uids: vec![(7, 300)] }]);
}

/// 301 UIDs no two of which are next to one another: one more than a command names.
fn too_many_for_one() -> UidSet {
    UidSet::of((1..=301).map(|n| 2 * n))
}

#[test]
fn a_move_of_more_than_a_command_names_goes_in_two_and_keeps_what_each_says() {
    let mut client = client(
        "MOVE UIDPLUS",
        "* OK [COPYUID 432 2,4 200:201] Moved\r\na1 OK Done\r\na2 OK [COPYUID 432 602 202] Done\r\n",
    );
    let moved = client.uid_move(&too_many_for_one(), b"Archive").unwrap();
    let went = |uids: &[(u32, u32)]| Moved { validity: 432, uids: uids.to_vec() };
    assert_eq!(moved, [went(&[(2, 200), (4, 201)]), went(&[(602, 202)])]);
    let sent = sent(&client);
    assert!(sent.starts_with("a1 UID MOVE 2,4,6,") && sent.ends_with("a2 UID MOVE 602 \"Archive\"\r\n"), "{sent}");
}

#[test]
fn flags_labels_and_deletions_of_more_than_a_command_names_go_in_two() {
    let script: String = (1..=8).map(|n| format!("a{n} OK\r\n")).collect();
    let mut client = client("UIDPLUS", &script);
    let many = too_many_for_one();
    client.uid_store(&many, Store::Add, &["\\Seen"]).unwrap();
    client.uid_store_labels(&many, Store::Remove, &[b"\\Inbox"]).unwrap();
    client.uid_expunge(&many).unwrap();
    let sent = sent(&client);
    let last: Vec<&str> = sent.lines().filter(|line| line.contains(" 602")).collect();
    let expected = [
        "a2 UID STORE 602 +FLAGS.SILENT (\\Seen)",
        "a4 UID STORE 602 -X-GM-LABELS.SILENT (\\Inbox)",
        "a6 UID STORE 602 +FLAGS.SILENT (\\Deleted)",
        "a8 UID EXPUNGE 602",
    ];
    assert_eq!(last, expected);
}

#[test]
fn a_move_the_server_doesnt_say_of_is_unknown() {
    let mut client = client("MOVE", "a1 OK Done\r\n");
    assert_eq!(client.uid_move(&UidSet::of([7]), b"Trash").unwrap(), []);
}

#[test]
fn deleting_expunges_the_whole_mailbox_where_the_server_cant_by_uid() {
    let mut client = client("", "a1 OK\r\na2 OK\r\n");
    client.uid_expunge(&UidSet::of([5])).unwrap();
    assert_eq!(sent(&client), "a1 UID STORE 5 +FLAGS.SILENT (\\Deleted)\r\na2 EXPUNGE\r\n");
}

#[test]
fn append_files_a_message_flagged_and_dated() {
    let mut client = client("LITERAL+ UIDPLUS", "a1 OK [APPENDUID 38505 3955] APPEND completed\r\n");
    let date: Timestamp = "2026-02-07T03:04:05Z".parse().unwrap();
    let appended = client.append(b"Drafts", &["\\Draft", "\\Seen"], Some(date), b"Subject: x\r\n\r\nHi").unwrap();
    assert_eq!(
        sent(&client),
        "a1 APPEND \"Drafts\" (\\Draft \\Seen) \" 7-Feb-2026 03:04:05 +0000\" {16+}\r\nSubject: x\r\n\r\nHi\r\n"
    );
    assert_eq!(appended, Some(Appended { validity: 38505, uid: 3955 }));
}

#[test]
fn append_without_flags_or_date() {
    let mut client = client("", "+ Ready\r\na1 OK APPEND completed\r\n");
    assert_eq!(client.append(b"Sent", &[], None, b"x").unwrap(), None);
    assert_eq!(sent(&client), "a1 APPEND \"Sent\" {1}\r\nx\r\n");
}

#[test]
fn internal_dates_pad_their_day_with_a_space() {
    assert_eq!(internal_date("2026-12-25T23:59:59Z".parse().unwrap()), "25-Dec-2026 23:59:59 +0000");
    assert_eq!(internal_date("2026-01-01T00:00:00Z".parse().unwrap()), " 1-Jan-2026 00:00:00 +0000");
}

#[test]
fn gmails_own_labels_go_as_atoms_and_the_persons_as_strings() {
    let mut client = client("", "a1 OK\r\na2 OK\r\n");
    let labels: [&[u8]; 3] = [b"\\Inbox", b"Work \"2026\"", b"\\Important"];
    client.uid_store_labels(&UidSet::of([3, 4]), Store::Add, &labels).unwrap();
    client.uid_store_labels(&UidSet::of([9]), Store::Remove, &[b"Trip/\\Odd"]).unwrap();
    assert_eq!(
        sent(&client),
        "a1 UID STORE 3:4 +X-GM-LABELS.SILENT (\\Inbox \"Work \\\"2026\\\"\" \\Important)\r\n\
         a2 UID STORE 9 -X-GM-LABELS.SILENT (\"Trip/\\\\Odd\")\r\n"
    );
}
