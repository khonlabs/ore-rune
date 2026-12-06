use super::*;

#[test]
fn a_name_reads_back_as_it_was_written_whatever_the_mailbox_holds() {
    for mailbox in ["INBOX", "Projects/2026", "Re: notes:7:9", "&AOk-t&AOk-"] {
        let name = Name::new(&RemoteMailboxId::new(mailbox), 1_700_000_000, 42);
        assert_eq!(Name::of(&name.reference()), Some(name.clone()), "{mailbox}");
    }
    assert_eq!(Name::new(&RemoteMailboxId::new("INBOX"), 7, 3).reference().as_str(), "INBOX:7:3");
}

#[test]
fn names_this_session_never_wrote_read_as_none() {
    for written in ["", "7", "INBOX:7", ":7:3", "INBOX:x:3", "INBOX:7:0", "INBOX:7:-3", "filed-1"] {
        assert_eq!(Name::of(&RemoteRef::new(written)), None, "{written:?}");
    }
}

#[test]
fn a_cursor_reads_back_as_it_was_written() {
    let cursors = [
        Cursor { validity: 9, next: 120, modseq: Some(5_000), oldest: 1, unlisted: Vec::new() },
        Cursor { validity: 9, next: 120, modseq: None, oldest: 40, unlisted: vec![40, 41, 42, 50, 99, 100] },
    ];
    for cursor in cursors {
        assert_eq!(Cursor::of(&cursor.write()), Some(cursor.clone()));
    }
    let written = Cursor { validity: 9, next: 120, modseq: None, oldest: 40, unlisted: vec![40, 41, 42, 50] };
    assert_eq!(written.write().as_str(), "imap1 9 120 - 40 40:42,50");
}

#[test]
fn cursors_this_session_never_wrote_read_as_none() {
    for written in [
        "",
        "7",
        "imap0 9 120 - 1 -",
        "imap1 9 120 - 1",
        "imap1 9 120 - 1 - extra",
        "imap1 9 120 x 1 -",
        "imap1 9 120 - 1 5,4",
        "imap1 9 120 - 1 4:2",
        "imap1 9 120 - 1 3,3",
        "imap1 9 120 - 1 1:4294967295",
    ] {
        assert_eq!(Cursor::of(&SyncCursor::new(written)), None, "{written:?}");
    }
}

#[test]
fn new_mail_is_listed_newest_first_and_moves_the_cursor_past_it() {
    let mut cursor = Cursor { validity: 9, next: 100, modseq: None, oldest: 1, unlisted: vec![50] };
    cursor.take_new(&[103, 101, 99], Some(110));
    assert_eq!((cursor.next, &cursor.unlisted[..]), (110, &[50, 101, 103][..]), "99 was found before");
    cursor.take_new(&[112], Some(110));
    assert_eq!(cursor.next, 113, "past what was found, whatever UIDNEXT said");
    assert_eq!(cursor.take_batch(2), [103, 112]);
    assert_eq!(cursor.take_batch(5), [50, 101]);
    assert!(cursor.take_batch(5).is_empty());
}
