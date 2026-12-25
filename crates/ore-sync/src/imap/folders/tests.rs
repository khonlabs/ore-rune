use super::*;

fn item(attributes: &[&str], name: &str) -> ListItem {
    ListItem {
        attributes: attributes.iter().map(|attribute| (*attribute).to_owned()).collect(),
        delimiter: Some('/'),
        name: name.as_bytes().to_vec(),
    }
}

/// The mailboxes `items` lists on a server that isn't iCloud's.
fn mailboxes(items: Vec<ListItem>) -> Result<Vec<RemoteMailbox>, ServerError> {
    super::mailboxes(items, Naming::Usual)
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
fn a_role_goes_to_its_likeliest_name_on_the_server_it_is_on() {
    let items = || {
        let names = ["INBOX", "Bulk", "Deleted Messages", "Sent", "Sent Messages", "Trash", "Drafts", "Archive"];
        names.map(|name| item(&[], name)).to_vec()
    };
    let having = |naming: Naming, role: MailboxRole| {
        let listed = super::mailboxes(items(), naming).unwrap();
        listed.into_iter().find(|mailbox| mailbox.role == role).map(|mailbox| mailbox.id.as_str().to_owned())
    };
    let named = |name: &str| Some(name.to_owned());
    assert_eq!(having(Naming::Icloud, MailboxRole::Sent), named("Sent Messages"), "“Sent” is another program's");
    assert_eq!(having(Naming::Icloud, MailboxRole::Trash), named("Deleted Messages"));
    assert_eq!(having(Naming::Usual, MailboxRole::Sent), named("Sent"));
    assert_eq!(having(Naming::Usual, MailboxRole::Trash), named("Trash"), "wherever it is listed");
    assert_eq!(having(Naming::Icloud, MailboxRole::Junk), named("Bulk"), "Yahoo's");
    assert_eq!(having(Naming::Icloud, MailboxRole::Drafts), named("Drafts"));
}

#[test]
fn an_account_is_to_have_a_mailbox_for_each_role_the_server_has_none_for() {
    let to_be = |names: &[&str], naming, prefix| {
        let listed = super::mailboxes(names.iter().map(|name| item(&[], name)).collect(), naming).unwrap();
        let missing = missing(&listed, naming, prefix);
        missing.iter().map(|mailbox| (mailbox.id.as_str().to_owned(), mailbox.role)).collect::<Vec<_>>()
    };
    let (sent, trash) = (MailboxRole::Sent, MailboxRole::Trash);
    let having = ["INBOX", "Drafts", "Archive", "Junk"];
    assert_eq!(to_be(&having, Naming::Usual, ""), [("Sent".to_owned(), sent), ("Trash".to_owned(), trash)]);
    let of_icloud = [("Sent Messages".to_owned(), sent), ("Deleted Messages".to_owned(), trash)];
    assert_eq!(to_be(&having, Naming::Icloud, ""), of_icloud);
    let under_inbox = [("INBOX.Sent".to_owned(), sent), ("INBOX.Trash".to_owned(), trash)];
    assert_eq!(to_be(&having, Naming::Usual, "INBOX."), under_inbox);
    assert_eq!(to_be(&["INBOX", "Drafts", "Archive", "Junk", "Sent", "Bin"], Naming::Usual, ""), []);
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
fn a_folder_under_the_trash_or_junk_lies_in_it() {
    let listed = mailboxes(vec![
        item(&[], "INBOX"),
        item(&["\\Trash"], "Bin"),
        item(&["\\Junk"], "Spam"),
        item(&["\\Sent"], "Sent"),
        item(&[], "Bin/Old/2025"),
        item(&[], "Spam/Lists"),
        item(&[], "Sent/Work"),
        item(&[], "Binders"),
    ])
    .unwrap();
    let within: Vec<_> = listed.iter().map(|mailbox| (mailbox.id.as_str(), mailbox.within)).collect();
    assert_eq!(
        within[4..],
        [
            ("Bin/Old/2025", Some(Discarded::Trash)),
            ("Spam/Lists", Some(Discarded::Junk)),
            ("Sent/Work", None),
            ("Binders", None),
        ]
    );
    assert!(within[..4].iter().all(|(_, within)| within.is_none()), "{within:?}");
}

#[test]
fn mailboxes_that_hold_no_mail_are_left_out() {
    let listed = mailboxes(vec![
        item(&[], "INBOX"),
        item(&["\\Noselect", "\\HasChildren"], "Projects"),
        item(&["\\NonExistent"], "Gone"),
        item(&[], "Projects/2026"),
        ListItem { attributes: Vec::new(), delimiter: Some('/'), name: vec![0xff, 0xfe] },
        // The root of them all.
        item(&[], ""),
        item(&[], "/"),
    ])
    .unwrap();
    assert_eq!(roles(&listed), [("INBOX", MailboxRole::Inbox), ("Projects/2026", MailboxRole::Custom)]);
}

/// The store takes no list that names a mailbox twice, and the account would stand still.
#[test]
fn a_mailbox_listed_twice_is_there_once() {
    let listed = mailboxes(["INBOX", "Projects", "Inbox", "Projects"].map(|name| item(&[], name)).to_vec()).unwrap();
    assert_eq!(roles(&listed), [("INBOX", MailboxRole::Inbox), ("Projects", MailboxRole::Custom)]);
}

#[test]
fn a_list_without_the_inbox_is_garbled() {
    assert!(matches!(mailboxes(vec![item(&["\\Sent"], "Sent")]), Err(ServerError::Garbled(_))));
}
