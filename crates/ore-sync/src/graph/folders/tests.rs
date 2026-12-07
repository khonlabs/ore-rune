use ore_core::{MailboxRole, RemoteMailbox, RemoteMailboxId, ServerError};

use super::list;
use crate::graph::testing::{Graph, account};

fn id(id: &str) -> RemoteMailboxId {
    RemoteMailboxId::new(id)
}

fn system() -> Vec<RemoteMailbox> {
    vec![
        RemoteMailbox::new(id("f-inbox"), MailboxRole::Inbox, "Inbox"),
        RemoteMailbox::new(id("f-sentitems"), MailboxRole::Sent, "Sent Items"),
        RemoteMailbox::new(id("f-drafts"), MailboxRole::Drafts, "Drafts"),
        RemoteMailbox::new(id("f-deleteditems"), MailboxRole::Trash, "Deleted Items"),
        RemoteMailbox::new(id("f-junkemail"), MailboxRole::Junk, "Junk Email"),
        RemoteMailbox::new(id("f-archive"), MailboxRole::Archive, "Archive"),
    ]
}

#[test]
fn every_mailbox_lists_its_folders_by_what_each_is_for_leaving_outbox_and_sync_issues_out() {
    let graph = Graph::new();
    graph.folder("f-conflicts", "Conflicts", "f-syncissues");

    let folders = list(&account(&graph).api).unwrap();

    assert_eq!(folders.mailboxes, system());
    for hidden in ["f-outbox", "f-syncissues", "f-conflicts", "f-msgfolderroot"] {
        assert!(!folders.shows(&id(hidden)), "{hidden}");
    }
    assert!(folders.shows(&id("f-inbox")));
    assert_eq!(folders.role(&id("f-junkemail")), Some(MailboxRole::Junk));
    assert_eq!(folders.role(&id("f-outbox")), None);
}

#[test]
fn the_persons_folders_sit_where_they_are_and_those_under_the_inbox_at_the_top() {
    let graph = Graph::new();
    graph.folder("f-projects", "Projects", "f-msgfolderroot");
    graph.folder("f-ore", "Ore", "f-projects");
    graph.folder("f-2026", " ", "f-ore");
    graph.folder("f-receipts", "Receipts", "f-inbox");

    let folders = list(&account(&graph).api).unwrap();

    let custom: Vec<RemoteMailbox> =
        folders.mailboxes.into_iter().filter(|mailbox| mailbox.role == MailboxRole::Custom).collect();
    let nested =
        |folder: &str, path: &[&str]| RemoteMailbox::nested(id(folder), path.iter().map(|p| (*p).to_owned()).collect());
    assert_eq!(
        custom,
        vec![
            nested("f-projects", &["Projects"]),
            nested("f-receipts", &["Receipts"]),
            nested("f-ore", &["Projects", "Ore"]),
            nested("f-2026", &["Projects", "Ore", "Folder"]),
        ]
    );
    // The folders Graph names and the first level in one batch; a batch for each level under it.
    assert_eq!(graph.asked().len(), 3);
}

#[test]
fn a_mailbox_needs_no_archive_but_needs_an_inbox() {
    let graph = Graph::new();
    graph.remove_folder("f-archive");

    let folders = list(&account(&graph).api).unwrap();
    assert!(!folders.mailboxes.iter().any(|mailbox| mailbox.role == MailboxRole::Archive));

    graph.remove_folder("f-inbox");
    assert!(matches!(list(&account(&graph).api), Err(ServerError::Garbled(_))));
}
