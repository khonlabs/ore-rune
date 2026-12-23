use ore_core::{Attachments, RemoteMailboxId, ServerError, SyncScope, SyncState};

use crate::Session;
use crate::imap::testing::gmail::{ALL_MAIL, SPAM, TRASH, in_all_mail, in_spam, in_trash};
use crate::imap::testing::{Held, TestServer, Trouble, note};

fn mailboxes(names: &[&str]) -> Vec<RemoteMailboxId> {
    names.iter().map(|name| RemoteMailboxId::new(*name)).collect()
}

/// Gmail with a note in each place a message can be: the Inbox, labelled Work and Important;
/// archived; sent; trashed, labelled Work; and in Spam.
fn gmail() -> TestServer {
    let server = TestServer::gmail();
    server.add_label("Work");
    server.deliver_labelled(ALL_MAIL, &note(1), &["\\Seen"], &["\\Inbox", "\\Important", "Work"]);
    server.deliver_labelled(ALL_MAIL, &note(2), &["\\Seen", "\\Flagged"], &["\\Starred"]);
    server.deliver_labelled(ALL_MAIL, &note(3), &["\\Seen"], &["\\Sent"]);
    server.deliver_labelled(TRASH, &note(4), &[], &["Work"]);
    server.deliver_labelled(SPAM, &note(5), &[], &[]);
    server
}

#[test]
fn each_message_is_read_once_filed_in_each_mailbox_its_labels_name() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    let taken = held.sync_through(&mut session, &SyncScope::Account);
    assert_eq!(taken.len(), 3, "a folder's batch at a time: All Mail, Trash, then Spam");
    let filed = |reference| held.messages.get(&reference).map(|header| header.mailboxes.clone());
    assert_eq!(filed(in_all_mail(1)), Some(mailboxes(&["INBOX", "[Gmail]/Important", "Work"])));
    assert_eq!(filed(in_all_mail(2)), Some(Vec::new()), "archived, and Starred follows the flag");
    assert_eq!(filed(in_all_mail(3)), Some(mailboxes(&["[Gmail]/Sent Mail"])));
    assert_eq!(filed(in_trash(1)), Some(mailboxes(&["[Gmail]/Trash", "Work"])));
    assert_eq!(filed(in_spam(1)), Some(mailboxes(&["[Gmail]/Spam"])));
    assert_eq!(held.messages.len(), 5);
    let hint = held.messages[&in_all_mail(1)].thread_hint.clone();
    assert_eq!(hint, Some(format!("{:x}", server.thread(ALL_MAIL, 1))), "Gmail's conversation, as its API writes it");
    assert!(taken.iter().all(|changes| changes.scope == SyncScope::Account));
    assert!(taken[2].reached_end);
}

#[test]
fn new_mail_in_any_folder_is_read_by_the_next_sync() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    server.deliver_labelled(ALL_MAIL, &note(6), &[], &["\\Inbox"]);
    server.deliver_labelled(TRASH, &note(7), &[], &[]);
    let changes = held.sync(&mut session, &SyncScope::Account);
    let mut new: Vec<_> = changes.upserts.iter().map(|header| header.subject.clone()).collect();
    new.sort();
    assert_eq!(new, ["Note 6"], "one folder's new mail at a time");
    assert!(changes.more());
    let changes = held.sync(&mut session, &SyncScope::Account);
    assert_eq!(changes.upserts.iter().map(|header| header.subject.as_str()).collect::<Vec<_>>(), ["Note 7"]);
    assert!(!changes.more());
}

#[test]
fn labels_and_flags_changed_elsewhere_are_read_at_the_end_of_a_pass() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    held.sync(&mut session, &SyncScope::Account);
    server.set_labels(ALL_MAIL, 1, &["Work"]);
    server.set_flags(ALL_MAIL, 3, &[]);
    let changes = held.sync(&mut session, &SyncScope::Account);
    assert!(changes.placements.contains(&(in_all_mail(1), mailboxes(&["Work"]))), "archived elsewhere");
    assert!(
        changes
            .flags
            .iter()
            .any(|(reference, flags)| *reference == in_all_mail(3) && !flags.contains(ore_core::Flags::SEEN))
    );
    let unchanged = changes.flags.iter().filter(|(reference, _)| *reference == in_all_mail(2)).count();
    assert_eq!(unchanged, 0, "only what changed since a pass read it is read again");

    held.sync(&mut session, &SyncScope::Account);
    server.take_commands();
    held.sync(&mut session, &SyncScope::Account);
    let commands = server.take_commands();
    assert!(!commands.iter().any(|command| command.starts_with("UID FETCH")), "a quiet account: {commands:?}");
}

#[test]
fn what_gmail_counts_before_it_shows_it_is_read_once_it_does() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    held.sync(&mut session, &SyncScope::Account);
    server.fall_behind(ALL_MAIL);
    server.set_labels(ALL_MAIL, 1, &["Work"]);
    server.deliver_labelled(ALL_MAIL, &note(6), &[], &["\\Inbox"]);
    let changes = held.sync(&mut session, &SyncScope::Account);
    assert!(changes.upserts.is_empty() && changes.placements.is_empty(), "not shown yet: {changes:?}");

    server.catch_up(ALL_MAIL);
    held.sync_through(&mut session, &SyncScope::Account);
    assert_eq!(held.messages[&in_all_mail(1)].mailboxes, mailboxes(&["Work"]), "archived elsewhere");
    assert_eq!(held.messages[&in_all_mail(4)].subject, "Note 6");
}

/// The mailboxes Ore holds the messages `references` names filed in, in turn.
fn filed<const N: usize>(held: &Held, references: [ore_core::RemoteRef; N]) -> [Vec<RemoteMailboxId>; N] {
    references.map(|reference| held.messages[&reference].mailboxes.clone())
}

#[test]
fn a_label_renamed_elsewhere_files_the_mail_it_is_on() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    held.sync(&mut session, &SyncScope::Account);
    server.rename_label("Work", "Projects");
    session.mailboxes().unwrap();
    let changes = held.sync(&mut session, &SyncScope::Account);
    assert!(!changes.reset && changes.upserts.is_empty() && changes.vanished.is_empty(), "{changes:?}");
    let expected = [mailboxes(&["INBOX", "[Gmail]/Important", "Projects"]), mailboxes(&["[Gmail]/Trash", "Projects"])];
    assert_eq!(filed(&held, [in_all_mail(1), in_trash(1)]), expected);

    server.take_commands();
    held.sync(&mut session, &SyncScope::Account);
    assert!(!server.take_commands().iter().any(|command| command.starts_with("UID FETCH")), "read once");
}

#[test]
fn a_label_shown_over_imap_again_files_the_mail_it_is_on() {
    let server = gmail();
    server.hide("Work");
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    held.sync(&mut session, &SyncScope::Account);
    assert_eq!(filed(&held, [in_all_mail(1)]), [mailboxes(&["INBOX", "[Gmail]/Important"])]);
    server.add_label("Work");
    session.mailboxes().unwrap();
    held.sync(&mut session, &SyncScope::Account);
    assert_eq!(filed(&held, [in_all_mail(1)]), [mailboxes(&["INBOX", "[Gmail]/Important", "Work"])]);
}

#[test]
fn mail_of_a_folder_closed_as_a_label_was_renamed_is_filed_once_it_opens() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    held.sync(&mut session, &SyncScope::Account);
    server.break_mailbox(TRASH);
    server.rename_label("Work", "Projects");
    session.mailboxes().unwrap();
    held.sync(&mut session, &SyncScope::Account);
    held.sync(&mut session, &SyncScope::Account);
    server.mend_mailbox(TRASH);
    held.sync(&mut session, &SyncScope::Account);
    assert_eq!(filed(&held, [in_trash(1)]), [mailboxes(&["[Gmail]/Trash", "Projects"])]);
}

#[test]
fn mail_read_past_is_listed_once_gmail_shows_it() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    server.deliver_labelled(TRASH, &note(6), &[], &[]);
    server.trouble(ALL_MAIL, 1, Some(Trouble::Unseen));
    server.trouble(TRASH, 1, Some(Trouble::Unseen));
    held.sync_through(&mut session, &SyncScope::Account);
    assert!(!held.messages.contains_key(&in_all_mail(1)) && !held.messages.contains_key(&in_trash(1)));
    server.trouble(ALL_MAIL, 1, None);
    server.trouble(TRASH, 1, None);
    held.state.let_go.insert(in_trash(1));
    held.state.progress.new_since = Some(held.messages[&in_all_mail(2)].received);
    let changes = held.sync(&mut session, &SyncScope::Account);
    let listed: Vec<_> = changes.upserts.iter().map(|header| &header.reference).collect();
    assert_eq!(listed, [&in_all_mail(1)], "what was deleted for good here stays gone");
    assert_eq!(changes.came, Some(Vec::new()), "there before the account was first read");
}

#[test]
fn messages_gone_from_their_folder_vanish() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    server.expunge(ALL_MAIL, 2);
    server.expunge(TRASH, 1);
    let changes = held.sync(&mut session, &SyncScope::Account);
    assert_eq!(changes.vanished, [in_all_mail(2), in_trash(1)]);
}

#[test]
fn a_folder_numbered_afresh_is_read_anew_the_names_it_had_gone() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    server.renumber(TRASH);
    let changes = held.sync(&mut session, &SyncScope::Account);
    assert!(!changes.reset, "the rest of the account is kept");
    assert_eq!(changes.vanished, [in_trash(1)]);
    let renamed = crate::imap::testing::named(TRASH, server.validity(TRASH), 1);
    assert_eq!(changes.upserts.iter().map(|header| header.reference.clone()).collect::<Vec<_>>(), [renamed]);
    assert_eq!(held.messages.len(), 5);
}

#[test]
fn a_folder_gmail_wont_open_leaves_the_rest_read_and_its_own_mail_as_it_was() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    server.break_mailbox(TRASH);
    server.break_mailbox(SPAM);
    server.deliver_labelled(ALL_MAIL, &note(6), &[], &["\\Inbox"]);
    server.deliver_labelled(TRASH, &note(7), &[], &[]);
    server.expunge(ALL_MAIL, 2);
    let taken = held.sync_through(&mut session, &SyncScope::Account);
    assert_eq!(taken.last().unwrap().vanished, [in_all_mail(2)], "what Trash and Spam hold isn't known to be gone");
    let mut subjects = held.subjects();
    subjects.sort();
    assert_eq!(subjects, ["Note 1", "Note 3", "Note 4", "Note 5", "Note 6"]);

    server.mend_mailbox(TRASH);
    server.mend_mailbox(SPAM);
    let taken = held.sync_through(&mut session, &SyncScope::Account);
    let listed: Vec<&str> =
        taken.iter().flat_map(|changes| &changes.upserts).map(|header| header.subject.as_str()).collect();
    assert_eq!(listed, ["Note 7"], "read on from where it was read to");
    assert!(taken.iter().all(|changes| changes.vanished.is_empty()));
}

#[test]
fn a_folder_gmail_can_t_open_for_now_leaves_the_rest_read_too() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    server.deliver_labelled(ALL_MAIL, &note(6), &[], &["\\Inbox"]);
    server.turn_down("SELECT \"[Gmail]/Trash\"", &["NO System Error (Failure)"]);
    let changes = held.sync(&mut session, &SyncScope::Account);
    assert_eq!(changes.upserts.iter().map(|header| header.subject.as_str()).collect::<Vec<_>>(), ["Note 6"]);
    assert!(changes.vanished.is_empty(), "what Trash holds isn't known to be gone");

    server.turn_down("SELECT \"[Gmail]/Trash\"", &["* BYE Temporary System Error", "NO System Error (Failure)"]);
    server.deliver_labelled(ALL_MAIL, &note(7), &[], &["\\Inbox"]);
    let changes = held.sync(&mut session, &SyncScope::Account);
    assert_eq!(changes.upserts.len(), 1, "read on a new connection, the one that said goodbye gone");
    assert_eq!(server.connections(), 2);
}

#[test]
fn a_folder_never_read_yet_is_read_once_gmail_opens_it() {
    let server = gmail();
    server.break_mailbox(SPAM);
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    assert_eq!(held.messages.len(), 4);
    server.mend_mailbox(SPAM);
    held.sync_through(&mut session, &SyncScope::Account);
    assert!(held.messages.contains_key(&in_spam(1)));
}

#[test]
fn an_account_whose_all_mail_wont_open_isnt_read() {
    let server = gmail();
    server.break_mailbox(ALL_MAIL);
    let synced = server.gmail_session().sync(&SyncScope::Account, &SyncState::default());
    assert!(matches!(synced, Err(ServerError::Refused(_))), "{synced:?}");
}

#[test]
fn a_message_whose_structure_cant_be_read_is_listed_with_its_labels() {
    let server = gmail();
    server.garble_structure(ALL_MAIL, 1);
    let mut held = Held::default();
    held.sync_through(&mut server.gmail_session(), &SyncScope::Account);
    let listed = &held.messages[&in_all_mail(1)];
    assert_eq!(listed.mailboxes, mailboxes(&["INBOX", "[Gmail]/Important", "Work"]));
    assert_eq!(listed.thread_hint, Some(format!("{:x}", server.thread(ALL_MAIL, 1))));
    assert_eq!(listed.attachments, Attachments::Unlisted { files: false });
    assert_eq!(held.messages.len(), 5);
}

#[test]
fn a_label_gmail_hides_from_imap_is_passed_over_after_listing_the_folders_again_once() {
    let server = gmail();
    let mut session = server.gmail_session();
    session.mailboxes().unwrap();
    server.deliver_labelled(ALL_MAIL, &note(6), &[], &["\\Inbox", "Hidden"]);
    server.add_label("Later");
    server.deliver_labelled(ALL_MAIL, &note(7), &[], &["Later"]);
    server.take_commands();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    let lists = server.take_commands().iter().filter(|command| command.starts_with("LIST")).count();
    assert_eq!(lists, 1, "listed again once, for both");
    assert_eq!(held.messages[&in_all_mail(4)].mailboxes, mailboxes(&["INBOX"]));
    assert_eq!(held.messages[&in_all_mail(5)].mailboxes, mailboxes(&["Later"]), "a label new since is learnt");

    server.deliver_labelled(ALL_MAIL, &note(8), &[], &["Hidden"]);
    held.sync_through(&mut session, &SyncScope::Account);
    let lists = server.take_commands().iter().filter(|command| command.starts_with("LIST")).count();
    assert_eq!(lists, 0, "a label hidden from IMAP isn't asked about again");
}

#[test]
fn older_mail_is_read_back_from_all_mail_first() {
    let server = TestServer::gmail();
    for n in 1..=203 {
        server.deliver_labelled(ALL_MAIL, &note(n), &[], &[]);
    }
    server.deliver_labelled(TRASH, &note(300), &[], &[]);
    let mut session = server.gmail_session();
    let mut held = Held::default();
    let taken = held.sync_through(&mut session, &SyncScope::Account);
    assert!(!taken.last().unwrap().reached_end, "the first read lists All Mail's newest");
    assert_eq!(held.messages.len(), 201);
    let older = held.older(&mut session, &SyncScope::Account);
    let mut subjects: Vec<_> = older.upserts.iter().map(|header| header.subject.clone()).collect();
    subjects.sort();
    assert_eq!(subjects, ["Note 1", "Note 2", "Note 3"]);
    assert!(older.reached_end);
    assert_eq!(held.messages.len(), 204);
}

#[test]
fn messages_read_again_are_listed_with_their_labels_or_vanish() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    server.set_labels(ALL_MAIL, 3, &["\\Sent", "Work"]);
    server.expunge(SPAM, 1);
    let sets = session.refetch(&[in_all_mail(3), in_spam(1), ore_core::RemoteRef::new("garbled")]).unwrap();
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0].scope, SyncScope::Account);
    assert_eq!(sets[0].upserts.len(), 1);
    assert_eq!(sets[0].upserts[0].mailboxes, mailboxes(&["[Gmail]/Sent Mail", "Work"]));
    let mut vanished = sets[0].vanished.clone();
    vanished.sort();
    assert_eq!(vanished, [in_spam(1), ore_core::RemoteRef::new("garbled")]);
}

#[test]
fn messages_of_a_folder_gmail_fails_to_read_dont_vanish() {
    let server = gmail();
    let mut session = server.gmail_session();
    session.mailboxes().unwrap();
    server.break_mailbox(ALL_MAIL);
    let refetched = session.refetch(&[in_all_mail(3)]);
    assert!(matches!(refetched, Err(ore_core::ServerError::Refused(_))), "{refetched:?}");
}

#[test]
fn a_message_gmail_has_and_wont_say_what_it_is_doesnt_vanish() {
    let server = gmail();
    let mut session = server.gmail_session();
    session.mailboxes().unwrap();
    server.trouble(ALL_MAIL, 3, Some(Trouble::Refused));
    let refetched = session.refetch(&[in_all_mail(2), in_all_mail(3)]);
    assert!(matches!(refetched, Err(ServerError::Refused(_))), "{refetched:?}");
    let sets = session.refetch(&[in_all_mail(2)]).unwrap();
    assert_eq!((sets[0].upserts.len(), sets[0].vanished.len()), (1, 0));
}
