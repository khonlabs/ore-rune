use ore_core::{Discarded, MailboxRole, RemoteMailbox, RemoteMailboxId, ServerError};

use super::{Cabinet, is_yet_to_be, list, list_again};
use crate::graph::testing::{Failure, Graph, account, at, message};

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
        RemoteMailbox::new(id("f-archive"), MailboxRole::Archive, "Archive").once_called(id("archive")),
    ]
}

#[test]
fn every_mailbox_lists_its_folders_by_what_each_is_for_leaving_outbox_and_sync_issues_out() {
    let graph = Graph::new();
    graph.folder("f-conflicts", "Conflicts", "f-syncissues");

    let folders = list(&account(&graph).api).unwrap();

    assert_eq!(folders.mailboxes, system());
    for hidden in ["f-outbox", "f-syncissues", "f-conflicts", "f-msgfolderroot"] {
        assert_eq!(folders.mailbox(&id(hidden)), None, "{hidden}");
    }
    assert_eq!(folders.shows(&id("f-inbox")), Some(true));
    assert_eq!([folders.shows(&id("f-outbox")), folders.shows(&id("f-conflicts"))], [Some(false); 2]);
    assert_eq!(folders.shows(&id("f-new")), None, "one made since may be shown or not");
}

/// Not every mailbox has each folder Graph names, and it needn't say so by nothing being there.
#[test]
fn a_name_graph_wont_hear_of_leaves_the_rest_listed() {
    for name in ["syncissues", "archive", "recoverableitemsdeletions"] {
        let graph = Graph::new();
        graph.fail(Failure::refusing(400, "ErrorInvalidIdMalformed").at(&format!("/me/mailFolders/{name}")));

        let folders = list(&account(&graph).api).unwrap();

        let roles: Vec<MailboxRole> = folders.mailboxes.iter().map(|mailbox| mailbox.role).collect();
        for role in [MailboxRole::Inbox, MailboxRole::Drafts, MailboxRole::Archive] {
            assert_eq!(roles.iter().filter(|listed| **listed == role).count(), 1, "{name}: {role:?}");
        }
    }
}

/// A search folder lists what lies elsewhere: nothing can be filed in it.
#[test]
fn a_search_folder_is_no_mailbox() {
    let graph = Graph::new();
    graph.search_folder("f-unread", "Unread Mail", "f-msgfolderroot");

    assert_eq!(list(&account(&graph).api).unwrap().mailboxes, system());
}

/// Deleting a folder moves it into Deleted Items, whole.
#[test]
fn folders_deleted_and_those_in_them_lie_in_the_trash() {
    let graph = Graph::new();
    graph.folder("f-old", "Old", "f-msgfolderroot");
    graph.folder("f-2019", "2019", "f-old");
    graph.folder("f-scams", "Scams", "f-junkemail");
    graph.folder("f-kept", "Kept", "f-inbox");
    let within = |folder: &str| {
        let folders = list(&account(&graph).api).unwrap();
        folders.mailbox(&id(folder)).map(|mailbox| (mailbox.role, mailbox.within, mailbox.path.len()))
    };
    assert_eq!(within("f-2019"), Some((MailboxRole::Custom, None, 2)));

    graph.move_folder("f-old", "f-deleteditems");

    assert_eq!(within("f-old"), Some((MailboxRole::Custom, Some(Discarded::Trash), 2)));
    assert_eq!(within("f-2019"), Some((MailboxRole::Custom, Some(Discarded::Trash), 3)));
    assert_eq!(within("f-scams"), Some((MailboxRole::Custom, Some(Discarded::Junk), 2)));
    assert_eq!(within("f-kept"), Some((MailboxRole::Custom, None, 1)));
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
fn a_mailbox_without_an_archive_is_offered_one_or_has_the_folder_called_so() {
    let graph = Graph::new();
    graph.remove_folder("f-archive");
    let archive = || {
        let mailboxes = list(&account(&graph).api).unwrap().mailboxes;
        mailboxes.into_iter().filter(|mailbox| mailbox.role == MailboxRole::Archive).collect::<Vec<_>>()
    };

    assert_eq!(archive(), vec![RemoteMailbox::new(id("archive"), MailboxRole::Archive, "Archive")]);
    assert!(is_yet_to_be(&archive()[0].id));

    graph.folder("f-nested", "Archive", "f-inbox");
    assert!(is_yet_to_be(&archive()[0].id), "one of the person's own, further down");
    // Exchange makes no Archive beside it, whichever its case.
    graph.folder("f-made", "archive", "f-msgfolderroot");
    let made = RemoteMailbox::new(id("f-made"), MailboxRole::Archive, "archive").once_called(id("archive"));
    assert_eq!(archive(), vec![made]);
}

#[test]
fn a_mailbox_needs_an_inbox() {
    let graph = Graph::new();
    graph.remove_folder("f-inbox");
    assert!(matches!(list(&account(&graph).api), Err(ServerError::Garbled(_))));
}

/// What the watch asks each time.
#[test]
fn listed_again_the_folders_go_by_the_names_known_before_in_one_question() {
    let graph = Graph::new();
    let api = account(&graph).api;
    let before = list(&api).unwrap();
    let asked = graph.asked().len();

    assert_eq!(list_again(&api, &before), Ok(before.clone()));
    assert_eq!(graph.asked().len(), asked + 1);

    graph.put(&message("ploy@example.com", "New", "new@x"), "f-inbox", at(0));
    let now = list_again(&api, &before).unwrap();
    assert_eq!(now.mailboxes, before.mailboxes);
    let moved: Vec<&RemoteMailboxId> =
        now.counts.iter().filter(|(folder, counts)| before.counts[folder] != **counts).map(|(id, _)| id).collect();
    assert_eq!(moved, [&id("f-inbox")]);
}

/// Every session of the account and its watch go by the same listing.
#[test]
fn a_folder_the_last_listing_lacks_is_looked_for_once() {
    let graph = Graph::new();
    let (api, cabinet) = (account(&graph).api, Cabinet::default());
    let other = cabinet.clone();
    cabinet.list(&api).unwrap();
    let asked = graph.asked().len();

    assert_eq!(cabinet.shows(&api, &id("f-inbox")), Ok(true));
    assert_eq!(graph.asked().len(), asked);

    assert_eq!(cabinet.shows(&api, &id("f-nowhere")), Ok(false));
    let looked = graph.asked().len();
    assert!(looked > asked);
    assert_eq!(other.shows(&api, &id("f-nowhere")), Ok(false));
    assert_eq!(graph.asked().len(), looked, "not again");
    assert_eq!(cabinet.shows(&api, &id("f-hidden")), Ok(false));
    let looked = graph.asked().len();
    for folder in ["f-nowhere", "f-hidden", "f-nowhere", "f-hidden"] {
        assert_eq!(cabinet.shows(&api, &id(folder)), Ok(false));
    }
    assert_eq!(graph.asked().len(), looked, "nor for looking for another");

    graph.folder("f-trips", "Trips", "f-msgfolderroot");
    assert_eq!(cabinet.shows(&api, &id("f-trips")), Ok(true));
    assert!(other.folders(&api).unwrap().mailbox(&id("f-trips")).is_some());
}
