use super::*;

#[test]
fn a_servers_names_read_as_given() {
    let reference = RemoteRef::new("INBOX/7/1042");
    assert_eq!(reference.as_str(), "INBOX/7/1042");
    assert_eq!(reference.to_string(), "INBOX/7/1042");
    assert_eq!(format!("{reference:?}"), r#"RemoteRef("INBOX/7/1042")"#);
    assert_eq!(RemoteMailboxId::new("Label_1"), RemoteMailboxId::new(String::from("Label_1")));
}

#[test]
fn a_remote_mailbox_sits_where_a_mailbox_would() {
    let inbox = RemoteMailbox::new(RemoteMailboxId::new("INBOX"), MailboxRole::Inbox, "INBOX");
    assert!(inbox.path.is_empty(), "a system mailbox sits at the top, by its role");
    let folder = RemoteMailbox::new(RemoteMailboxId::new("Receipts"), MailboxRole::Custom, "Receipts");
    assert_eq!(folder.path, vec!["Receipts".to_owned()]);
    let nested = RemoteMailbox::nested(RemoteMailboxId::new("Work/Plans"), vec!["Work".to_owned(), "Plans".to_owned()]);
    assert_eq!((nested.name.as_str(), nested.role), ("Plans", MailboxRole::Custom));
}

#[test]
fn a_new_change_set_changes_nothing_and_keeps_the_cursor() {
    let changes = ChangeSet::new(SyncScope::Account);
    assert!(!changes.reset && !changes.reached_end && changes.cursor.is_none());
    assert!(changes.upserts.is_empty() && changes.flags.is_empty());
    assert!(changes.placements.is_empty() && changes.vanished.is_empty());
}

#[test]
fn versions_of_a_draft_say_the_same_where_they_were_read_to_or_nothing_changed_between() {
    let version = |mark: &str, says: &str| DraftVersion::new(mark).saying(says);
    assert_eq!(version("1", "a").says_as(&version("2", "a")), Some(true), "flagged between, say");
    assert_eq!(version("1", "a").says_as(&version("2", "b")), Some(false));
    assert_eq!(version("1", "a").says_as(&DraftVersion::new("1")), Some(true));
    assert_eq!(version("1", "a").says_as(&DraftVersion::new("2")), None);
    assert_eq!(DraftVersion::new("1").says_as(&DraftVersion::new("2")), None);
    assert_eq!(version("1", "a").saying("b"), version("1", "b"), "read anew");
}
