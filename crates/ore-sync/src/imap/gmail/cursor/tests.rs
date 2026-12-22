use ore_core::{RemoteMailboxId, SyncCursor};

use super::super::super::names::{Cursor, ModSeqs};
use super::super::places::Folder;
use super::{AccountCursor, FolderRead};

#[test]
fn each_folder_is_written_with_the_name_it_was_read_under_and_read_back() {
    let cursor = AccountCursor {
        labels: ["INBOX", "Travel/Japan 2027"].map(RemoteMailboxId::new).into(),
        folders: vec![
            FolderRead {
                folder: Folder::All,
                mailbox: RemoteMailboxId::new("[Gmail]/Tous les messages"),
                cursor: Cursor {
                    validity: 11,
                    next: 90,
                    modseq: ModSeqs { read: Some(3_900), said: Some(4_000) },
                    oldest: 7,
                    unlisted: vec![3, 4, 5, 9],
                },
            },
            FolderRead {
                folder: Folder::Trash,
                mailbox: RemoteMailboxId::new("[Gmail]/Corbeille"),
                cursor: Cursor { validity: 13, next: 2, modseq: ModSeqs::default(), oldest: 1, unlisted: Vec::new() },
            },
        ],
    };
    let written = cursor.write();
    assert_eq!(
        written.as_str(),
        "gmail-imap2\nlabel INBOX\nlabel Travel/Japan 2027\nall 11 90 3900/4000 7 3:5,9 [Gmail]/Tous les messages\ntrash 13 2 - 1 - [Gmail]/Corbeille"
    );
    assert_eq!(AccountCursor::of(&written), Some(cursor.clone()));
    let read = AccountCursor::of(&written).unwrap();
    assert_eq!(read.get(Folder::All, &RemoteMailboxId::new("[Gmail]/Tous les messages")).map(|c| c.next), Some(90));
    assert_eq!(read.get(Folder::All, &RemoteMailboxId::new("[Gmail]/All Mail")), None, "read under another name");
    assert_eq!(read.get(Folder::Spam, &RemoteMailboxId::new("[Gmail]/Spam")), None);
}

#[test]
fn a_cursor_in_other_words_reads_as_none() {
    for written in ["imap1 11 90 - 1 -", "gmail-imap1\nall 11 90 - 1 -", "gmail-imap1\ninbox 11 90 - 1 - INBOX", ""] {
        assert_eq!(AccountCursor::of(&SyncCursor::new(written)), None, "{written:?}");
    }
    assert_eq!(AccountCursor::of(&SyncCursor::new("gmail-imap2")), Some(AccountCursor::default()));
}

#[test]
fn a_label_not_seen_before_has_everything_read_again_once() {
    let written = SyncCursor::new("gmail-imap1\nall 11 90 4000 7 - [Gmail]/All Mail");
    let mut cursor = AccountCursor::of(&written).expect("one written before labels were kept still reads");
    let read_at = |cursor: &AccountCursor| cursor.folders[0].cursor.modseq.read;
    assert_eq!(read_at(&cursor), Some(4_000));
    let shown = |labels: &[&str]| labels.iter().map(|label| RemoteMailboxId::new(*label)).collect();
    cursor.see_labels(shown(&["INBOX", "Work"]));
    assert_eq!(read_at(&cursor), None);

    cursor.folders[0].cursor.modseq.passed(Some(4_100));
    assert_eq!(read_at(&cursor), Some(4_000), "read, and on from where Gmail was as it was");
    cursor.see_labels(shown(&["INBOX", "Work"]));
    cursor.see_labels(shown(&["INBOX"]));
    assert_eq!(read_at(&cursor), Some(4_000), "one fewer files nothing anew");
    cursor.see_labels(shown(&["INBOX", "Work"]));
    assert_eq!(read_at(&cursor), None, "shown again");
}
