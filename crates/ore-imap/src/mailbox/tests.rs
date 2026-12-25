use super::Selected;
use crate::Error;
use crate::response::{Data, ListItem, Status};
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
fn list_asks_for_special_uses_where_it_must() {
    let mut client = client("LIST-EXTENDED SPECIAL-USE", "a1 OK\r\n");
    client.list().unwrap();
    assert_eq!(sent(&client), "a1 LIST \"\" \"*\" RETURN (SPECIAL-USE)\r\n");
    let mut client = crate::testing::client("SPECIAL-USE", "a1 OK\r\n");
    client.list().unwrap();
    assert_eq!(sent(&client), "a1 LIST \"\" \"*\"\r\n", "special uses come unasked without LIST-EXTENDED");
}

#[test]
fn a_server_that_offers_what_it_does_not_understand_is_asked_plainly() {
    let mut client = client(
        "LIST-EXTENDED SPECIAL-USE CONDSTORE",
        "a1 BAD Unknown argument\r\n\
         * LIST () \"/\" INBOX\r\n\
         a2 OK\r\n\
         a3 BAD Unknown argument\r\n\
         * 2 EXISTS\r\n\
         * OK [UIDVALIDITY 1] ok\r\n\
         a4 OK\r\n",
    );
    assert_eq!(client.list().unwrap().len(), 1);
    assert_eq!(client.select(b"INBOX").unwrap().exists, 2);
    assert_eq!(
        sent(&client),
        "a1 LIST \"\" \"*\" RETURN (SPECIAL-USE)\r\n\
         a2 LIST \"\" \"*\"\r\n\
         a3 SELECT \"INBOX\" (CONDSTORE)\r\n\
         a4 SELECT \"INBOX\"\r\n"
    );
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
            kept_flags: None,
        }
    );
}

#[test]
fn a_mailbox_says_which_flags_it_keeps() {
    let keeping = |flags: &str| {
        let script = format!("* OK [UIDVALIDITY 1] ok\r\n* OK [PERMANENTFLAGS ({flags})] ok\r\na1 OK done\r\n");
        client("", &script).select(b"INBOX").unwrap()
    };
    let some = keeping("\\Seen \\Flagged");
    assert!(some.keeps("\\seen") && !some.keeps("$Forwarded"));
    let new_ones = keeping("\\Seen \\*");
    assert!(new_ones.keeps("$Forwarded") && !new_ones.keeps("\\Deleted"), "`\\*` is of keywords");
    assert!(keeping("\\*").keeps("\\Deleted"), "one that names none of its system flags leaves them unsaid");
    assert!(!keeping("").keeps("\\Seen"), "a mailbox to be read alone");
    let unsaid = client("", "* OK [UIDVALIDITY 1] ok\r\na1 OK done\r\n").select(b"INBOX").unwrap();
    assert!(unsaid.keeps("$Forwarded"), "RFC 3501 has one that doesn't say keep them all");
}

#[test]
fn select_on_a_server_without_mod_sequences() {
    let mut client =
        client("", "* 0 EXISTS\r\n* OK [UIDVALIDITY 1] ok\r\n* OK [UIDNEXT 0] ok\r\na1 OK [READ-ONLY] done\r\n");
    let selected = client.select("Entwürfe".as_bytes()).unwrap();
    assert!(sent(&client).starts_with("a1 SELECT {9}\r\n"), "a name in UTF-8 goes as a literal");
    assert_eq!(
        selected,
        Selected { exists: 0, uid_validity: 1, uid_next: None, highest_modseq: None, kept_flags: None },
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
        Selected { exists: 3, uid_validity: 7, uid_next: None, highest_modseq: Some(90), kept_flags: None }
    );
}

#[test]
fn how_a_mailbox_stands_is_asked_without_choosing_it() {
    let mut client = client("", "* STATUS \"Trash\" (MESSAGES 3 UIDNEXT 9)\r\na1 OK STATUS completed\r\na2 OK\r\n");
    let status = client.status(b"Trash").unwrap();
    assert_eq!(sent(&client), "a1 STATUS \"Trash\" (MESSAGES UNSEEN UIDNEXT UIDVALIDITY)\r\n");
    assert_eq!((status.messages, status.uid_next, status.highest_modseq), (Some(3), Some(9), None));
    assert!(matches!(client.status(b"Trash"), Err(Error::Garbled(_))), "left unsaid");
}

#[test]
fn how_mailboxes_stand_is_asked_in_one_command_where_the_server_answers_so() {
    let mut client = client(
        "LIST-STATUS CONDSTORE",
        "* LIST () \"/\" INBOX\r\n* STATUS INBOX (MESSAGES 3 UNSEEN 1 UIDNEXT 9 UIDVALIDITY 7 HIGHESTMODSEQ 90)\r\n\
         * LIST (\\Noselect) \"/\" Work\r\n* 4 EXISTS\r\na1 OK\r\n",
    );
    let statuses = client.statuses(&[b"INBOX"]).unwrap();
    let inbox = Status {
        name: b"INBOX".to_vec(),
        messages: Some(3),
        unseen: Some(1),
        uid_next: Some(9),
        uid_validity: Some(7),
        highest_modseq: Some(90),
        append_limit: None,
    };
    assert_eq!(statuses.of, [inbox]);
    assert!(statuses.meanwhile.contains(&Data::Exists(4)), "what it says of the mailbox chosen isn't lost");
    assert_eq!(
        sent(&client),
        "a1 LIST \"\" \"*\" RETURN (STATUS (MESSAGES UNSEEN UIDNEXT UIDVALIDITY HIGHESTMODSEQ))\r\n"
    );
}

#[test]
fn how_mailboxes_stand_is_asked_of_each_elsewhere() {
    let mut client = client(
        "",
        "* STATUS Junk (MESSAGES 4 UNSEEN 4 UIDNEXT 5 UIDVALIDITY 1)\r\na1 OK\r\na2 NO It’s broken\r\n\
         * STATUS Sent (MESSAGES 0)\r\na3 OK\r\n* STATUS INBOX (MESSAGES 2)\r\na4 OK\r\n",
    );
    let statuses = client.statuses(&[b"Junk", b"Broken", b"Sent", b"Inbox"]).unwrap();
    let said: Vec<(&[u8], Option<u32>)> =
        statuses.of.iter().map(|status| (status.name.as_slice(), status.messages)).collect();
    let known = [(&b"Junk"[..], Some(4)), (&b"Sent"[..], Some(0)), (&b"Inbox"[..], Some(2))];
    assert_eq!(said, known, "each by the name it was asked by, and one it won't say of is left out");
    assert!(sent(&client).starts_with("a1 STATUS \"Junk\" (MESSAGES UNSEEN UIDNEXT UIDVALIDITY)\r\na2 STATUS"));
}

#[test]
fn where_the_accounts_own_mailboxes_start_is_asked_where_the_server_says() {
    let client_of = |capabilities: &str, said: &str| {
        let mut client = client(capabilities, said);
        client.prefix().unwrap()
    };
    let courier = "* NAMESPACE ((\"INBOX.\" \".\")) NIL ((\"#shared.\" \".\"))\r\na1 OK\r\n";
    assert_eq!(client_of("NAMESPACE", courier), b"INBOX.");
    assert_eq!(client_of("NAMESPACE", "* NAMESPACE ((\"\" \"/\")) NIL NIL\r\na1 OK\r\n"), b"");
    assert_eq!(client_of("NAMESPACE", "* NAMESPACE NIL NIL NIL\r\na1 OK\r\n"), b"");
    assert_eq!(client_of("NAMESPACE", "a1 NO Not now\r\n"), b"");
    assert_eq!(client_of("", ""), b"", "nothing is asked of a server that doesn't say");
}

#[test]
fn a_mailbox_made_is_subscribed_to_where_the_server_will() {
    let mut client = client("", "a1 OK\r\na2 NO No subscriptions here\r\n");
    client.create(b"Archive").unwrap();
    assert_eq!(sent(&client), "a1 CREATE \"Archive\"\r\na2 SUBSCRIBE \"Archive\"\r\n");
}
