use super::{Moved, Searched, Store};
use crate::testing::{client, sent};
use crate::{Code, Error, UidSet};

#[test]
fn search_gathers_what_it_found() {
    let mut client = client("", "* SEARCH 4 9\r\n* SEARCH 12 (MODSEQ 50)\r\na1 OK\r\n");
    let found = client.uid_search_in(&UidSet::starting_at(4), "ALL").unwrap();
    assert_eq!(sent(&client), "a1 UID SEARCH UID 4:4294967295 ALL\r\n");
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
fn deleting_where_the_server_expunges_only_a_whole_mailbox_spares_what_others_marked() {
    let mut client = client("", "* SEARCH 34 5 27\r\na1 OK\r\na2 OK\r\na3 OK\r\na4 OK\r\na5 OK\r\n");
    client.uid_expunge(&UidSet::of([5, 7])).unwrap();
    assert_eq!(
        sent(&client),
        "a1 UID SEARCH DELETED\r\n\
         a2 UID STORE 27,34 -FLAGS.SILENT (\\Deleted)\r\n\
         a3 UID STORE 5,7 +FLAGS.SILENT (\\Deleted)\r\n\
         a4 EXPUNGE\r\n\
         a5 UID STORE 27,34 +FLAGS.SILENT (\\Deleted)\r\n"
    );

    // Nothing of others', and a server that won't expunge.
    let mut client = crate::testing::client("", "* SEARCH\r\na1 OK\r\na2 OK\r\na3 NO Not now\r\n");
    assert!(matches!(client.uid_expunge(&UidSet::of([5])), Err(crate::Error::Refused(_))));
    assert_eq!(sent(&client), "a1 UID SEARCH DELETED\r\na2 UID STORE 5 +FLAGS.SILENT (\\Deleted)\r\na3 EXPUNGE\r\n");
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

#[test]
fn what_a_server_left_that_takes_so_many_messages_at_a_time_is_asked_again() {
    // As RFC 9738 and Yahoo's own guide show it, a thousand at a time.
    let mut searching = client(
        "",
        "* SEARCH 25000 24998 23221\r\na1 OK [MESSAGELIMIT 1000 23221] SEARCH completed with 1000 partial results\r\n\
         * SEARCH 23219 22000\r\na2 OK\r\n",
    );
    let asked = UidSet::of(22_000..=25_000);
    let found = searching.uid_search_in(&asked, "UNDELETED").unwrap();
    assert_eq!(found.uids, [25_000, 24_998, 23_221, 23_219, 22_000]);
    assert_eq!(
        sent(&searching),
        "a1 UID SEARCH UID 22000:25000 UNDELETED\r\na2 UID SEARCH UID 22000:23220 UNDELETED\r\n"
    );

    let mut anywhere = client("", "* SEARCH 9 8\r\na1 OK [MESSAGELIMIT 2 8] Partial\r\n* SEARCH 3\r\na2 OK\r\n");
    assert_eq!(anywhere.uid_search("UNDELETED").unwrap().uids, [9, 8, 3]);
    assert_eq!(sent(&anywhere), "a1 UID SEARCH UNDELETED\r\na2 UID SEARCH UID 1:7 UNDELETED\r\n");

    let mut fetching = client(
        "",
        "* 2 FETCH (UID 9 FLAGS ())\r\n* NO [MESSAGELIMIT 1 9] Partial\r\na1 OK [EXPUNGEISSUED] Some are gone\r\n\
         * 1 FETCH (UID 4 FLAGS ())\r\na2 OK\r\n",
    );
    let fetched = fetching.uid_fetch(&UidSet::of([4, 9]), "(UID FLAGS)", None).unwrap();
    assert_eq!(fetched.iter().filter_map(|fetch| fetch.uid()).collect::<Vec<_>>(), [9, 4]);

    let mut storing = client("", "a1 OK [MESSAGELIMIT 2 5] STORE completed for the last 2 messages\r\na2 OK\r\n");
    storing.uid_store(&UidSet::of([4, 5, 9]), Store::Add, &["\\Seen"]).unwrap();
    assert_eq!(
        sent(&storing),
        "a1 UID STORE 4:5,9 +FLAGS.SILENT (\\Seen)\r\na2 UID STORE 4 +FLAGS.SILENT (\\Seen)\r\n"
    );

    let mut moving = client(
        "MOVE UIDPLUS",
        "* OK [COPYUID 7 5,9 1:2] Some messages were not moved\r\n* 3 EXPUNGE\r\n* 2 EXPUNGE\r\n\
         a1 OK [MESSAGELIMIT 2 5] Partial\r\n* OK [COPYUID 7 4 3] Moved\r\n* 1 EXPUNGE\r\na2 OK\r\n",
    );
    let moved = moving.uid_move(&UidSet::of([4, 5, 9]), b"Trash").unwrap();
    let uids: Vec<_> = moved.into_iter().flat_map(|moved| moved.uids).collect();
    assert_eq!(uids, [(5, 1), (9, 2), (4, 3)]);
}

#[test]
fn a_copy_a_server_made_of_some_deletes_no_others() {
    let mut client = client(
        "UIDPLUS",
        "* NO [MESSAGELIMIT 2 5] Too many messages to copy\r\na1 OK [COPYUID 7 5,9 1:2] Copied 2\r\na2 OK\r\na3 OK\r\n\
         a4 NO [OVERQUOTA] No room\r\n",
    );
    assert!(matches!(client.uid_move(&UidSet::of([4, 5, 9]), b"Trash"), Err(Error::Refused(_))));
    assert_eq!(
        sent(&client),
        "a1 UID COPY 4:5,9 \"Trash\"\r\na2 UID STORE 5,9 +FLAGS.SILENT (\\Deleted)\r\na3 UID EXPUNGE 5,9\r\n\
         a4 UID COPY 4 \"Trash\"\r\n"
    );
}

#[test]
fn a_part_done_that_isnt_said_which_is_refused() {
    for said in ["[MESSAGELIMIT 1000]", "[MESSAGELIMIT 1000 90]", "[MESSAGELIMIT nonsense]"] {
        let mut client = client("", &format!("* SEARCH 9\r\na1 OK {said} Partial\r\n"));
        let found = client.uid_search_in(&UidSet::of([4, 9]), "UNDELETED");
        assert!(matches!(found, Err(Error::Refused(_))), "{said}: {found:?}");
    }
}

#[test]
fn an_answer_cut_short_by_a_rate_limit_isnt_all_there_is() {
    let mut client = client("", "* SEARCH 9\r\n* NO [LIMIT] Rate limit hit.\r\na1 OK UID SEARCH completed\r\n");
    let Err(Error::Refused(why)) = client.uid_search("UNDELETED") else { panic!("refused") };
    assert_eq!((why.code, why.text.as_str()), (Some(Code::Limit), "Rate limit hit."));
}
