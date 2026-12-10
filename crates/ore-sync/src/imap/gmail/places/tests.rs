use ore_core::{MailboxRole, RemoteMailbox, RemoteMailboxId};

use super::{Folder, Places, Said};

fn id(name: &str) -> RemoteMailboxId {
    RemoteMailboxId::new(name)
}

/// Gmail's folders, and the person's label Work.
fn places() -> Places {
    let own = |name: &str, role| RemoteMailbox::new(id(name), role, name);
    Places {
        mailboxes: vec![
            own("INBOX", MailboxRole::Inbox),
            own("[Gmail]/All Mail", MailboxRole::AllMail),
            own("[Gmail]/Drafts", MailboxRole::Drafts),
            own("[Gmail]/Important", MailboxRole::Important),
            own("[Gmail]/Sent Mail", MailboxRole::Sent),
            own("[Gmail]/Spam", MailboxRole::Junk),
            own("[Gmail]/Starred", MailboxRole::Flagged),
            own("[Gmail]/Trash", MailboxRole::Trash),
            RemoteMailbox::nested(id("Work"), vec!["Work".to_owned()]),
        ],
        hidden: std::collections::HashSet::new(),
    }
}

fn labels(labels: &[&str]) -> Vec<Vec<u8>> {
    labels.iter().map(|label| label.as_bytes().to_vec()).collect()
}

#[test]
fn a_message_is_filed_in_each_mailbox_its_labels_name() {
    let places = places();
    let filed = places.filed(Folder::All, &labels(&["\\Inbox", "\\IMPORTANT", "\\Draft", "\\Sent", "Work"]));
    let expected = ["INBOX", "[Gmail]/Important", "[Gmail]/Drafts", "[Gmail]/Sent Mail", "Work"];
    assert_eq!(filed, expected.map(id));
    assert_eq!(places.filed(Folder::All, &labels(&["\\Starred", "\\Muted", "Unlisted"])), [], "none files it");
}

#[test]
fn trash_and_spam_file_what_is_read_from_them() {
    let places = places();
    assert_eq!(places.filed(Folder::Trash, &labels(&["Work", "\\Trash"])), [id("[Gmail]/Trash"), id("Work")]);
    assert_eq!(places.filed(Folder::Spam, &labels(&[])), [id("[Gmail]/Spam")]);
}

#[test]
fn a_change_says_labels_and_folders_as_gmail_takes_them() {
    let places = places();
    assert_eq!(places.said(&id("INBOX")), Some(Said::Label(b"\\Inbox".to_vec())));
    assert_eq!(places.said(&id("[Gmail]/Important")), Some(Said::Label(b"\\Important".to_vec())));
    assert_eq!(places.said(&id("Work")), Some(Said::Label(b"Work".to_vec())));
    assert_eq!(places.said(&id("[Gmail]/Trash")), Some(Said::Folder(Folder::Trash)));
    assert_eq!(places.said(&id("[Gmail]/Spam")), Some(Said::Folder(Folder::Spam)));
    for fixed in ["[Gmail]/Sent Mail", "[Gmail]/Drafts", "[Gmail]/All Mail", "[Gmail]/Starred"] {
        assert_eq!(places.said(&id(fixed)), Some(Said::Fixed), "{fixed}");
    }
    assert_eq!(places.said(&id("Gone")), None);
}

#[test]
fn messages_are_read_from_all_mail_trash_and_spam_in_turn() {
    let places = places();
    let folders: Vec<Folder> = places.folders().into_iter().map(|(folder, _)| folder).collect();
    assert_eq!(folders, Folder::ALL);
    assert_eq!(places.folder(&id("[Gmail]/Trash")), Some(Folder::Trash));
    assert_eq!(places.folder(&id("INBOX")), None);
    assert_eq!(places.searched_label(&id("[Gmail]/Drafts")), Some(b"\\Draft".to_vec()));
    assert_eq!(places.searched_label(&id("[Gmail]/Trash")), None);
}
