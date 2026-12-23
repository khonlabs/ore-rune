use crate::store::sync::tests::{
    HOME, WORK, at, header, home_listing, inbox, listed, mailbox, name, named, reference, store, upserts, work_listing,
};
use crate::store::tests::saved;
use crate::{
    Account, AccountId, Action, ChangeSet, Directory, Discarded, Flags, Header, MailIntent, MailStore, Mailbox,
    MailboxId, MailboxRole, MessageId, NewMessage, Outcome, Provider, Refile, RemoteMailbox, Scope, StoreError,
    SyncCursor, SyncScope, Timestamp, Work,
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

const OUTLOOK: AccountId = AccountId(9);

/// An account whose server calls a message the same wherever it is filed, with the mailboxes `listed`.
fn outlook(listed: Vec<RemoteMailbox>) -> MailStore {
    let mut store = MailStore::new();
    let provider = Provider::Microsoft(Directory::Personal);
    store.add_account(Account::new(OUTLOOK, provider, "me@outlook.com", "Me"), Vec::new()).unwrap();
    store.replace_mailboxes(OUTLOOK, listed).unwrap();
    store
}

/// Mail `names` name, read in the Inbox: Ore's ids for it.
fn arrived<const N: usize>(store: &mut MailStore, names: [&str; N]) -> [MessageId; N] {
    let mail = (10..).zip(names).map(|(received, name)| header(name, &["INBOX"], received)).collect();
    store.apply_changes(OUTLOOK, upserts(inbox(), mail)).unwrap();
    names.map(|name| named(store, OUTLOOK, name))
}

/// What Ore's Archive is called as long as its server has none, and once it was made: HOME's listing with
/// each.
fn archive_yet_to_be() -> Vec<RemoteMailbox> {
    home_listing_with(|listing| {
        without(listing, "Archive");
        listing.push(RemoteMailbox::new(name("yet to be"), MailboxRole::Archive, "Archive"));
    })
}

fn archive_made() -> Vec<RemoteMailbox> {
    home_listing_with(|listing| {
        without(listing, "Archive");
        let made = RemoteMailbox::new(name("made"), MailboxRole::Archive, "Archive");
        listing.push(made.once_called(name("yet to be")));
    })
}

/// The server makes it as the first message goes there; the rest wait their turn meanwhile.
#[test]
fn an_archive_made_by_the_first_message_filed_there_is_the_one_the_rest_go_to() {
    let mut store = outlook(archive_yet_to_be());
    let [first, asked, waiting, snoozed] = arrived(&mut store, ["first", "asked", "waiting", "snoozed"]);
    let archive = mailbox(&store, OUTLOOK, "yet to be");
    let undo = store.apply(&MailIntent::one(Action::Archive, first), at(20)).unwrap();
    let calls = store.claim(OUTLOOK, at(30));
    store.answer(&calls[0], Outcome::Done { renamed: Vec::new() }, at(31));
    store.apply(&MailIntent::one(Action::Archive, asked), at(31)).unwrap();
    let on_its_way = store.claim(OUTLOOK, at(40));
    store.apply(&MailIntent::one(Action::Archive, waiting), at(40)).unwrap();
    store.apply(&MailIntent::one(Action::Snooze { until: at(900) }, snoozed), at(40)).unwrap();

    store.replace_mailboxes(OUTLOOK, archive_made()).unwrap();

    assert_eq!(mailbox(&store, OUTLOOK, "made"), archive, "the same, by another name");
    let filed: Vec<MessageId> = store.messages_in(Scope::Mailbox(archive)).to_vec();
    assert_eq!(filed, [snoozed, waiting, asked, first]);
    assert_eq!(store.snoozed_until(snoozed), Some(at(900)));
    let restored = MailStore::restore(saved(&store.clone().take_changes())).unwrap();
    assert_eq!(restored.messages_in(Scope::Mailbox(archive)).as_ref(), filed);

    // What was on its way when the Archive was made is asked again, by its name now: that does no more.
    store.answer(&on_its_way[0], Outcome::Later, at(41));
    let calls = store.claim(OUTLOOK, at(60));
    let mut rest: Vec<_> = calls.iter().flat_map(|call| call.references.clone()).collect();
    rest.sort();
    assert_eq!(rest, [reference("asked"), reference("snoozed"), reference("waiting")]);
    for call in &calls {
        let Work::Change(change) = &call.work else { panic!("{call:?}") };
        assert_eq!(change.refile, Some(Refile::To(vec![name("made")])));
        store.answer(call, Outcome::Done { renamed: Vec::new() }, at(61));
    }
    assert_eq!(store.unsent_changes(OUTLOOK), 0);

    store.undo(&undo, at(62));
    assert_eq!(store.message(first).unwrap().mailboxes, [mailbox(&store, OUTLOOK, "INBOX")]);
}

/// A folder of the person's own, say, now called as an Archive is.
#[test]
fn mail_on_its_way_to_a_mailbox_gone_goes_to_the_one_now_playing_its_part() {
    let mut store = outlook(archive_yet_to_be());
    let [waiting, asked] = arrived(&mut store, ["waiting", "asked"]);
    store.apply(&MailIntent::one(Action::Archive, asked), at(20)).unwrap();
    store.claim(OUTLOOK, at(30));
    store.apply(&MailIntent::one(Action::Archive, waiting), at(30)).unwrap();
    let projects = mailbox(&store, OUTLOOK, "Projects");

    let listing = home_listing_with(|listing| {
        without(listing, "Archive");
        without(listing, "Projects");
        let named = RemoteMailbox::new(name("Projects"), MailboxRole::Archive, "Archive");
        listing.push(named.once_called(name("yet to be")));
    });
    store.replace_mailboxes(OUTLOOK, listing).unwrap();

    assert_eq!(store.mailbox(projects).unwrap().role, MailboxRole::Archive);
    assert_eq!(store.messages_in(Scope::Mailbox(projects)).as_ref(), &[asked, waiting]);
    let calls = store.claim(OUTLOOK, at(60));
    assert_eq!(calls.iter().map(|call| call.references.len()).sum::<usize>(), 2);
}

/// Another device threw the folder away before Ore had told the server what the person files there: they
/// didn't mean to throw that away too.
#[test]
fn mail_on_its_way_to_a_folder_thrown_away_meanwhile_stays_where_it_was() {
    let mut store = outlook(home_listing());
    let [filed, new] = arrived(&mut store, ["filed", "new"]);
    let projects = mailbox(&store, OUTLOOK, "Projects");
    let there = vec![header("filed", &["Projects"], 10)];
    store.apply_changes(OUTLOOK, upserts(SyncScope::Mailbox(name("Projects")), there)).unwrap();
    store.apply(&MailIntent::one(Action::Move { to: projects, from: None }, new), at(20)).unwrap();
    store.apply(&MailIntent::one(Action::MarkRead(true), new), at(20)).unwrap();

    let thrown_away = home_listing_with(|listing| {
        without(listing, "Projects");
        let path = vec!["Trash".to_owned(), "Projects".to_owned()];
        listing.push(RemoteMailbox::nested(name("Projects"), path).lying_in(Some(Discarded::Trash)));
    });
    store.replace_mailboxes(OUTLOOK, thrown_away).unwrap();

    assert_eq!(store.message(new).unwrap().mailboxes, [mailbox(&store, OUTLOOK, "INBOX")]);
    assert!(store.message(new).unwrap().is_read(), "the rest of what was done to it stands");
    assert_eq!(store.message(filed).unwrap().mailboxes, [projects], "what lay there lies there");
}

/// Emptied out of the Trash: it is not to come back among the mail kept, as mail filed nowhere would.
#[test]
fn mail_in_a_folder_deleted_for_good_out_of_the_trash_goes_with_it() {
    let path = vec!["Trash".to_owned(), "Old".to_owned()];
    let old = RemoteMailbox::nested(name("Old"), path).lying_in(Some(Discarded::Trash));
    let mut store = outlook(home_listing_with(|listing| listing.push(old)));
    let there = vec![header("1", &["Old"], 10)];
    store.apply_changes(OUTLOOK, upserts(SyncScope::Mailbox(name("Old")), there)).unwrap();
    let thrown_away = named(&store, OUTLOOK, "1");

    store.replace_mailboxes(OUTLOOK, home_listing()).unwrap();

    assert!(store.message(thrown_away).is_none());
    assert!(store.messages_in(Scope::AllMail).is_empty());
}

/// Its mail may have been moved out of it before it went, by the names it had: only its server can say.
#[test]
fn mail_in_a_folder_gone_whose_name_outlives_it_waits_for_its_server_to_say_where_it_went() {
    let mut store = outlook(home_listing());
    let projects = SyncScope::Mailbox(name("Projects"));
    let read = vec![header("moved", &["Projects"], 10), header("gone", &["Projects"], 20)];
    store.apply_changes(OUTLOOK, upserts(projects, read)).unwrap();
    let (moved, gone) = (named(&store, OUTLOOK, "moved"), named(&store, OUTLOOK, "gone"));
    store.apply(&MailIntent::one(Action::Flag(true), moved), at(30)).unwrap();

    store.replace_mailboxes(OUTLOOK, home_listing_with(|listing| without(listing, "Projects"))).unwrap();
    store.doubt_unfiled(OUTLOOK, at(40));

    assert!(store.server_copy(moved).unwrap().mailboxes.is_empty(), "filed nowhere yet");
    let mut asked = store.claim_doubtful(OUTLOOK, at(40));
    asked.sort();
    assert_eq!(asked, [reference("gone"), reference("moved")]);
    store.doubt_unfiled(OUTLOOK, at(41));
    assert_eq!(store.claim_doubtful(OUTLOOK, at(41)), [], "asked for once");

    let archive = SyncScope::Mailbox(name("Archive"));
    store.apply_changes(OUTLOOK, upserts(archive, vec![header("moved", &["Archive"], 10)])).unwrap();
    let vanished = ChangeSet { vanished: vec![reference("gone")], ..ChangeSet::new(SyncScope::Account) };
    store.apply_changes(OUTLOOK, vanished).unwrap();
    store.answer_doubtful(OUTLOOK, &asked, &Outcome::Done { renamed: Vec::new() }, at(42));

    assert_eq!(named(&store, OUTLOOK, "moved"), moved, "the same message, as it was here");
    let message = store.message(moved).unwrap();
    assert_eq!(message.mailboxes, vec![mailbox(&store, OUTLOOK, "Archive")]);
    assert!(message.is_flagged(), "what the person did to it meanwhile still to be asked");
    assert!(store.message(gone).is_none());
    assert_eq!(store.claim_doubtful(OUTLOOK, at(9_000)), []);
}

/// Deleted, a folder goes into the Trash whole on most servers, its mail with it.
#[test]
fn mail_in_a_folder_thrown_away_shows_as_thrown_away_until_the_folder_is_put_back() {
    let mut store = store();
    let mail = vec![
        Header { flags: Flags::FLAGGED, ..header("1", &["Projects"], 10) },
        Header { flags: Flags::SEEN, ..header("2", &["INBOX"], 20) },
    ];
    store.apply_changes(HOME, upserts(inbox(), mail)).unwrap();
    let (filed, other) = (named(&store, HOME, "1"), named(&store, HOME, "2"));
    let projects = mailbox(&store, HOME, "Projects");
    let shown = |store: &MailStore| {
        let flagged = store.messages_in(Scope::Flagged).len();
        (store.messages_in(Scope::AllMail).to_vec(), flagged, store.unread_count(Scope::Mailbox(projects)))
    };
    let takes_other = |store: &MailStore| {
        let other = store.message(other).unwrap();
        store.move_targets(&[other], &[vec![other]], Timestamp::UNIX_EPOCH).iter().any(|mailbox| mailbox.id == projects)
    };
    let before = shown(&store);
    assert_eq!(before, (vec![other, filed], 1, 1));
    assert!(takes_other(&store));

    let thrown_away = home_listing_with(|listing| {
        without(listing, "Projects");
        let path = vec!["Trash".to_owned(), "Projects".to_owned()];
        listing.push(RemoteMailbox::nested(name("Projects"), path).lying_in(Some(Discarded::Trash)));
    });
    store.replace_mailboxes(HOME, thrown_away).unwrap();

    assert_eq!(shown(&store), (vec![other], 0, 1), "in the folder alone");
    assert!(!takes_other(&store), "nothing is filed among what is thrown away");
    assert_eq!(store.discarded(store.message(filed).unwrap()), Some(Discarded::Trash));
    let restored = MailStore::restore(saved(&store.clone().take_changes())).unwrap();
    assert_eq!(shown(&restored), shown(&store));

    store.replace_mailboxes(HOME, home_listing()).unwrap();
    assert_eq!(shown(&store), before);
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
