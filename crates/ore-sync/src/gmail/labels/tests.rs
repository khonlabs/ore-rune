use super::*;

fn label(id: &str, name: &str, kind: &str) -> Label {
    Label { id: id.to_owned(), name: name.to_owned(), kind: kind.to_owned() }
}

/// What Gmail lists for an account with two labels of the person's, one under the other.
fn listed() -> Vec<Label> {
    vec![
        label("CHAT", "CHAT", "system"),
        label("SENT", "SENT", "system"),
        label("INBOX", "INBOX", "system"),
        label("IMPORTANT", "IMPORTANT", "system"),
        label("TRASH", "TRASH", "system"),
        label("DRAFT", "DRAFT", "system"),
        label("SPAM", "SPAM", "system"),
        label("CATEGORY_PROMOTIONS", "CATEGORY_PROMOTIONS", "system"),
        label("STARRED", "STARRED", "system"),
        label("UNREAD", "UNREAD", "system"),
        label("YELLOW_STAR", "YELLOW_STAR", "system"),
        label("Label_1", "Ore", "user"),
        label("Label_2", "Ore/Release", "user"),
    ]
}

fn ids(labels: &[&str]) -> Vec<String> {
    labels.iter().map(|label| (*label).to_owned()).collect()
}

#[test]
fn gmails_places_and_the_persons_labels_are_the_accounts_mailboxes() {
    let mailboxes = mailboxes(&listed()).unwrap();
    let shown: Vec<(&str, MailboxRole, Vec<String>)> =
        mailboxes.iter().map(|m| (m.id.as_str(), m.role, m.path.clone())).collect();
    assert_eq!(
        shown,
        [
            ("SENT", MailboxRole::Sent, vec![]),
            ("INBOX", MailboxRole::Inbox, vec![]),
            ("IMPORTANT", MailboxRole::Important, vec![]),
            ("TRASH", MailboxRole::Trash, vec![]),
            ("DRAFT", MailboxRole::Drafts, vec![]),
            ("SPAM", MailboxRole::Junk, vec![]),
            ("STARRED", MailboxRole::Flagged, vec![]),
            ("Label_1", MailboxRole::Custom, ids(&["Ore"])),
            ("Label_2", MailboxRole::Custom, ids(&["Ore", "Release"])),
            (ALL_MAIL, MailboxRole::AllMail, vec![]),
        ]
    );
    assert_eq!(mailboxes[8].name, "Release");
}

#[test]
fn a_list_without_the_inbox_is_garbled() {
    let mut labels = listed();
    labels.retain(|label| label.id != INBOX);
    assert!(matches!(mailboxes(&labels), Err(ServerError::Garbled(_))));
}

#[test]
fn a_message_is_filed_under_its_places_and_none_of_its_marks() {
    let places = Places::of(&listed());
    let on = ids(&["INBOX", "UNREAD", "STARRED", "CATEGORY_UPDATES", "IMPORTANT", "Label_2", "YELLOW_STAR", "CHAT"]);
    assert_eq!(places.filed(&on), ["INBOX", "IMPORTANT", "Label_2"].map(RemoteMailboxId::new));
}

#[test]
fn a_label_unknown_when_the_labels_were_read_is_taken_for_a_place() {
    let places = Places::of(&listed());
    assert_eq!(places.filed(&ids(&["Label_9", "UNREAD"])), [RemoteMailboxId::new("Label_9")]);
    // Before any labels are read, only the marks every account has are known.
    assert_eq!(
        Places::default().filed(&ids(&["YELLOW_STAR", "CATEGORY_SOCIAL"])),
        [RemoteMailboxId::new("YELLOW_STAR")]
    );
}

#[test]
fn gmails_category_labels_are_a_messages_category() {
    assert_eq!(category(&ids(&["INBOX", "CATEGORY_SOCIAL", "UNREAD"])), Some(Category::Social));
    assert_eq!(category(&ids(&["CATEGORY_PERSONAL"])), Some(Category::Primary));
    assert_eq!(category(&ids(&["CATEGORY_FORUMS"])), Some(Category::Forums));
    assert_eq!(category(&ids(&["INBOX", "Label_1"])), None);
}

#[test]
fn unread_starred_and_drafts_are_flags() {
    assert_eq!(flags(&ids(&["INBOX"])), Flags::SEEN);
    assert_eq!(flags(&ids(&["INBOX", "UNREAD", "STARRED"])), Flags::FLAGGED);
    assert_eq!(flags(&ids(&["DRAFT"])), Flags::SEEN.union(Flags::DRAFT));
}

#[test]
fn flags_set_and_cleared_are_labels_put_on_and_taken_off() {
    assert_eq!(flag_labels(Flags::SEEN, Flags::empty()), (vec![], vec![UNREAD]));
    assert_eq!(flag_labels(Flags::FLAGGED, Flags::SEEN), (vec![UNREAD, STARRED], vec![]));
    assert_eq!(flag_labels(Flags::empty(), Flags::FLAGGED), (vec![], vec![STARRED]));
    // Gmail keeps no mark of a message answered.
    assert_eq!(flag_labels(Flags::ANSWERED, Flags::empty()), (vec![], vec![]));
}
