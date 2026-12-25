use jiff::Timestamp;

use super::{Code, Condition, Data, Fetch, FetchItem, ListItem, Response, State, Status};
use crate::testing::parse;
use crate::{Error, UidSet};

fn untagged(line: &str) -> Data {
    match parse(line.as_bytes()) {
        Ok(Response::Untagged(data)) => data,
        other => panic!("“{line}” is untagged data, not {other:?}"),
    }
}

fn tagged(line: &str) -> (String, State) {
    match parse(line.as_bytes()) {
        Ok(Response::Tagged { tag, state }) => (tag, state),
        other => panic!("“{line}” is a command’s outcome, not {other:?}"),
    }
}

fn fetched(line: &str) -> Fetch {
    match untagged(line) {
        Data::Fetch(fetch) => fetch,
        other => panic!("“{line}” is a FETCH, not {other:?}"),
    }
}

#[test]
fn a_go_ahead_carries_its_text() {
    assert_eq!(parse(b"+ Ready for literal data\r\n").unwrap(), Response::Continue("Ready for literal data".into()));
    assert_eq!(parse(b"+\r\n").unwrap(), Response::Continue(String::new()));
    assert_eq!(parse(b"+ \r\n").unwrap(), Response::Continue(String::new()));
}

#[test]
fn outcomes_carry_their_tag_condition_code_and_text() {
    let (tag, state) = tagged("a7 OK [READ-WRITE] SELECT completed\r\n");
    assert_eq!(tag, "a7");
    assert_eq!(
        state,
        State {
            condition: Condition::Ok,
            code: Some(Code::Other("READ-WRITE".into())),
            text: "SELECT completed".into()
        }
    );
    let (_, state) = tagged("a8 no [AUTHENTICATIONFAILED] Invalid credentials (Failure)\r\n");
    assert_eq!(state.condition, Condition::No);
    assert_eq!(state.code, Some(Code::SignInRefused));
    assert_eq!(state.text, "Invalid credentials (Failure)");
    let (_, state) = tagged("a9 BAD\r\n");
    assert_eq!(state, State { condition: Condition::Bad, code: None, text: String::new() });
}

#[test]
fn an_outcome_is_ok_no_or_bad() {
    assert!(matches!(parse(b"a1 BYE now\r\n"), Err(Error::Garbled(_))));
    assert!(matches!(parse(b"a1 MAYBE\r\n"), Err(Error::Garbled(_))));
}

#[test]
fn untagged_states_include_bye_and_preauth() {
    assert_eq!(
        untagged("* BYE Autologout; idle for too long\r\n"),
        Data::State(State { condition: Condition::Bye, code: None, text: "Autologout; idle for too long".into() })
    );
    assert!(matches!(untagged("* PREAUTH ready\r\n"), Data::State(State { condition: Condition::Preauth, .. })));
}

#[test]
fn codes_say_what_ore_reads_of_them() {
    let code = |line: &str| match untagged(line) {
        Data::State(state) => state.code,
        other => panic!("“{line}” is a state, not {other:?}"),
    };
    assert_eq!(code("* OK [UIDVALIDITY 3857529045] UIDs valid\r\n"), Some(Code::UidValidity(3_857_529_045)));
    assert_eq!(code("* OK [UIDNEXT 4392] Predicted next UID\r\n"), Some(Code::UidNext(4392)));
    assert_eq!(code("* OK [HIGHESTMODSEQ 715194045007]\r\n"), Some(Code::HighestModSeq(715_194_045_007)));
    assert_eq!(code("* OK [NOMODSEQ] Sorry\r\n"), Some(Code::NoModSeq));
    assert_eq!(
        code("* OK [PERMANENTFLAGS (\\Deleted \\Seen \\*)] Limited\r\n"),
        Some(Code::PermanentFlags(vec!["\\Deleted".into(), "\\Seen".into(), "\\*".into()]))
    );
    assert_eq!(
        code("* OK [CAPABILITY IMAP4rev1 LITERAL+ AUTH=PLAIN] hi\r\n"),
        Some(Code::Capability(vec!["IMAP4rev1".into(), "LITERAL+".into(), "AUTH=PLAIN".into()]))
    );
    assert_eq!(code("* NO [UNAVAILABLE] Try later\r\n"), Some(Code::Unavailable));
    assert_eq!(code("* NO [INUSE] Mailbox busy\r\n"), Some(Code::Unavailable));
    assert_eq!(code("* NO [LIMIT] UID FETCH Rate limit hit.\r\n"), Some(Code::Limit));
    assert_eq!(code("* NO [TRYCREATE] No such mailbox\r\n"), Some(Code::NonExistent));
    assert_eq!(code("* NO [OVERQUOTA] Full\r\n"), Some(Code::OverQuota));
    assert_eq!(code("* NO [EXPIRED] Password expired\r\n"), Some(Code::SignInRefused));
    assert_eq!(code("* OK [ALERT] Maintenance tonight\r\n"), Some(Code::Alert));
}

#[test]
fn codes_ore_doesnt_read_are_named_and_passed_over() {
    let Data::State(state) = untagged("* NO [BADCHARSET (UTF-8 US-ASCII)] Unknown charset\r\n") else {
        panic!("a state")
    };
    assert_eq!(state.code, Some(Code::BadCharset));
    assert_eq!(state.text, "Unknown charset");
    let Data::State(state) = untagged("* OK [REFERRAL imap://other/] go there\r\n") else { panic!("a state") };
    assert_eq!(state.code, Some(Code::Other("REFERRAL".into())));
}

#[test]
fn uidplus_codes_say_where_mail_was_filed() {
    let (_, state) = tagged("a3 OK [APPENDUID 38505 3955] APPEND completed\r\n");
    assert_eq!(state.code, Some(Code::AppendUid { validity: 38505, uid: 3955 }));
    let (_, state) = tagged("a4 OK [COPYUID 38505 304,319:320 3956:3958] Done\r\n");
    assert_eq!(
        state.code,
        Some(Code::CopyUid { validity: 38505, from: UidSet::of([304, 319, 320]), to: UidSet::of(3956..=3958) })
    );
}

#[test]
fn a_bare_ok_has_no_text() {
    assert_eq!(untagged("* OK\r\n"), Data::State(State { condition: Condition::Ok, code: None, text: String::new() }));
}

#[test]
fn capabilities_and_enabled_extensions_are_listed() {
    assert_eq!(
        untagged("* CAPABILITY IMAP4rev1 STARTTLS AUTH=PLAIN\r\n"),
        Data::Capability(vec!["IMAP4rev1".into(), "STARTTLS".into(), "AUTH=PLAIN".into()])
    );
    assert_eq!(untagged("* ENABLED CONDSTORE\r\n"), Data::Enabled(vec!["CONDSTORE".into()]));
}

#[test]
fn list_keeps_the_name_as_the_server_wrote_it() {
    assert_eq!(
        untagged("* LIST (\\HasNoChildren \\Sent) \"/\" \"Sent Messages\"\r\n"),
        Data::List(ListItem {
            attributes: vec!["\\HasNoChildren".into(), "\\Sent".into()],
            delimiter: Some('/'),
            name: b"Sent Messages".to_vec(),
        })
    );
    let Data::List(item) = untagged("* LIST () NIL Entw&APw-rfe\r\n") else { panic!("a list") };
    assert_eq!((item.delimiter, item.name), (None, b"Entw&APw-rfe".to_vec()));
    let Data::List(item) = untagged("* LIST (\\HasChildren) \".\" {7}\r\nA \"b\"\\c\r\n") else { panic!("a list") };
    assert_eq!((item.delimiter, item.name), (Some('.'), b"A \"b\"\\c".to_vec()));
    let Data::List(item) = untagged("* LIST (\\Noselect) \"/\" [Gmail]\r\n") else { panic!("a list") };
    assert_eq!(item.name, b"[Gmail]");
}

#[test]
fn list_extended_data_is_passed_over() {
    let Data::List(item) = untagged("* LIST () \"/\" Foo (\"CHILDINFO\" (\"SUBSCRIBED\"))\r\n") else {
        panic!("a list")
    };
    assert_eq!(item.name, b"Foo");
}

#[test]
fn counts_and_flags_are_read() {
    assert_eq!(untagged("* 172 EXISTS\r\n"), Data::Exists(172));
    assert_eq!(untagged("* 44 EXPUNGE\r\n"), Data::Expunge(44));
    assert_eq!(untagged("* 1 RECENT\r\n"), Data::Other("RECENT".into()));
    assert_eq!(
        untagged("* FLAGS (\\Answered \\Flagged $Forwarded)\r\n"),
        Data::Flags(vec!["\\Answered".into(), "\\Flagged".into(), "$Forwarded".into()])
    );
}

#[test]
fn searches_give_their_numbers_and_modseq() {
    assert_eq!(untagged("* SEARCH 2 84 882\r\n"), Data::Search { numbers: vec![2, 84, 882], modseq: None });
    assert_eq!(untagged("* SEARCH\r\n"), Data::Search { numbers: vec![], modseq: None });
    assert_eq!(untagged("* SEARCH \r\n"), Data::Search { numbers: vec![], modseq: None });
    assert_eq!(
        untagged("* SEARCH 2 5 6 7 11 12 18 19 20 23 (MODSEQ 917162500)\r\n"),
        Data::Search { numbers: vec![2, 5, 6, 7, 11, 12, 18, 19, 20, 23], modseq: Some(917_162_500) }
    );
}

#[test]
fn a_status_says_how_a_mailbox_stands() {
    assert_eq!(
        untagged(
            "* STATUS \"Sent Messages\" (MESSAGES 231 UIDNEXT 44292 UIDVALIDITY 7 UNSEEN 2 HIGHESTMODSEQ 90 SIZE 12)\r\n"
        ),
        Data::Status(Status {
            name: b"Sent Messages".to_vec(),
            messages: Some(231),
            unseen: Some(2),
            uid_next: Some(44292),
            uid_validity: Some(7),
            highest_modseq: Some(90),
            append_limit: None,
        })
    );
    let said_little = Status { name: b"Junk".to_vec(), messages: Some(0), ..Status::default() };
    assert_eq!(untagged("* STATUS Junk (MESSAGES 0) \r\n"), Data::Status(said_little));
    let said_nothing = Status { name: b"Archive".to_vec(), ..Status::default() };
    assert_eq!(untagged("* STATUS Archive ()\r\n"), Data::Status(said_nothing));
}

#[test]
fn a_status_says_how_large_a_message_the_mailbox_takes() {
    let limit = |line: &str| match untagged(line) {
        Data::Status(status) => (String::from_utf8(status.name).unwrap(), status.append_limit),
        other => panic!("“{line}” is a status, not {other:?}"),
    };
    assert_eq!(limit("* STATUS INBOX (APPENDLIMIT 257890)\r\n"), ("INBOX".to_owned(), Some(257_890)));
    assert_eq!(limit("* STATUS \"Sent Mail\" (MESSAGES 2 appendlimit NIL) \r\n"), ("Sent Mail".to_owned(), None));
    assert_eq!(limit("* STATUS {4}\r\nSent (X-NEW (1 \"a\") APPENDLIMIT 0)\r\n"), ("Sent".to_owned(), Some(0)));
}

#[test]
fn data_ore_doesnt_read_is_named() {
    assert_eq!(untagged("* LSUB () \"/\" INBOX\r\n"), Data::Other("LSUB".into()));
}

#[test]
fn fetch_items_are_read() {
    let fetch = fetched(
        "* 12 FETCH (UID 4827 FLAGS (\\Seen) INTERNALDATE \"17-Jul-1996 02:44:25 -0700\" \
         RFC822.SIZE 4286 MODSEQ (12121231000))\r\n",
    );
    assert_eq!(fetch.number, 12);
    assert_eq!(fetch.uid(), Some(4827));
    assert_eq!(fetch.flags(), Some(&["\\Seen".to_owned()][..]));
    assert_eq!(fetch.internal_date(), Some("1996-07-17T09:44:25Z".parse::<Timestamp>().unwrap()));
    assert_eq!(fetch.size(), Some(4286));
    assert_eq!(fetch.modseq(), Some(12_121_231_000));
}

#[test]
fn a_day_padded_with_a_space_is_read() {
    let fetch = fetched("* 1 FETCH (INTERNALDATE \" 7-Feb-2026 10:00:00 +0700\")\r\n");
    assert_eq!(fetch.internal_date(), Some("2026-02-07T03:00:00Z".parse::<Timestamp>().unwrap()));
}

#[test]
fn bodies_are_kept_by_their_section() {
    let fetch = fetched("* 3 FETCH (UID 9 BODY[HEADER] {15}\r\nSubject: Hi\r\n\r\n BODY[]<0> NIL)\r\n");
    assert_eq!(fetch.body("header"), Some(&b"Subject: Hi\r\n\r\n"[..]));
    assert_eq!(fetch.body(""), None, "NIL is no body");
    assert_eq!(
        fetch.items[1],
        FetchItem::Body { section: "HEADER".into(), data: Some(b"Subject: Hi\r\n\r\n".to_vec()) }
    );
}

#[test]
fn fetch_items_ore_didnt_ask_for_are_passed_over() {
    let fetch = fetched(
        "* 5 FETCH (ENVELOPE (\"date\" \"subj\" ((NIL NIL \"a\" \"b.c\")) NIL NIL NIL NIL NIL NIL NIL) \
         BODYSTRUCTURE (\"TEXT\" \"PLAIN\" (\"CHARSET\" \"utf-8\") NIL NIL \"7BIT\" 3 1) X-GM-WHATEVER 12 UID 2)\r\n",
    );
    assert_eq!(fetch.uid(), Some(2));
    assert_eq!(fetch.items[0], FetchItem::Other("ENVELOPE".into()));
    assert!(fetch.structure().is_some(), "the structure is read");
    assert_eq!(fetch.items[2], FetchItem::Other("X-GM-WHATEVER".into()));
}

#[test]
fn a_structure_ore_cant_read_ends_what_is_read_of_its_message_alone() {
    let fetch = fetched(
        "* 5 FETCH (UID 2 FLAGS () BODYSTRUCTURE (\"TEXT\" \"PLAIN\" (\"NAME\") NIL NIL \"7BIT\" 3 1) \
         BODY[HEADER] {15}\r\nSubject: Hi\r\n\r\n)\r\n",
    );
    assert!(fetch.is_cut_short());
    assert_eq!((fetch.uid(), fetch.flags()), (Some(2), Some(&[][..])), "what came before it is kept");
    assert_eq!((fetch.structure(), fetch.body("HEADER")), (None, None));
    assert!(!fetched("* 5 FETCH (UID 2)\r\n").is_cut_short());
}

#[test]
fn gmails_labels_and_ids_are_read() {
    let fetch = fetched(
        "* 7 FETCH (X-GM-THRID 1278455344230334865 X-GM-MSGID 1278455344230334866 \
         X-GM-LABELS (\\Inbox \"\\\\Important\" Work \"Muy Importante\" {9}\r\nTrip/2026) UID 31)\r\n",
    );
    assert_eq!(fetch.uid(), Some(31));
    assert_eq!(fetch.gmail_thread(), Some(1_278_455_344_230_334_865));
    assert_eq!(fetch.gmail_message(), Some(1_278_455_344_230_334_866));
    let labels: Vec<&[u8]> = fetch.gmail_labels().unwrap().iter().map(Vec::as_slice).collect();
    assert_eq!(labels, [&b"\\Inbox"[..], b"\\Important", b"Work", b"Muy Importante", b"Trip/2026"]);
}

#[test]
fn a_message_with_no_labels_has_an_empty_list() {
    let fetch = fetched("* 2 FETCH (UID 4 X-GM-LABELS ())\r\n");
    assert_eq!(fetch.gmail_labels(), Some(&[][..]));
    assert_eq!(fetched("* 2 FETCH (UID 4)\r\n").gmail_labels(), None, "none were sent");
}

#[test]
fn a_response_with_more_after_it_is_garbled() {
    assert!(matches!(parse(b"* 3 EXISTS extra\r\n"), Err(Error::Garbled(_))));
    assert!(matches!(parse(b"* 1 FETCH (UID 1) junk\r\n"), Err(Error::Garbled(_))));
}

#[test]
fn a_date_ore_cant_read_costs_the_date_alone() {
    let fetch = fetched("* 1 FETCH (UID 4 INTERNALDATE \"yesterday\" FLAGS (\\Seen))\r\n");
    assert_eq!((fetch.uid(), fetch.internal_date()), (Some(4), None));
    assert_eq!(fetch.flags(), Some(&["\\Seen".to_owned()][..]), "what follows it is read");
    assert!(!fetch.is_cut_short());
}

#[test]
fn what_a_server_cant_say_of_a_message_costs_that_alone() {
    let fetch = fetched(
        "* 1 FETCH (INTERNALDATE NIL RFC822.SIZE NIL MODSEQ 7 FLAGS (\\Seen) UID 4 BODY[HEADER] {15}\r\nSubject: Hi\r\n\r\n)\r\n",
    );
    assert_eq!((fetch.uid(), fetch.internal_date(), fetch.size(), fetch.modseq()), (Some(4), None, None, None));
    assert_eq!(fetch.flags(), Some(&["\\Seen".to_owned()][..]), "what follows it is read");
    assert_eq!(fetch.body("HEADER"), Some(&b"Subject: Hi\r\n\r\n"[..]));
    assert!(!fetch.is_cut_short());
    let fetch = fetched("* 1 FETCH (UID 4 RFC822.SIZE many FLAGS NIL)\r\n");
    assert_eq!((fetch.uid(), fetch.size(), fetch.flags(), fetch.is_cut_short()), (Some(4), None, None, false));
}

#[test]
fn an_item_whose_end_ore_cant_tell_costs_its_message_alone() {
    let fetch = fetched("* 1 FETCH (UID 4 RFC822.SIZE \"many FLAGS (\\Seen))\r\n");
    assert_eq!((fetch.uid(), fetch.size()), (Some(4), None));
    assert!(fetch.is_cut_short());
}

#[test]
fn flags_are_read_whatever_they_are_made_of() {
    let fetch = fetched("* 1 FETCH (UID 4 FLAGS (\\Seen [x] {y} caf\u{e9} \"z\" $Junk))\r\n");
    assert_eq!(fetch.flags().unwrap(), ["\\Seen", "[x]", "{y}", "caf\u{e9}", "\"z\"", "$Junk"]);
}

#[test]
fn where_a_piece_of_a_body_starts_may_come_with_how_long_it_was_asked() {
    let fetch = fetched("* 3 FETCH (UID 9 BODY[1]<0.4096> \"Hi\")\r\n");
    assert_eq!(fetch.body("1"), Some(&b"Hi"[..]));
    assert!(!fetch.is_cut_short());
}

/// iCloud says so of mail deleted elsewhere, though Ore never enables QRESYNC.
#[test]
fn mail_gone_may_be_said_by_uid() {
    assert_eq!(untagged("* VANISHED 304,319:320\r\n"), Data::Vanished(UidSet::of([304, 319, 320])));
    assert_eq!(untagged("* VANISHED (EARLIER) 41\r\n"), Data::Vanished(UidSet::of([41])));
}

#[test]
fn a_search_may_be_answered_as_imap4rev2_does() {
    let found = |numbers: &[u32], modseq| Data::Search { numbers: numbers.to_vec(), modseq };
    assert_eq!(untagged("* ESEARCH (TAG \"a4\") UID ALL 4,17:19\r\n"), found(&[4, 17, 18, 19], None));
    assert_eq!(untagged("* ESEARCH (TAG \"a4\") UID\r\n"), found(&[], None), "nothing was found");
    let said_more = "* ESEARCH (TAG \"a4\") UID MIN 4 COUNT 2 ALL 4:5 MODSEQ 90 X-NEW (1 2)\r\n";
    assert_eq!(untagged(said_more), found(&[4, 5], Some(90)));
    // No mailbox holds as many, and naming each would take all of the memory there is.
    assert!(matches!(parse(b"* ESEARCH (TAG \"a4\") UID ALL 1:4294967295\r\n"), Err(Error::Garbled(_))));
}

#[test]
fn data_ore_can_do_without_is_passed_over_where_it_cant_be_read() {
    assert_eq!(untagged("* FLAGS NIL\r\n"), Data::Other("FLAGS".into()));
    assert_eq!(untagged("* STATUS Old Mail (MESSAGES 2)\r\n"), Data::Other("STATUS".into()));
    assert_eq!(untagged("* STATUS Junk (MESSAGES many)\r\n"), Data::Other("STATUS".into()));
    assert_eq!(untagged("* VANISHED *\r\n"), Data::Other("VANISHED".into()));
    // What a search finds is another matter: read as none, all mail would be gone.
    assert!(matches!(parse(b"* SEARCH 4 many\r\n"), Err(Error::Garbled(_))));
}

#[test]
fn a_name_a_server_didnt_quote_is_read_to_the_lines_end() {
    let name = |line: &[u8]| match parse(line) {
        Ok(Response::Untagged(Data::List(item))) => item.name,
        other => panic!("a mailbox, not {other:?}"),
    };
    assert_eq!(name(b"* LIST (\\HasNoChildren) \"/\" Old\tmail\r\n"), b"Old\tmail");
    assert_eq!(name(b"* LIST (\\HasNoChildren) \"/\" Sent Items\r\n"), b"Sent Items");
    assert_eq!(name(b"* LIST () \"/\" \xE3\xBA\r\n"), b"\xE3\xBA", "in whatever charset it was written");
    assert_eq!(name(b"* LIST () \"/\" \"The \\\"big\\\" one\"\r\n"), b"The \"big\" one");
    assert!(matches!(parse(b"* LIST () \"/\" \"open\r\n"), Err(Error::Garbled(_))));
}

#[test]
fn attributes_run_together_are_told_apart() {
    let Data::List(item) = untagged("* LIST (\\Sent\\HasNoChildren) \"\" INBOX.Sent\r\n") else { panic!("a list") };
    assert_eq!(item.attributes, ["\\Sent", "\\HasNoChildren"]);
    assert_eq!(item.delimiter, None);
}

#[test]
fn what_pads_a_response_is_passed_over() {
    assert_eq!(untagged("\0\0* 3 EXISTS\r\n"), Data::Exists(3));
}

#[test]
fn spaces_a_list_shouldnt_have_are_passed_over() {
    let fetch = fetched("* 1 FETCH ( UID 4  FLAGS ( \\Seen  $Forwarded ) RFC822.SIZE 12 )\r\n");
    assert_eq!((fetch.uid(), fetch.size()), (Some(4), Some(12)));
    assert_eq!(fetch.flags(), Some(&["\\Seen".to_owned(), "$Forwarded".to_owned()][..]));
}

#[test]
fn spaces_a_line_shouldnt_have_are_passed_over() {
    let numbers = |numbers: &[u32], modseq| Data::Search { numbers: numbers.to_vec(), modseq };
    assert_eq!(untagged("* SEARCH  4  9 \r\n"), numbers(&[4, 9], None));
    assert_eq!(untagged("* SEARCH 4  (MODSEQ  12) \r\n"), numbers(&[4], Some(12)));
    assert_eq!(untagged("* 3 EXISTS \r\n"), Data::Exists(3));
    assert_eq!(
        untagged("* CAPABILITY  IMAP4rev1  IDLE \r\n"),
        Data::Capability(vec!["IMAP4rev1".into(), "IDLE".into()])
    );
    let Data::List(mailbox) = untagged("* LIST () \"/\" INBOX \r\n") else { panic!("a mailbox") };
    assert_eq!(mailbox.name, b"INBOX");
}

#[test]
fn a_mailbox_that_keeps_no_mod_sequences_says_none() {
    // RFC 7162 §3.1.7: such a mailbox stands at 0.
    let Data::Status(status) = untagged("* STATUS Old (MESSAGES 2 HIGHESTMODSEQ 0)\r\n") else { panic!("a status") };
    assert_eq!((status.messages, status.highest_modseq), (Some(2), None));
}

#[test]
fn a_code_ore_cant_follow_goes_by_its_name_and_costs_nothing_else() {
    let state = |line: &str| tagged(line).1;
    let known = state("a1 OK [COPYUID 7 * 9:*] Moved\r\n");
    assert_eq!((known.condition, known.code), (Condition::Ok, Some(Code::Other("COPYUID".into()))));
    let carrying = state("a1 NO [BADCHARSET (\"a]b\" {)] No\r\n");
    assert_eq!((carrying.code, carrying.text), (Some(Code::BadCharset), "No".to_owned()));
    let unopened = state("a1 NO [] Not now\r\n");
    assert_eq!((unopened.code, unopened.text), (None, "[] Not now".to_owned()), "no code is text");
}
