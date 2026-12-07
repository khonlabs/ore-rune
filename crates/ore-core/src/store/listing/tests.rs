use crate::store::sync::tests::{
    HOME, WORK, at, header, home_listing, inbox, listed, mailbox, name, named, store, upserts, work_listing,
};
use crate::store::tests::saved;
use crate::{
    Account, AccountId, ChangeSet, Flags, Header, MailStore, Mailbox, MailboxId, MailboxRole, NewMessage, Provider,
    RemoteMailbox, Scope, StoreError, SyncCursor, SyncScope,
};

/// HOME's listing with `change` made to it.
fn home_listing_with(change: impl FnOnce(&mut Vec<RemoteMailbox>)) -> Vec<RemoteMailbox> {
    let mut listing = home_listing();
    change(&mut listing);
    listing
}

fn without(listing: &mut Vec<RemoteMailbox>, remote: &str) {
    listing.retain(|m| m.id != name(remote));
}

#[test]
fn the_first_listing_makes_each_mailbox_under_its_servers_name_in_sidebar_order() {
    let mut store = MailStore::new();
    let earlier = Mailbox::new(MailboxId(40), AccountId(7), MailboxRole::Inbox, "Inbox");
    store.add_account(Account::new(AccountId(7), Provider::Demo, "demo@example.com", "Demo"), vec![earlier]).unwrap();
    store
        .add_account(Account::new(HOME, Provider::Imap(crate::fixture::servers()), "me@home.example", "Me"), Vec::new())
        .unwrap();

    store.replace_mailboxes(HOME, home_listing()).unwrap();

    let made: Vec<&Mailbox> = store.mailboxes_of(HOME).collect();
    let roles: Vec<MailboxRole> = made.iter().map(|m| m.role).collect();
    use MailboxRole::*;
    assert_eq!(roles, vec![Inbox, Drafts, Archive, Junk, Trash, Custom]);
    assert!(made.iter().all(|m| m.id.0 > 40), "ids no mailbox had");
    let projects = made.last().unwrap();
    assert_eq!((projects.name.as_str(), projects.path.as_slice()), ("Projects", &["Projects".to_owned()][..]));
    assert_eq!(projects.remote, Some(name("Projects")));
    let changes = store.take_changes();
    let record = changes.accounts().find(|record| record.account.id == HOME).unwrap();
    assert_eq!(record.mailboxes.len(), 6);
}

#[test]
fn a_listing_without_an_inbox_or_naming_one_mailbox_twice_is_refused() {
    let mut store = store();
    let revision = store.revision();

    let no_inbox = home_listing_with(|listing| without(listing, "INBOX"));
    assert_eq!(
        store.replace_mailboxes(HOME, no_inbox),
        Err(StoreError::NoMailboxWithRole { account: HOME, role: MailboxRole::Inbox })
    );
    let twice = home_listing_with(|listing| listing.push(RemoteMailbox::new(name("Junk"), MailboxRole::Custom, "J")));
    assert_eq!(
        store.replace_mailboxes(HOME, twice),
        Err(StoreError::DuplicateRemoteMailbox { account: HOME, mailbox: name("Junk") })
    );
    assert_eq!(store.replace_mailboxes(AccountId(9), home_listing()), Err(StoreError::UnknownAccount(AccountId(9))));

    assert_eq!(store.revision(), revision);
    assert!(store.take_changes().is_empty());
}

#[test]
fn the_same_listing_again_changes_nothing() {
    let mut store = store();
    let revision = store.revision();
    let mut reordered = home_listing();
    reordered.reverse();

    store.replace_mailboxes(HOME, reordered).unwrap();

    assert_eq!(store.revision(), revision);
    assert!(store.take_changes().is_empty());
}

#[test]
fn a_mailbox_renamed_on_its_server_keeps_its_place_and_its_mail() {
    let mut store = store();
    store.apply_changes(HOME, upserts(inbox(), vec![header("1", &["Projects"], 10)])).unwrap();
    let projects = mailbox(&store, HOME, "Projects");

    let renamed = home_listing_with(|listing| {
        without(listing, "Projects");
        listing.push(RemoteMailbox::nested(name("Projects"), vec!["Work".to_owned(), "Plans".to_owned()]));
    });
    store.replace_mailboxes(HOME, renamed).unwrap();

    let mailbox = store.mailbox(projects).unwrap();
    assert_eq!((mailbox.name.as_str(), mailbox.depth()), ("Plans", 1));
    assert_eq!(store.messages_in(Scope::Mailbox(projects)).as_ref(), &[named(&store, HOME, "1")]);
}

#[test]
fn a_folder_gone_takes_its_synced_mail_along_and_is_read_no_more() {
    let mut store = store();
    let projects = SyncScope::Mailbox(name("Projects"));
    let changes = ChangeSet {
        cursor: Some(SyncCursor::new("P")),
        ..upserts(projects.clone(), vec![header("1", &["Projects"], 10)])
    };
    store.apply_changes(HOME, changes).unwrap();
    store.apply_changes(HOME, upserts(inbox(), vec![header("2", &["INBOX"], 20)])).unwrap();
    let (gone, kept) = (named(&store, HOME, "1"), named(&store, HOME, "2"));
    let folder = mailbox(&store, HOME, "Projects");
    store.take_changes();

    store.replace_mailboxes(HOME, home_listing_with(|listing| without(listing, "Projects"))).unwrap();

    assert!(store.mailbox(folder).is_none());
    assert!(store.message(gone).is_none() && store.message_named(HOME, &crate::RemoteRef::new("1")).is_none());
    assert!(store.message(kept).is_some());
    assert!(store.messages_in(Scope::Mailbox(folder)).is_empty());
    let changes = store.take_changes();
    assert_eq!(changes.removed().collect::<Vec<_>>(), vec![gone]);
    assert_eq!(changes.removed_progress().map(|(a, s)| (a, s.clone())).collect::<Vec<_>>(), vec![(HOME, projects)]);
}

#[test]
fn a_label_gone_leaves_its_mail_in_the_rest() {
    let mut store = store();
    let changes =
        upserts(SyncScope::Account, vec![header("m1", &["INBOX", "Label_1"], 10), header("m2", &["Label_1"], 20)]);
    store.apply_changes(WORK, changes).unwrap();
    let (both, only) = (named(&store, WORK, "m1"), named(&store, WORK, "m2"));
    let inbox = mailbox(&store, WORK, "INBOX");

    let mut listing = work_listing();
    listing.retain(|m| m.id != name("Label_1"));
    store.replace_mailboxes(WORK, listing).unwrap();

    assert_eq!(store.message(both).unwrap().mailboxes, vec![inbox]);
    assert_eq!(store.server_copy(both).unwrap().mailboxes, vec![inbox]);
    assert!(store.message(only).unwrap().mailboxes.is_empty(), "archived: in All Mail alone");
    assert_eq!(store.messages_in(Scope::AllMail).len(), 2);
}

#[test]
fn mail_known_here_alone_moves_to_the_mailbox_now_playing_its_part() {
    let mut store = store();
    let (drafts, projects) = (mailbox(&store, HOME, "Drafts"), mailbox(&store, HOME, "Projects"));
    let local = |store: &mut MailStore, mailbox: MailboxId| {
        let new = NewMessage { account: HOME, mailboxes: vec![mailbox], received: at(1), ..NewMessage::default() };
        store.ingest(new).unwrap()
    };
    let draft = local(&mut store, drafts);
    let filed = local(&mut store, projects);

    let moved = home_listing_with(|listing| {
        without(listing, "Drafts");
        without(listing, "Projects");
        listing.push(RemoteMailbox::new(name("Entwürfe"), MailboxRole::Drafts, "Entwürfe"));
    });
    store.replace_mailboxes(HOME, moved).unwrap();

    let new_drafts = mailbox(&store, HOME, "Entwürfe");
    assert_ne!(new_drafts, drafts);
    assert_eq!(store.message(draft).unwrap().mailboxes, vec![new_drafts]);
    assert_eq!(store.message(filed).unwrap().mailboxes, vec![mailbox(&store, HOME, "INBOX")], "never lost");
    assert_eq!(store.messages_in(Scope::Mailbox(new_drafts)).as_ref(), &[draft]);
}

#[test]
fn a_mailbox_recast_shows_its_mail_by_its_new_part() {
    let mut store = store();
    let unread = header("1", &["Projects"], 10);
    store
        .apply_changes(
            HOME,
            upserts(inbox(), vec![unread, Header { flags: Flags::SEEN, ..header("2", &["INBOX"], 20) }]),
        )
        .unwrap();
    let (recast, other) = (named(&store, HOME, "1"), named(&store, HOME, "2"));
    let projects = mailbox(&store, HOME, "Projects");
    assert_eq!(store.messages_in(Scope::AllMail).len(), 2);

    let listing = home_listing_with(|listing| {
        without(listing, "Trash");
        without(listing, "Projects");
        listing.push(RemoteMailbox::new(name("Projects"), MailboxRole::Trash, "Projects"));
    });
    store.replace_mailboxes(HOME, listing).unwrap();

    assert_eq!(store.mailbox(projects).unwrap().role, MailboxRole::Trash, "the same mailbox, recast");
    assert_eq!(store.messages_in(Scope::AllMail).as_ref(), &[other], "out of the way now");
    assert_eq!(store.messages_in(Scope::Mailbox(projects)).as_ref(), &[recast]);
    assert_eq!(store.unread_count(Scope::Mailbox(projects)), 1);
    assert!(store.discarded(store.message(recast).unwrap()).is_some());
}

#[test]
fn mail_leaves_a_mailbox_recast_as_one_whose_contents_follow_from_the_rest() {
    let mut store = store();
    store.apply_changes(WORK, upserts(SyncScope::Account, vec![header("m1", &["INBOX", "Label_2"], 10)])).unwrap();
    let id = named(&store, WORK, "m1");
    let travel = mailbox(&store, WORK, "Label_2");

    let mut listing = work_listing();
    listing.retain(|m| m.id != name("Label_2"));
    listing.push(RemoteMailbox::new(name("Label_2"), MailboxRole::AllMail, "All Mail"));
    store.replace_mailboxes(WORK, listing).unwrap();

    let inbox = mailbox(&store, WORK, "INBOX");
    assert_eq!(store.mailbox(travel).unwrap().role, MailboxRole::AllMail);
    assert_eq!(store.message(id).unwrap().mailboxes, vec![inbox]);
    assert_eq!(store.server_copy(id).unwrap().mailboxes, vec![inbox]);
    assert_eq!(store.messages_in(Scope::Mailbox(travel)).as_ref(), &[id], "All Mail holds it by itself");
}

#[test]
fn mailboxes_are_saved_and_restored_under_their_servers_names() {
    let store = listed();
    let restored = MailStore::restore(saved(&store.clone().take_changes())).unwrap();
    assert_eq!(restored.mailboxes(), store.mailboxes());

    let mut twice = MailStore::new();
    let account = Account::new(AccountId(3), Provider::Imap(crate::fixture::servers()), "x@example.com", "X");
    let mailbox = |id, remote: &str| Mailbox {
        remote: Some(name(remote)),
        ..Mailbox::new(MailboxId(id), AccountId(3), MailboxRole::Inbox, "INBOX")
    };
    assert_eq!(
        twice.add_account(account, vec![mailbox(1, "INBOX"), mailbox(2, "INBOX")]),
        Err(StoreError::DuplicateRemoteMailbox { account: AccountId(3), mailbox: name("INBOX") })
    );
}
