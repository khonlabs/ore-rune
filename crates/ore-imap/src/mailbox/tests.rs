use super::Selected;
use crate::Error;
use crate::response::ListItem;
use crate::testing::{client, sent};

#[test]
fn list_names_every_mailbox() {
    let mut client = client(
        "",
        "* LIST (\\HasNoChildren) \"/\" INBOX\r\n\
         * LIST (\\HasNoChildren \\Sent) \"/\" \"Sent Messages\"\r\n\
         a1 OK LIST completed\r\n",
    );
    let listed = client.list().unwrap();
    assert_eq!(sent(&client), "a1 LIST \"\" \"*\"\r\n");
    assert_eq!(
        listed,
        [
            ListItem { attributes: vec!["\\HasNoChildren".into()], delimiter: Some('/'), name: b"INBOX".to_vec() },
            ListItem {
                attributes: vec!["\\HasNoChildren".into(), "\\Sent".into()],
                delimiter: Some('/'),
                name: b"Sent Messages".to_vec(),
            },
        ]
    );
}

#[test]
fn list_matching_names_the_mailboxes_a_pattern_matches() {
    let mut client = client("", "* LIST (\\HasChildren) \".\" Inbox\r\na1 OK LIST completed\r\n");
    let listed = client.list_matching(b"INBOX").unwrap();
    assert_eq!(sent(&client), "a1 LIST \"\" \"INBOX\"\r\n");
    assert_eq!(
        listed.iter().map(|item| item.name.as_slice()).collect::<Vec<_>>(),
        [b"Inbox"],
        "as the server spells it"
    );
}

#[test]
fn list_asks_for_special_uses_where_it_must() {
    let mut client = client("LIST-EXTENDED SPECIAL-USE", "a1 OK\r\n");
    client.list().unwrap();
    assert_eq!(sent(&client), "a1 LIST \"\" \"*\" RETURN (SPECIAL-USE)\r\n");
    let mut client = crate::testing::client("SPECIAL-USE", "a1 OK\r\n");
    client.list().unwrap();
    assert_eq!(sent(&client), "a1 LIST \"\" \"*\"\r\n", "special uses come unasked without LIST-EXTENDED");
}

#[test]
fn select_says_what_the_mailbox_holds() {
    let mut client = client(
        "CONDSTORE",
        "* 172 EXISTS\r\n\
         * 1 RECENT\r\n\
         * OK [UIDVALIDITY 3857529045] UIDs valid\r\n\
         * OK [UIDNEXT 4392] Predicted next UID\r\n\
         * FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft)\r\n\
         * OK [HIGHESTMODSEQ 715194045007]\r\n\
         a1 OK [READ-WRITE] SELECT completed\r\n",
    );
    let selected = client.select(b"INBOX").unwrap();
    assert_eq!(sent(&client), "a1 SELECT \"INBOX\" (CONDSTORE)\r\n");
    assert_eq!(
        selected,
        Selected {
            exists: 172,
            uid_validity: 3_857_529_045,
            uid_next: Some(4392),
            highest_modseq: Some(715_194_045_007),
            read_only: false,
        }
    );
}

#[test]
fn select_on_a_server_without_mod_sequences() {
    let mut client =
        client("", "* 0 EXISTS\r\n* OK [UIDVALIDITY 1] ok\r\n* OK [UIDNEXT 0] ok\r\na1 OK [READ-ONLY] done\r\n");
    let selected = client.select("Entwürfe".as_bytes()).unwrap();
    assert!(sent(&client).starts_with("a1 SELECT {9}\r\n"), "a name in UTF-8 goes as a literal");
    assert_eq!(
        selected,
        Selected { exists: 0, uid_validity: 1, uid_next: None, highest_modseq: None, read_only: true },
        "a UIDNEXT of 0 says nothing"
    );
}

#[test]
fn a_mailbox_without_mod_sequences_says_so() {
    let mut client = client("CONDSTORE", "* OK [UIDVALIDITY 9] ok\r\n* OK [NOMODSEQ] none\r\na1 OK done\r\n");
    assert_eq!(client.select(b"Archive").unwrap().highest_modseq, None);
}

#[test]
fn a_mailbox_whose_uids_are_good_for_nothing_is_garbled() {
    let mut client = client("", "* 3 EXISTS\r\na1 OK done\r\n");
    assert!(matches!(client.select(b"INBOX"), Err(Error::Garbled(_))));
}

#[test]
fn a_mailbox_the_server_hasnt_is_refused() {
    let mut client = client("", "a1 NO [NONEXISTENT] Unknown Mailbox\r\n");
    assert!(matches!(client.select(b"Gone"), Err(Error::Refused(_))));
}

#[test]
fn examine_chooses_a_mailbox_to_look_at_alone() {
    let mut client = client(
        "CONDSTORE",
        "* 3 EXISTS\r\n* OK [UIDVALIDITY 7] ok\r\n* OK [HIGHESTMODSEQ 90] ok\r\na1 OK [READ-ONLY] EXAMINE completed\r\n",
    );
    let examined = client.examine(b"INBOX").unwrap();
    assert_eq!(sent(&client), "a1 EXAMINE \"INBOX\" (CONDSTORE)\r\n");
    assert_eq!(
        examined,
        Selected { exists: 3, uid_validity: 7, uid_next: None, highest_modseq: Some(90), read_only: true }
    );
}
