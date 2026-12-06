use super::*;

fn item(attributes: &[&str], name: &str) -> ListItem {
    ListItem {
        attributes: attributes.iter().map(|attribute| (*attribute).to_owned()).collect(),
        delimiter: Some('/'),
        name: name.as_bytes().to_vec(),
    }
}

fn roles(mailboxes: &[RemoteMailbox]) -> Vec<(&str, MailboxRole)> {
    mailboxes.iter().map(|mailbox| (mailbox.id.as_str(), mailbox.role)).collect()
}

#[test]
fn what_the_server_marks_each_mailbox_for_is_its_role() {
    let listed = mailboxes(vec![
        item(&["\\HasNoChildren"], "INBOX"),
        item(&["\\Sent"], "Sent Messages"),
        item(&["\\Drafts"], "Drafts"),
        item(&["\\Junk"], "Junk"),
        item(&["\\Trash"], "Deleted Messages"),
        item(&["\\Archive"], "Archive"),
        item(&["\\All"], "All Mail"),
        item(&["\\Flagged"], "Starred"),
        item(&[], "Receipts"),
    ])
    .unwrap();
    assert_eq!(
        roles(&listed),
        [
            ("INBOX", MailboxRole::Inbox),
            ("Sent Messages", MailboxRole::Sent),
            ("Drafts", MailboxRole::Drafts),
            ("Junk", MailboxRole::Junk),
            ("Deleted Messages", MailboxRole::Trash),
            ("Archive", MailboxRole::Archive),
            ("All Mail", MailboxRole::AllMail),
            ("Starred", MailboxRole::Flagged),
            ("Receipts", MailboxRole::Custom),
        ]
    );
    assert_eq!(listed[8].path, ["Receipts"]);
}

#[test]
fn a_server_that_marks_nothing_has_its_usual_names_read() {
    let listed = mailboxes(vec![
        item(&[], "inbox"),
        item(&[], "Sent Items"),
        item(&[], "Spam"),
        item(&[], "Trash"),
        item(&[], "Projects/Sent"),
        item(&[], "Notes"),
    ])
    .unwrap();
    assert_eq!(
        roles(&listed),
        [
            ("inbox", MailboxRole::Inbox),
            ("Sent Items", MailboxRole::Sent),
            ("Spam", MailboxRole::Junk),
            ("Trash", MailboxRole::Trash),
            ("Projects/Sent", MailboxRole::Custom),
            ("Notes", MailboxRole::Custom),
        ]
    );
}

#[test]
fn each_role_goes_to_one_mailbox_and_a_mark_beats_a_name() {
    let listed = mailboxes(vec![
        item(&[], "INBOX"),
        item(&[], "Sent"),
        item(&["\\Sent"], "Sent Messages"),
        item(&["\\Sent"], "Sent Copies"),
    ])
    .unwrap();
    assert_eq!(
        roles(&listed),
        [
            ("INBOX", MailboxRole::Inbox),
            ("Sent", MailboxRole::Custom),
            ("Sent Messages", MailboxRole::Sent),
            ("Sent Copies", MailboxRole::Custom),
        ]
    );
}

#[test]
fn folders_take_their_levels_and_names_decoded() {
    let listed = mailboxes(vec![
        ListItem { attributes: Vec::new(), delimiter: Some('.'), name: b"INBOX".to_vec() },
        ListItem { attributes: Vec::new(), delimiter: Some('.'), name: b"INBOX.Receipts".to_vec() },
        ListItem { attributes: Vec::new(), delimiter: Some('.'), name: b"INBOX.Sent".to_vec() },
        ListItem { attributes: Vec::new(), delimiter: Some('.'), name: b"Projects.Caf&AOk-".to_vec() },
        ListItem { attributes: Vec::new(), delimiter: None, name: b"Flat".to_vec() },
    ])
    .unwrap();
    let paths: Vec<_> = listed.iter().map(|mailbox| (mailbox.id.as_str(), mailbox.role, &mailbox.path[..])).collect();
    assert_eq!(paths[1], ("INBOX.Receipts", MailboxRole::Custom, &["Receipts".to_owned()][..]));
    assert_eq!(paths[2].1, MailboxRole::Sent, "a usual name under the Inbox");
    assert_eq!(paths[3].2, ["Projects".to_owned(), "Café".to_owned()]);
    assert_eq!(listed[3].name, "Café");
    assert_eq!(paths[4].2, ["Flat".to_owned()]);
}

#[test]
fn mailboxes_that_hold_no_mail_are_left_out() {
    let listed = mailboxes(vec![
        item(&[], "INBOX"),
        item(&["\\Noselect", "\\HasChildren"], "Projects"),
        item(&["\\NonExistent"], "Gone"),
        item(&[], "Projects/2026"),
        ListItem { attributes: Vec::new(), delimiter: Some('/'), name: vec![0xff, 0xfe] },
    ])
    .unwrap();
    assert_eq!(roles(&listed), [("INBOX", MailboxRole::Inbox), ("Projects/2026", MailboxRole::Custom)]);
}

#[test]
fn a_list_without_the_inbox_is_garbled() {
    assert!(matches!(mailboxes(vec![item(&["\\Sent"], "Sent")]), Err(ServerError::Garbled(_))));
}

#[test]
fn mailboxes_are_read_inbox_first_and_copies_of_the_rest_never() {
    let listed = mailboxes(vec![
        item(&["\\Trash"], "Trash"),
        item(&[], "Receipts"),
        item(&["\\Junk"], "Junk"),
        item(&["\\All"], "All Mail"),
        item(&["\\Flagged"], "Flagged"),
        item(&["\\Drafts"], "Drafts"),
        item(&[], "INBOX"),
        item(&["\\Archive"], "Archive"),
        item(&["\\Sent"], "Sent"),
        item(&[], "Notes"),
    ])
    .unwrap();
    let order: Vec<_> = scopes(&listed)
        .into_iter()
        .map(|scope| match scope {
            SyncScope::Mailbox(id) => id.as_str().to_owned(),
            SyncScope::Account => "account".to_owned(),
        })
        .collect();
    assert_eq!(order, ["INBOX", "Sent", "Drafts", "Archive", "Receipts", "Notes", "Junk", "Trash"]);
}
