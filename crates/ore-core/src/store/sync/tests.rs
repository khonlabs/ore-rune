use std::collections::HashSet;

use jiff::Timestamp;

use crate::{
    Account, AccountId, Address, Applied, Attachment, Attachments, Behind, Body, Call, Change, ChangeSet, Directory,
    Draft, DraftId, DraftVersion, Flags, Header, MailStore, MailboxId, MailboxRole, MessageId, NewMessage,
    Organization, Progress, Provider, Reading, RemoteMailbox, RemoteMailboxId, RemoteRef, Scope, ServerCopy,
    StoreError, SyncCursor, SyncScope, SyncState, TakenUp, Work,
};

use crate::fixture;
use crate::store::tests::{open_from, saved};

/// An account of IMAP folders.
pub(in crate::store) const HOME: AccountId = AccountId(1);
/// An account of Gmail labels.
pub(in crate::store) const WORK: AccountId = AccountId(2);

pub(in crate::store) fn name(remote: &str) -> RemoteMailboxId {
    RemoteMailboxId::new(remote)
}

pub(in crate::store) fn reference(remote: &str) -> RemoteRef {
    RemoteRef::new(remote)
}

pub(in crate::store) fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_796_428_800 + seconds).unwrap()
}

/// The folders HOME's server lists.
pub(in crate::store) fn home_listing() -> Vec<RemoteMailbox> {
    vec![
        RemoteMailbox::new(name("INBOX"), MailboxRole::Inbox, "INBOX"),
        RemoteMailbox::new(name("Archive"), MailboxRole::Archive, "Archive"),
        RemoteMailbox::new(name("Drafts"), MailboxRole::Drafts, "Drafts"),
        RemoteMailbox::new(name("Junk"), MailboxRole::Junk, "Junk"),
        RemoteMailbox::new(name("Trash"), MailboxRole::Trash, "Trash"),
        RemoteMailbox::new(name("Projects"), MailboxRole::Custom, "Projects"),
    ]
}

/// The labels WORK's server lists.
pub(in crate::store) fn work_listing() -> Vec<RemoteMailbox> {
    vec![
        RemoteMailbox::new(name("INBOX"), MailboxRole::Inbox, "INBOX"),
        RemoteMailbox::new(name("STARRED"), MailboxRole::Flagged, "STARRED"),
        RemoteMailbox::new(name("SPAM"), MailboxRole::Junk, "SPAM"),
        RemoteMailbox::new(name("TRASH"), MailboxRole::Trash, "TRASH"),
        RemoteMailbox::new(name("Label_1"), MailboxRole::Custom, "Design"),
        RemoteMailbox::new(name("Label_2"), MailboxRole::Custom, "Travel"),
    ]
}

/// Both accounts as their servers first list them, with nothing in them.
pub(in crate::store) fn listed() -> MailStore {
    let mut store = MailStore::new();
    store
        .add_account(Account::new(HOME, Provider::Imap(crate::fixture::servers()), "me@home.example", "Me"), Vec::new())
        .unwrap();
    store.replace_mailboxes(HOME, home_listing()).unwrap();
    let work = Account::new(WORK, Provider::Gmail, "me@work.example", "Me").with_organization(Organization::Labels);
    store.add_account(work, Vec::new()).unwrap();
    store.replace_mailboxes(WORK, work_listing()).unwrap();
    store
}

/// [`listed`], with nothing to save.
pub(in crate::store) fn store() -> MailStore {
    let mut store = listed();
    store.take_changes();
    store
}

pub(in crate::store) fn mailbox(store: &MailStore, account: AccountId, remote: &str) -> MailboxId {
    store.mailbox_named(account, &name(remote)).unwrap().id
}

/// A message its server calls `remote`, filed in `mailboxes`, which came `seconds` in.
pub(in crate::store) fn header(remote: &str, mailboxes: &[&str], seconds: i64) -> Header {
    Header {
        reference: reference(remote),
        mailboxes: mailboxes.iter().map(|m| name(m)).collect(),
        from: Address::new("Ploy", "ploy@example.com"),
        to: vec![Address::new("Me", "me@home.example")],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: Vec::new(),
        subject: format!("Message at {seconds}"),
        preview: format!("What {remote} says"),
        received: at(seconds),
        flags: Flags::empty(),
        message_id: Some(format!("<{remote}@example.com>")),
        original_message_id: None,
        in_reply_to: None,
        references: Vec::new(),
        thread_hint: None,
        size: None,
        attachments: Attachments::default(),
        draft_id: None,
        version: None,
        revised: false,
        list_id: None,
        category: crate::Category::Primary,
    }
}

pub(in crate::store) fn upserts(scope: SyncScope, upserts: Vec<Header>) -> ChangeSet {
    ChangeSet { upserts, ..ChangeSet::new(scope) }
}

pub(in crate::store) fn inbox() -> SyncScope {
    SyncScope::Mailbox(name("INBOX"))
}

/// `remote`'s message in `account`.
pub(in crate::store) fn named(store: &MailStore, account: AccountId, remote: &str) -> MessageId {
    store.message_named(account, &reference(remote)).unwrap()
}

pub(in crate::store) fn cursor(at: &str) -> Option<SyncCursor> {
    Some(SyncCursor::new(at))
}

#[test]
fn a_change_set_brings_mail_filed_where_its_server_files_it() {
    let mut store = store();
    let changes = upserts(inbox(), vec![header("1", &["INBOX"], 10), header("2", &["Projects"], 20)]);
    let applied = store.apply_changes(HOME, changes).unwrap();

    let (one, two) = (named(&store, HOME, "1"), named(&store, HOME, "2"));
    assert_eq!(applied.inserted, vec![one, two], "in the order the server gave them");
    let inbox = mailbox(&store, HOME, "INBOX");
    assert_eq!(store.messages_in(Scope::Mailbox(inbox)), [one]);
    assert_eq!(store.messages_in(Scope::Mailbox(mailbox(&store, HOME, "Projects"))), [two]);
    let message = store.message(one).unwrap();
    assert_eq!(message.message_id.as_deref(), Some("1@example.com"), "kept as every Message-ID is");
    assert_eq!(message.preview, "What 1 says");
    assert_eq!(
        store.server_copy(one),
        Some(&ServerCopy {
            reference: Some(reference("1")),
            mailboxes: [inbox].into(),
            flags: Flags::empty(),
            wording: None,
            version: None
        })
    );
}

#[test]
fn a_message_already_here_keeps_its_place_while_its_flags_filing_and_preview_change() {
    let mut store = store();
    store.apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 10)])).unwrap();
    let id = named(&store, HOME, "1");

    let again = Header {
        flags: Flags::SEEN | Flags::FLAGGED,
        preview: "A better start".to_owned(),
        mailboxes: vec![name("Archive")],
        ..header("1", &[], 10)
    };
    let applied = store.apply_changes(HOME, upserts(inbox(), vec![again])).unwrap();

    assert!(applied.inserted.is_empty(), "nothing new");
    assert_eq!(named(&store, HOME, "1"), id, "the same message");
    let message = store.message(id).unwrap();
    let archive = mailbox(&store, HOME, "Archive");
    assert_eq!((&*message.mailboxes, message.flags), (&[archive][..], Flags::SEEN | Flags::FLAGGED));
    assert_eq!(message.preview, "A better start");
    let copy = store.server_copy(id).unwrap();
    assert_eq!((&*copy.mailboxes, copy.flags), (&[archive][..], Flags::SEEN | Flags::FLAGGED));
}

#[test]
fn what_a_server_keeps_no_mark_of_stays_marked_whichever_way_it_says_how_a_message_is_flagged() {
    let mut store = store();
    let outlook = AccountId(3);
    let account = Account::new(outlook, Provider::Microsoft(Directory::Personal), "me@outlook.com", "Me");
    store.add_account(account, Vec::new()).unwrap();
    store.replace_mailboxes(outlook, home_listing()).unwrap();
    let scope = |account| if account == WORK { SyncScope::Account } else { inbox() };
    let empty = |account| ChangeSet::new(scope(account));
    let answered = Change { set: Flags::ANSWERED | Flags::SEEN, clear: Flags::empty(), refile: None };
    let flagged = || Header { flags: Flags::FLAGGED, ..header("1", &["INBOX"], 10) };
    let unread = Change { set: Flags::FLAGGED, clear: Flags::SEEN, refile: None };
    let flags = |store: &MailStore, account| store.message(named(store, account, "1")).unwrap().flags;

    for account in [HOME, WORK, outlook] {
        let words = [
            ("listed", upserts(scope(account), vec![flagged()])),
            ("its flags", ChangeSet { flags: vec![(reference("1"), Flags::FLAGGED)], ..empty(account) }),
            ("what changed", ChangeSet { changed: vec![(reference("1"), unread.clone())], ..empty(account) }),
        ];
        for (way, said) in words {
            store.apply_changes(account, upserts(scope(account), vec![header("1", &["INBOX"], 10)])).unwrap();
            let changed = vec![(reference("1"), answered.clone())];
            store.apply_changes(account, ChangeSet { changed, ..empty(account) }).unwrap();
            store.apply_changes(account, said).unwrap();
            // IMAP says it of a message where it says its flags, so there it isn't any more.
            let is_said = account == HOME && way != "what changed";
            let kept = if is_said { Flags::empty() } else { Flags::ANSWERED };
            assert_eq!(flags(&store, account), Flags::FLAGGED | kept, "{account:?}: {way}");
        }
    }
}

#[test]
fn a_message_kept_before_sizes_were_learns_its_size_when_listed_again() {
    let mut store = store();
    store.apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 10)])).unwrap();
    let id = named(&store, HOME, "1");
    assert_eq!(store.message(id).unwrap().size, None);

    let weighed = Header { size: Some(2_048), ..header("1", &["INBOX"], 10) };
    store.apply_changes(HOME, upserts(inbox(), vec![weighed])).unwrap();
    assert_eq!((named(&store, HOME, "1"), store.message(id).unwrap().size), (id, Some(2_048)));
    assert!(store.take_changes().messages().any(|m| m.id == id && m.size == Some(2_048)), "and kept on disk");

    // A server that doesn't say leaves what another said.
    store.apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 10)])).unwrap();
    assert_eq!(store.message(id).unwrap().size, Some(2_048));
}

#[test]
fn a_message_kept_with_a_blank_for_what_it_answers_is_itself_when_listed_again() {
    let mut store = listed();
    let blank = Header { in_reply_to: Some(" ".to_owned()), ..header("1", &["INBOX"], 10) };
    store.apply_changes(HOME, upserts(inbox(), vec![blank.clone()])).unwrap();
    let id = named(&store, HOME, "1");
    let mut kept = saved(&store.take_changes());
    kept.messages[0].message.in_reply_to = Some(" ".into());

    let mut reopened = open_from(kept).unwrap();
    reopened.apply_changes(HOME, upserts(inbox(), vec![blank])).unwrap();
    assert_eq!(named(&reopened, HOME, "1"), id);
}

#[test]
fn a_message_that_says_something_else_takes_the_old_ones_place() {
    let mut store = store();
    store.apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 10)])).unwrap();
    let old = named(&store, HOME, "1");

    let edited = Header { subject: "Edited on the server".to_owned(), ..header("1", &["INBOX"], 10) };
    let applied = store.apply_changes(HOME, upserts(inbox(), vec![edited])).unwrap();

    let new = named(&store, HOME, "1");
    assert_ne!(new, old);
    assert!(store.message(old).is_none() && store.server_copy(old).is_none());
    assert_eq!(store.message(new).unwrap().subject, "Edited on the server");
    assert_eq!(
        applied,
        Applied { inserted: vec![new], arrived: Vec::new() },
        "its body is to come, but it isn't new mail"
    );
    let changes = store.take_changes();
    assert_eq!(changes.removed().collect::<Vec<_>>(), vec![old], "its body goes with it");
}

#[test]
fn flags_and_placements_restate_the_messages_here_and_pass_over_the_rest() {
    let mut store = store();
    store.apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 10)])).unwrap();
    let id = named(&store, HOME, "1");
    let revision = store.revision();

    let changes = ChangeSet {
        flags: vec![(reference("1"), Flags::SEEN), (reference("unseen"), Flags::FLAGGED)],
        placements: vec![(reference("1"), vec![name("Projects"), name("Projects")]), (reference("unseen"), Vec::new())],
        ..ChangeSet::new(inbox())
    };
    let applied = store.apply_changes(HOME, changes).unwrap();

    assert!(applied.inserted.is_empty(), "a message not here comes whole, or not at all");
    let projects = mailbox(&store, HOME, "Projects");
    let message = store.message(id).unwrap();
    assert_eq!((&*message.mailboxes, message.flags), (&[projects][..], Flags::SEEN));
    assert_eq!(*store.server_copy(id).unwrap().mailboxes, [projects]);
    assert_eq!(store.unread_count(Scope::Mailbox(projects)), 0);
    assert!(store.revision() > revision);
}

#[test]
fn a_message_the_server_no_longer_has_goes_whatever_else_names_it() {
    let mut store = store();
    store.apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 10)])).unwrap();
    let old = named(&store, HOME, "1");

    let changes = ChangeSet {
        upserts: vec![header("2", &["INBOX"], 20)],
        flags: vec![(reference("1"), Flags::SEEN)],
        vanished: vec![reference("1"), reference("2"), reference("never here")],
        ..ChangeSet::new(inbox())
    };
    let applied = store.apply_changes(HOME, changes).unwrap();

    assert!(applied.inserted.is_empty(), "what came and went at once isn't there to tell of");
    assert!(store.message(old).is_none());
    assert!(store.message_named(HOME, &reference("1")).is_none());
    assert!(store.message_named(HOME, &reference("2")).is_none());
    assert!(store.messages_in(Scope::AllInboxes).is_empty());
}

/// As a move whose answer never came leaves it: the server has the message under a name it couldn't
/// tell, and none under the one Ore knows.
#[test]
fn a_message_the_server_renamed_is_itself_still() {
    let mut store = store();
    let held = |remote| Header { message_id: Some("<note@example.com>".to_owned()), ..header(remote, &["INBOX"], 10) };
    let first =
        ChangeSet { cursor: cursor("1"), ..upserts(inbox(), vec![held("old"), header("other", &["INBOX"], 20)]) };
    store.apply_changes(HOME, first).unwrap();
    let id = named(&store, HOME, "old");
    let other = named(&store, HOME, "other");

    let renamed = ChangeSet {
        upserts: vec![Header { flags: Flags::SEEN, ..held("new") }, held("copy")],
        vanished: vec![reference("old"), reference("other")],
        cursor: cursor("2"),
        ..ChangeSet::new(inbox())
    };
    let applied = store.apply_changes(HOME, renamed).unwrap();
    assert_eq!(named(&store, HOME, "new"), id);
    assert_eq!(store.message_named(HOME, &reference("old")), None);
    assert!(store.message(id).unwrap().is_read(), "as the server has it now");
    let copy = named(&store, HOME, "copy");
    assert_eq!((applied.inserted, applied.arrived), (vec![copy], vec![copy]), "a copy beside it is its own");
    assert!(store.message(other).is_none(), "one that says something else is gone");
}

#[test]
fn a_change_set_naming_a_mailbox_its_server_hasnt_listed_changes_nothing() {
    let mut store = store();
    store.apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 10)])).unwrap();
    store.take_changes();
    let revision = store.revision();
    let unlisted = StoreError::UnknownRemoteMailbox { account: HOME, mailbox: name("Elsewhere") };

    let upsert = ChangeSet {
        flags: vec![(reference("1"), Flags::SEEN)],
        cursor: cursor("2"),
        ..upserts(inbox(), vec![header("2", &["INBOX"], 20), header("3", &["Elsewhere"], 30)])
    };
    assert_eq!(store.apply_changes(HOME, upsert), Err(unlisted.clone()));
    let placement =
        ChangeSet { placements: vec![(reference("1"), vec![name("Elsewhere")])], ..ChangeSet::new(inbox()) };
    assert_eq!(store.apply_changes(HOME, placement), Err(unlisted.clone()));
    let scope = ChangeSet::new(SyncScope::Mailbox(name("Elsewhere")));
    assert_eq!(store.apply_changes(HOME, scope), Err(unlisted));
    assert_eq!(
        store.apply_changes(AccountId(9), ChangeSet::new(inbox())),
        Err(StoreError::UnknownAccount(AccountId(9)))
    );

    assert_eq!(store.revision(), revision);
    assert!(store.take_changes().is_empty());
    assert!(store.message_named(HOME, &reference("2")).is_none());
    assert_eq!(store.sync_state(HOME, &inbox()).progress, Progress::default());
}

#[test]
fn nothing_is_filed_where_contents_follow_from_the_rest() {
    let mut store = store();
    let starred = Header { flags: Flags::FLAGGED, ..header("m1", &["INBOX", "STARRED", "Label_1"], 10) };
    store.apply_changes(WORK, upserts(SyncScope::Account, vec![starred])).unwrap();

    let id = named(&store, WORK, "m1");
    let filed = [mailbox(&store, WORK, "INBOX"), mailbox(&store, WORK, "Label_1")];
    assert_eq!(*store.message(id).unwrap().mailboxes, filed);
    assert_eq!(*store.server_copy(id).unwrap().mailboxes, filed);
    let flagged = Scope::Mailbox(mailbox(&store, WORK, "STARRED"));
    assert_eq!(store.messages_in(flagged), [id], "the flag says what Starred holds");
}

#[test]
fn a_cursor_moves_with_its_changes_and_stays_where_none_is_given() {
    let mut store = store();
    let first = ChangeSet {
        cursor: cursor("A"),
        reading: Reading::On { more: true },
        ..upserts(inbox(), vec![header("1", &["INBOX"], 10)])
    };
    store.apply_changes(HOME, first).unwrap();
    let progress = Progress { cursor: cursor("A"), reached_end: false, read_to: Some(at(10)), new_since: None };
    assert_eq!(store.sync_state(HOME, &inbox()).progress, progress);

    store.apply_changes(HOME, ChangeSet { reached_end: true, ..ChangeSet::new(inbox()) }).unwrap();
    let progress = Progress { cursor: cursor("A"), reached_end: true, read_to: Some(at(10)), new_since: None };
    assert_eq!(store.sync_state(HOME, &inbox()).progress, progress, "read no further, so not up to the present");

    store.apply_changes(HOME, ChangeSet { cursor: cursor("B"), ..ChangeSet::new(inbox()) }).unwrap();
    let progress = Progress { cursor: cursor("B"), reached_end: true, read_to: Some(at(10)), new_since: Some(at(10)) };
    assert_eq!(store.sync_state(HOME, &inbox()).progress, progress, "the oldest message stays found");
    store.take_changes();

    store.apply_changes(HOME, ChangeSet::new(inbox())).unwrap();
    assert!(store.take_changes().is_empty(), "nothing new read, nothing to save");
    let archive = SyncScope::Mailbox(name("Archive"));
    assert_eq!(store.sync_state(HOME, &archive).progress, Progress::default(), "each scope is read apart");
}

/// `remotes` read on in HOME's Inbox to `at`, `more` to come: what applying them did.
fn read_on(store: &mut MailStore, remotes: &[&str], at: &str, more: bool) -> Applied {
    let headers = remotes.iter().map(|remote| header(remote, &["INBOX"], 10)).collect();
    let changes = ChangeSet { cursor: cursor(at), reading: Reading::On { more }, ..upserts(inbox(), headers) };
    store.apply_changes(HOME, changes).unwrap()
}

/// `remotes` read back in HOME's Inbox to `at`: what applying them did.
fn read_back(store: &mut MailStore, remotes: &[&str], at: &str, reached_end: bool) -> Applied {
    let headers = remotes.iter().map(|remote| header(remote, &["INBOX"], 1)).collect();
    let changes = ChangeSet { cursor: cursor(at), reached_end, upserts: headers, ..ChangeSet::older(inbox()) };
    store.apply_changes(HOME, changes).unwrap()
}

#[test]
fn older_mail_read_back_was_there_all_along_and_leaves_how_far_on_the_scope_was_read() {
    let mut store = store();
    read_on(&mut store, &["5", "6"], "A", true);
    let applied = read_back(&mut store, &["1", "2"], "A-older", false);
    assert_eq!(applied.inserted.len(), 2);
    assert!(applied.arrived.is_empty());
    let progress = Progress { cursor: cursor("A-older"), reached_end: false, read_to: Some(at(1)), new_since: None };
    assert_eq!(store.sync_state(HOME, &inbox()).progress, progress, "the first read hasn't reached the present yet");

    read_on(&mut store, &["7"], "B", false);
    let applied = read_back(&mut store, &["0"], "B-oldest", true);
    assert!(applied.arrived.is_empty(), "older mail never arrives, however far on its scope was read");
    let progress =
        Progress { cursor: cursor("B-oldest"), reached_end: true, read_to: Some(at(1)), new_since: Some(at(10)) };
    assert_eq!(store.sync_state(HOME, &inbox()).progress, progress);
    assert_eq!(read_on(&mut store, &["8"], "C", false).arrived.len(), 1, "mail read on still arrives");
}

#[test]
fn older_mail_is_kept_by_the_scopes_read_and_not_yet_back_to_their_oldest_that_a_list_shows() {
    let mut store = store();
    let older = |store: &MailStore, scope| -> Vec<(AccountId, SyncScope)> {
        store.older_mail(scope).into_iter().map(|behind| (behind.account, behind.scope)).collect()
    };
    assert!(older(&store, Scope::AllMail).is_empty(), "nothing read yet");

    read_on(&mut store, &["1"], "A", false);
    let archive = SyncScope::Mailbox(name("Archive"));
    let trash = SyncScope::Mailbox(name("Trash"));
    for (scope, remote) in [(&archive, "Archive"), (&trash, "Trash")] {
        let changes = ChangeSet { cursor: cursor("A"), ..upserts(scope.clone(), vec![header(remote, &[remote], 1)]) };
        store.apply_changes(HOME, changes).unwrap();
    }
    store.apply_changes(WORK, ChangeSet { cursor: cursor("W"), ..ChangeSet::new(SyncScope::Account) }).unwrap();

    let work = (WORK, SyncScope::Account);
    let work_inbox = (WORK, inbox());
    assert_eq!(older(&store, Scope::AllInboxes), [(HOME, inbox()), work_inbox.clone()], "a label by itself");
    assert_eq!(older(&store, Scope::AllMail), [(HOME, archive.clone()), (HOME, inbox()), work.clone()]);
    assert_eq!(older(&store, Scope::AllSent), [work], "neither server lists a Sent: no label to read back by itself");
    assert!(older(&store, Scope::Flagged).is_empty());
    assert_eq!(older(&store, Scope::Mailbox(mailbox(&store, HOME, "Trash"))), [(HOME, trash)]);
    assert_eq!(
        older(&store, Scope::Mailbox(mailbox(&store, WORK, "Label_1"))),
        [(WORK, SyncScope::Mailbox(name("Label_1")))]
    );
    assert!(older(&store, Scope::Mailbox(mailbox(&store, WORK, "STARRED"))).is_empty());
    assert!(older(&store, Scope::Mailbox(mailbox(&store, HOME, "Projects"))).is_empty(), "not read yet");

    read_back(&mut store, &["0"], "A-oldest", true);
    assert_eq!(older(&store, Scope::AllInboxes), [work_inbox], "back to its oldest message");
}

/// `scope` read back on WORK, of labels, by the messages `came` says: each under Label_1.
fn label_read_back(store: &mut MailStore, scope: SyncScope, came: &[(&str, i64)], reached_end: bool) {
    let headers = came.iter().map(|(remote, seconds)| header(remote, &["Label_1"], *seconds)).collect();
    let changes = ChangeSet { cursor: cursor("back"), reached_end, upserts: headers, ..ChangeSet::older(scope) };
    store.apply_changes(WORK, changes).unwrap();
}

#[test]
fn a_label_is_read_back_by_itself_and_leaves_the_account_where_it_was() {
    let mut store = store();
    let first = upserts(SyncScope::Account, vec![header("9", &["INBOX"], 90)]);
    store.apply_changes(WORK, ChangeSet { cursor: cursor("W"), ..first }).unwrap();
    let label = SyncScope::Mailbox(name("Label_1"));
    let shown = Scope::Mailbox(mailbox(&store, WORK, "Label_1"));
    let behind =
        |scope: &SyncScope, seconds| Behind { account: WORK, scope: scope.clone(), read_to: Some(at(seconds)) };
    assert_eq!(store.older_mail(shown), [behind(&label, 90)], "read with the account so far");

    label_read_back(&mut store, label.clone(), &[("3", 30), ("2", 20), ("1", 10)], false);
    assert_eq!(store.older_mail(shown), [behind(&label, 20)]);
    assert_eq!(store.older_mail(Scope::AllMail), [behind(&SyncScope::Account, 90)], "the rest is read no further");
    let known = store.sync_state(WORK, &label).known;
    assert!(known.contains(&reference("1")) && known.contains(&reference("9")), "by its names in the account");

    // The account, read back past it, brings the label's too.
    label_read_back(&mut store, SyncScope::Account, &[("0", 5)], false);
    assert_eq!(store.older_mail(shown), [behind(&label, 5)]);

    label_read_back(&mut store, label, &[], true);
    assert!(store.older_mail(shown).is_empty(), "back to its oldest message");
    assert_eq!(store.older_mail(Scope::AllMail).len(), 1);
}

#[test]
fn how_far_back_a_scope_was_read_is_no_further_than_most_of_a_batch_says() {
    let mut store = store();
    // A message of years ago moved here lately stands among the newest.
    let read = |remote: &str, seconds| header(remote, &["INBOX"], seconds);
    let first = upserts(inbox(), vec![read("9", 90), read("8", -90_000_000), read("7", 80)]);
    store.apply_changes(HOME, ChangeSet { cursor: cursor("A"), ..first }).unwrap();
    let read_to = |store: &MailStore| store.sync_state(HOME, &inbox()).progress.read_to;
    assert_eq!(read_to(&store), Some(at(80)));

    // Read up to the present once, what comes after says nothing of old mail.
    let on = upserts(inbox(), vec![read("10", 10)]);
    store.apply_changes(HOME, ChangeSet { cursor: cursor("B"), ..on }).unwrap();
    assert_eq!(read_to(&store), Some(at(80)));

    let behind = store.older_mail(Scope::AllInboxes).remove(0);
    assert!(behind.is_short_of(Some(at(79))) && behind.is_short_of(None));
    assert!(!behind.is_short_of(Some(at(80))));
}

#[test]
fn mail_arrives_once_its_scope_has_been_read_up_to_the_present() {
    let mut store = store();
    for (remotes, at, more) in [(["1", "2"], "A", true), (["3", "4"], "B", false)] {
        let applied = read_on(&mut store, &remotes, at, more);
        assert_eq!(applied.inserted.len(), 2);
        assert!(applied.arrived.is_empty(), "the first read reads what was there already");
    }

    for (remotes, at, more) in [(["5", "6"], "C", true), (["7", "8"], "D", false)] {
        let applied = read_on(&mut store, &remotes, at, more);
        assert_eq!(applied.arrived, applied.inserted, "each change set of a read after it");
        assert_eq!(applied.arrived.len(), 2);
    }
    let again = read_on(&mut store, &["8"], "E", false);
    assert!(again.inserted.is_empty() && again.arrived.is_empty(), "a message already here doesn't arrive again");
}

#[test]
fn a_first_read_cut_short_brings_no_arrivals_when_it_goes_on() {
    let mut store = store();
    read_on(&mut store, &["1", "2"], "A", true);
    // The pass failed, or Ore quit: the next reads on from where the first left off.
    assert!(read_on(&mut store, &["3"], "B", true).arrived.is_empty());
    assert!(read_on(&mut store, &["4"], "C", false).arrived.is_empty());
    assert_eq!(read_on(&mut store, &["5"], "D", false).arrived.len(), 1);
}

#[test]
fn neither_a_reset_nor_a_read_back_brings_arrivals() {
    let mut store = store();
    read_on(&mut store, &["1"], "A", false);

    let back = upserts(inbox(), vec![header("2", &["INBOX"], 10)]);
    let applied = store.apply_changes(HOME, back).unwrap();
    assert_eq!(applied.inserted.len(), 1);
    assert!(applied.arrived.is_empty(), "read back, without moving the cursor on");

    let reset = ChangeSet { reset: true, cursor: cursor("X"), ..upserts(inbox(), vec![header("3", &["INBOX"], 10)]) };
    let applied = store.apply_changes(HOME, reset).unwrap();
    assert_eq!(applied.inserted.len(), 1);
    assert!(applied.arrived.is_empty(), "a reset reads its scope anew");
    assert_eq!(read_on(&mut store, &["4"], "Y", false).arrived.len(), 1, "read up to the present again");
}

#[test]
fn only_what_a_server_says_came_arrives_and_what_ore_found_first_once_it_says_so() {
    let mut store = store();
    let read = |came: &[&str], headers: Vec<Header>| ChangeSet {
        came: Some(came.iter().map(|remote| reference(remote)).collect()),
        cursor: cursor("A"),
        ..upserts(SyncScope::Account, headers)
    };
    let mail = |remote| header(remote, &["INBOX"], 5);
    store.apply_changes(WORK, read(&[], vec![])).unwrap();

    let applied = store.apply_changes(WORK, read(&["new"], vec![mail("new"), mail("put back")])).unwrap();
    assert_eq!(applied.inserted.len(), 2);
    assert_eq!(applied.arrived, [named(&store, WORK, "new")], "old mail put back in the Inbox elsewhere didn't come");

    // Opening its conversation brought one before sync read that it came.
    store.apply_changes(WORK, upserts(SyncScope::Account, vec![mail("found")])).unwrap();
    let applied = store.apply_changes(WORK, read(&["found", "new"], vec![])).unwrap();
    assert_eq!(applied, Applied { inserted: vec![], arrived: vec![named(&store, WORK, "found")] });
    let again = store.apply_changes(WORK, read(&["found"], vec![])).unwrap();
    assert!(again.arrived.is_empty(), "it arrives once");
}

#[test]
fn what_comes_to_a_scope_is_new_since_the_newest_mail_others_sent_as_it_was_first_read_up_to_the_present() {
    let mut store = store();
    let new_since = |store: &MailStore, scope: &SyncScope| store.sync_state(HOME, scope).progress.new_since;
    // Dated ahead, as mail the person scheduled on their server is until it goes.
    let scheduled = Header { from: Address::new("Me", "me@home.example"), ..header("2", &["INBOX"], 900) };
    let first = ChangeSet { cursor: cursor("A"), ..upserts(inbox(), vec![header("1", &["INBOX"], 10), scheduled]) };
    store.apply_changes(HOME, first).unwrap();
    assert_eq!(new_since(&store, &inbox()), Some(at(10)));
    let next = ChangeSet { cursor: cursor("B"), ..upserts(inbox(), vec![header("3", &["INBOX"], 20)]) };
    store.apply_changes(HOME, next).unwrap();
    assert_eq!(new_since(&store, &inbox()), Some(at(10)), "from the first time on");

    let archive = SyncScope::Mailbox(name("Archive"));
    store.apply_changes(HOME, ChangeSet { cursor: cursor("X"), ..ChangeSet::new(archive.clone()) }).unwrap();
    assert!(store.sync_state(HOME, &archive).progress.is_new(at(0)), "all that comes to an empty one is new");
}

#[test]
fn each_scope_is_read_up_to_the_present_apart() {
    let mut store = store();
    read_on(&mut store, &["1"], "A", false);
    let archive = SyncScope::Mailbox(name("Archive"));
    let first = ChangeSet { cursor: cursor("X"), ..upserts(archive, vec![header("9", &["Archive"], 5)]) };
    assert!(store.apply_changes(HOME, first).unwrap().arrived.is_empty());
}

#[test]
fn a_reset_forgets_what_its_server_calls_the_mail_of_its_scope_and_how_far_it_was_read() {
    let mut store = store();
    let first =
        ChangeSet { cursor: cursor("A"), reached_end: true, ..upserts(inbox(), vec![header("1", &["INBOX"], 10)]) };
    store.apply_changes(HOME, first).unwrap();
    let archive = SyncScope::Mailbox(name("Archive"));
    let kept = ChangeSet { cursor: cursor("X"), ..upserts(archive.clone(), vec![header("9", &["Archive"], 5)]) };
    store.apply_changes(HOME, kept).unwrap();
    let (stale, archived) = (named(&store, HOME, "1"), named(&store, HOME, "9"));

    let reset = ChangeSet { reset: true, is_through: true, ..upserts(inbox(), vec![header("1b", &["INBOX"], 11)]) };
    let applied = store.apply_changes(HOME, reset).unwrap();

    assert!(store.message(stale).is_none(), "there no more, by any name");
    assert_eq!(applied.inserted, vec![named(&store, HOME, "1b")]);
    assert_eq!(store.sync_state(HOME, &inbox()).progress, Progress::default(), "read again from the top");
    assert_eq!(store.message(archived).map(|m| m.id), Some(archived), "another scope's mail stays");
    assert_eq!(store.sync_state(HOME, &archive).progress.cursor, cursor("X"));
}

#[test]
fn a_reset_of_the_whole_account_forgets_all_it_synced_and_every_scope() {
    let mut store = store();
    let first = ChangeSet { cursor: cursor("A"), ..upserts(inbox(), vec![header("1", &["INBOX"], 10)]) };
    store.apply_changes(HOME, first).unwrap();
    let archive = SyncScope::Mailbox(name("Archive"));
    let second = ChangeSet { cursor: cursor("X"), ..upserts(archive.clone(), vec![header("9", &["Archive"], 5)]) };
    store.apply_changes(HOME, second).unwrap();
    store.take_changes();

    let reset = ChangeSet { reset: true, cursor: cursor("B"), ..ChangeSet::new(SyncScope::Account) };
    store.apply_changes(HOME, reset).unwrap();

    assert!(store.messages_in(Scope::AllMail).is_empty());
    assert_eq!(store.sync_state(HOME, &inbox()).progress, Progress::default());
    assert_eq!(store.sync_state(HOME, &archive).progress, Progress::default());
    assert_eq!(store.sync_state(HOME, &SyncScope::Account).progress.cursor, cursor("B"));
    let changes = store.take_changes();
    let mut forgotten: Vec<_> = changes.removed_progress().map(|(account, scope)| (account, scope.clone())).collect();
    forgotten.sort();
    assert_eq!(forgotten, vec![(HOME, archive), (HOME, inbox())]);
}

#[test]
fn mail_known_here_alone_is_out_of_every_servers_reach() {
    let mut store = store();
    let drafts = mailbox(&store, HOME, "Drafts");
    let local = store
        .ingest(NewMessage {
            account: HOME,
            mailboxes: vec![drafts],
            subject: "Written here".to_owned(),
            received: at(1),
            ..NewMessage::default()
        })
        .unwrap();

    let reset = ChangeSet { reset: true, ..ChangeSet::new(SyncScope::Account) };
    store.apply_changes(HOME, reset).unwrap();

    assert!(store.message(local).is_some());
    assert!(store.server_copy(local).is_none());
    assert!(store.sync_state(HOME, &SyncScope::Mailbox(name("Drafts"))).known.is_empty());
}

/// HOME with its Sent listed, and the copy Sent keeps of an answer to `answered` filed there
/// before the server had it, as it is once the answer went: sent as `<sent-1@home.example>`.
fn sent_here(store: &mut MailStore, answered: &Header) -> MessageId {
    let sent = RemoteMailbox::new(name("Sent"), MailboxRole::Sent, "Sent");
    store.replace_mailboxes(HOME, home_listing().into_iter().chain([sent]).collect()).unwrap();
    let copy = store
        .ingest(NewMessage {
            account: HOME,
            mailboxes: vec![mailbox(store, HOME, "Sent")],
            from: Address::new("Me", "me@home.example").into(),
            to: [answered.from.clone()].into(),
            subject: format!("Re: {}", answered.subject),
            received: at(30),
            flags: Flags::SEEN,
            message_id: Some("<sent-1@home.example>".into()),
            in_reply_to: answered.message_id.as_deref().map(Into::into),
            references: answered.message_id.as_deref().map(Into::into).into_iter().collect(),
            ..NewMessage::default()
        })
        .unwrap();
    store.take_changes();
    copy
}

/// The server's copy of the answer [`sent_here`] filed, which it calls `remote`.
fn sent_there(remote: &str, answered: &Header) -> Header {
    Header {
        from: Address::new("Me", "me@home.example"),
        to: vec![answered.from.clone()],
        subject: format!("Re: {}", answered.subject),
        flags: Flags::SEEN,
        message_id: Some("<SENT-1@home.example>".to_owned()),
        in_reply_to: answered.message_id.clone(),
        references: answered.message_id.clone().into_iter().collect(),
        ..header(remote, &["Sent"], 31)
    }
}

#[test]
fn the_servers_copy_of_a_message_sent_takes_the_place_of_the_one_filed_here() {
    let mut store = store();
    let answered = header("1", &["INBOX"], 10);
    store.apply_changes(HOME, upserts(inbox(), vec![answered.clone()])).unwrap();
    let original = named(&store, HOME, "1");
    let filed = sent_here(&mut store, &answered);

    let sent = SyncScope::Mailbox(name("Sent"));
    let applied = store.apply_changes(HOME, upserts(sent, vec![sent_there("7", &answered)])).unwrap();

    let copy = named(&store, HOME, "7");
    assert!(store.message(filed).is_none(), "the one filed here gave way");
    assert_eq!(store.messages_in(Scope::Mailbox(mailbox(&store, HOME, "Sent"))), [copy]);
    assert_eq!(store.message(copy).unwrap().received, at(31), "as the server has it");
    assert_eq!(store.conversation(original), vec![original, copy], "in the conversation it answers");
    assert_eq!(applied.inserted, vec![copy], "its body is to come from the server");
    let changes = store.take_changes();
    assert_eq!(changes.removed().collect::<Vec<_>>(), vec![filed], "the body filed here goes with it");
}

#[test]
fn only_mail_kept_here_alone_gives_way_to_a_servers_copy() {
    let mut store = store();
    let answered = header("1", &["INBOX"], 10);
    store.apply_changes(HOME, upserts(inbox(), vec![answered.clone()])).unwrap();
    let filed = sent_here(&mut store, &answered);

    // Another account's copy of the same message is that account's own.
    let elsewhere = Header { mailboxes: vec![name("INBOX")], ..sent_there("7", &answered) };
    store.apply_changes(WORK, upserts(inbox(), vec![elsewhere])).unwrap();
    assert!(store.message(filed).is_some());

    // Once the server's copy came, a second of the same id is a second copy: sent to oneself, it
    // is in the Inbox too.
    let sent = SyncScope::Mailbox(name("Sent"));
    store.apply_changes(HOME, upserts(sent, vec![sent_there("7", &answered)])).unwrap();
    let received = Header { mailboxes: vec![name("INBOX")], ..sent_there("8", &answered) };
    store.apply_changes(HOME, upserts(inbox(), vec![received])).unwrap();
    let (seven, eight) = (named(&store, HOME, "7"), named(&store, HOME, "8"));
    assert_ne!(seven, eight);
    assert!(store.message(seven).is_some() && store.message(eight).is_some());
}

#[test]
fn a_draft_on_a_server_discarded_here_goes_from_it_and_one_taken_up_is_replaced_there() {
    let mut store = store();
    let drafts = ["1", "2"].map(|remote| Header { flags: Flags::DRAFT, ..header(remote, &["Drafts"], 10) });
    store.apply_changes(HOME, upserts(SyncScope::Account, drafts.to_vec())).unwrap();
    let (discarded, taken) = (named(&store, HOME, "1"), named(&store, HOME, "2"));

    store.discard_draft(&DraftId::new("D-1"), Some(discarded), at(20));
    let message = store.message(taken).unwrap();
    let account = store.account(HOME).unwrap();
    let said = TakenUp { text: "Going on with it".to_owned(), ..TakenUp::default() };
    let draft = Draft::take_up(DraftId::new("D-2"), message, account, said, Vec::new());
    let saved = store.save_draft(draft, Some(taken), fixture::stamp(at(20)));
    assert_eq!(saved, Ok(taken), "the one message, written here now");

    assert_eq!(
        store.server_copy(taken).and_then(|copy| copy.reference.as_ref()),
        Some(&reference("2")),
        "until it is replaced"
    );
    let delete =
        Call { account: HOME, work: Work::LetGo(None), references: vec![reference("1")], from: None, tries: 1 };
    assert_eq!(store.claim(HOME, at(25)), [delete]);
    let saves = store.claim_saves(HOME, at(25));
    assert_eq!(saves.iter().map(|save| save.message).collect::<Vec<_>>(), [taken]);
    store.apply_changes(HOME, upserts(SyncScope::Account, drafts.to_vec())).unwrap();
    assert_eq!(store.message_named(HOME, &reference("1")), None, "nor does the one discarded come back meanwhile");
    assert_eq!(store.message_named(HOME, &reference("2")), Some(taken), "and the one taken up stays as it is");
    assert_eq!(store.draft(taken).map(|draft| draft.text.as_str()), Some("Going on with it"));
}

#[test]
fn a_sync_starts_from_how_far_its_scope_was_read_and_what_it_holds() {
    let mut store = store();
    let changes = ChangeSet {
        cursor: cursor("A"),
        ..upserts(inbox(), vec![header("1", &["INBOX"], 10), header("2", &["Projects"], 20)])
    };
    store.apply_changes(HOME, changes).unwrap();
    let draft = Header { flags: Flags::DRAFT, ..header("3", &["Drafts"], 30) };
    store.apply_changes(HOME, upserts(inbox(), vec![draft])).unwrap();

    let state = store.sync_state(HOME, &inbox());
    assert_eq!(state.progress.cursor, cursor("A"));
    let names = |state: &SyncState| state.known.iter().cloned().collect::<HashSet<_>>();
    assert_eq!(names(&state), [reference("1")].into());
    assert!(state.drafts.is_empty() && state.mailboxes.is_empty());
    let account = store.sync_state(HOME, &SyncScope::Account);
    assert_eq!(names(&account), [reference("1"), reference("2"), reference("3")].into());
    assert_eq!(account.drafts, [reference("3")].into());
    assert_eq!(account.progress, Progress::default());
    assert_eq!(account.mailboxes, [(name("INBOX"), state.progress)].into(), "how far each mailbox was read");
    assert!(store.sync_state(HOME, &SyncScope::Mailbox(name("Elsewhere"))).known.is_empty());
    assert!(store.sync_state(WORK, &SyncScope::Account).known.is_empty(), "each account's own");
}

#[test]
fn what_a_sync_knows_of_a_mailbox_follows_where_its_mail_is_filed_and_is_the_syncs_own() {
    let mut store = store();
    store
        .apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 10), header("2", &["INBOX"], 20)]))
        .unwrap();
    let projects = SyncScope::Mailbox(name("Projects"));
    let handed_out = store.sync_state(HOME, &inbox());

    let moved = ChangeSet { placements: vec![(reference("1"), vec![name("Projects")])], ..ChangeSet::new(inbox()) };
    store.apply_changes(HOME, moved).unwrap();
    let names = |state: SyncState| state.known.iter().cloned().collect::<Vec<_>>();
    assert_eq!(names(store.sync_state(HOME, &inbox())), [reference("2")]);
    assert_eq!(names(store.sync_state(HOME, &projects)), [reference("1")]);
    let gone = ChangeSet { vanished: vec![reference("1")], ..ChangeSet::new(projects.clone()) };
    store.apply_changes(HOME, gone).unwrap();
    assert!(store.sync_state(HOME, &projects).known.is_empty());

    assert_eq!(handed_out.known.iter().count(), 2, "a sync under way goes by what was here as it began");
}

#[test]
fn what_a_server_holds_is_saved_and_restored() {
    let mut store = listed();
    let changes = ChangeSet {
        cursor: cursor("A"),
        reached_end: true,
        ..upserts(inbox(), vec![Header { flags: Flags::SEEN, ..header("1", &["INBOX"], 10) }])
    };
    store.apply_changes(HOME, changes).unwrap();
    store.apply_changes(WORK, upserts(SyncScope::Account, vec![header("m1", &["Label_1"], 20)])).unwrap();

    let restored = open_from(saved(&store.take_changes())).unwrap();

    for account in [HOME, WORK] {
        for scope in [SyncScope::Account, inbox()] {
            assert_eq!(restored.sync_state(account, &scope), store.sync_state(account, &scope));
        }
    }
    let id = named(&store, HOME, "1");
    assert_eq!(restored.message_named(HOME, &reference("1")), Some(id));
    assert_eq!(restored.server_copy(id), store.server_copy(id));
    assert_eq!(restored.mailboxes(), store.mailboxes(), "each under the server's name for it");
}

#[test]
fn a_saved_store_giving_two_messages_one_name_is_refused() {
    let mut store = listed();
    store
        .apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 10), header("2", &["INBOX"], 20)]))
        .unwrap();
    let mut saved = saved(&store.take_changes());
    let copies: Vec<_> = saved.messages.iter_mut().filter_map(|saved| saved.server.as_mut()).collect();
    let [one, other] = copies.try_into().unwrap();
    other.reference.clone_from(&one.reference);
    let reference = one.reference.clone().unwrap();
    assert_eq!(open_from(saved).err(), Some(StoreError::DuplicateRemoteRef { account: HOME, reference }));
}

#[test]
fn a_saved_scope_of_a_mailbox_no_longer_listed_is_refused() {
    let mut store = listed();
    store.apply_changes(HOME, ChangeSet { cursor: cursor("A"), ..ChangeSet::new(inbox()) }).unwrap();
    let mut saved = saved(&store.take_changes());
    saved.beside.progress[0].1 = SyncScope::Mailbox(name("Elsewhere"));
    let refused = StoreError::UnknownRemoteMailbox { account: HOME, mailbox: name("Elsewhere") };
    assert_eq!(open_from(saved).err(), Some(refused));
}

#[test]
fn an_account_removed_takes_what_its_server_held_with_it() {
    let mut store = store();
    let changes = ChangeSet { cursor: cursor("A"), ..upserts(inbox(), vec![header("1", &["INBOX"], 10)]) };
    store.apply_changes(HOME, changes).unwrap();
    let id = named(&store, HOME, "1");
    store.take_changes();

    store.remove_account(HOME).unwrap();

    assert!(store.server_copy(id).is_none() && store.message_named(HOME, &reference("1")).is_none());
    let changes = store.take_changes();
    assert_eq!(
        changes.removed_progress().map(|(account, scope)| (account, scope.clone())).collect::<Vec<_>>(),
        vec![(HOME, inbox())]
    );
}

/// A file `name` as part `part` of a message.
fn attached(part: &str, name: &str) -> Attachment {
    Attachment { part: part.to_owned(), name: name.to_owned(), size: 9, ..Attachment::default() }
}

#[test]
fn files_a_server_doesnt_list_are_known_once_the_message_reads_whole_and_stay_so() {
    let mut store = store();
    let mut unlisted = header("1", &["INBOX"], 10);
    unlisted.attachments = Attachments::Unlisted { files: true };
    store.apply_changes(HOME, upserts(inbox(), vec![unlisted.clone()])).unwrap();
    let id = named(&store, HOME, "1");
    let message = store.message(id).unwrap();
    assert!(message.has_files() && message.files().next().is_none(), "it has files, none listed yet");
    assert!(store.attachment(id, "2").is_err(), "nothing to keep the bytes of");
    store.take_changes();

    let plan = attached("2", "plan.pdf");
    assert!(store.may_read_more(id));
    store.read_files(id, vec![plan.clone()]).unwrap();
    assert!(!store.may_read_more(id), "the message says no more than it said");
    assert_eq!(store.message(id).unwrap().files().collect::<Vec<_>>(), [&plan]);
    assert_eq!(store.take_changes().messages().map(|m| m.id).collect::<Vec<_>>(), [id], "to be kept on disk");

    // The server, which lists none, says the same of it again: it keeps its place, and its files.
    unlisted.flags = Flags::SEEN;
    store.apply_changes(HOME, upserts(inbox(), vec![unlisted])).unwrap();
    assert_eq!(named(&store, HOME, "1"), id);
    assert!(store.message(id).is_some_and(|message| message.is_read() && message.files().count() == 1));
}

/// A server lists files by the structure of the message, which can't say all the message does: the
/// logo here is one its page shows, and the scan one it leaves out.
#[test]
fn what_a_message_read_whole_says_of_its_files_goes_before_its_servers_list() {
    let mut store = store();
    let logo = attached("2", "logo.png");
    let scan = Attachment { inline: true, ..attached("3", "scan.jpg") };
    let mut listed = header("1", &["INBOX"], 10);
    listed.attachments = vec![logo.clone(), scan.clone()].into();
    store.apply_changes(HOME, upserts(inbox(), vec![listed.clone()])).unwrap();
    let id = named(&store, HOME, "1");

    let files = vec![Attachment { inline: true, ..logo }, Attachment { inline: false, ..scan }];
    store.read_files(id, files).unwrap();
    let shown = |store: &MailStore| store.message(id).unwrap().files().map(|f| f.name.clone()).collect::<Vec<_>>();
    assert_eq!(shown(&store), ["scan.jpg"]);

    store.apply_changes(HOME, upserts(inbox(), vec![listed])).unwrap();
    assert_eq!(named(&store, HOME, "1"), id, "the same message");
    assert_eq!(shown(&store), ["scan.jpg"]);
}

/// A later Ore makes more of what a server says of a message than the one that listed it first: the
/// message is the same, its files under better names.
#[test]
fn a_message_whose_files_are_listed_better_is_the_same_message() {
    let mut store = store();
    let listed = |name: &str| Header { attachments: vec![attached("2", name)].into(), ..header("1", &["INBOX"], 10) };
    store.apply_changes(HOME, upserts(inbox(), vec![listed("attachment")])).unwrap();
    let id = named(&store, HOME, "1");
    store.set_body(id, crate::Body::text("Here it is.")).unwrap();

    store.apply_changes(HOME, upserts(inbox(), vec![listed("invoice.pdf")])).unwrap();
    assert_eq!(named(&store, HOME, "1"), id, "with its body, and whatever the person did with it");
    assert_eq!(store.message(id).unwrap().files().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["invoice.pdf"]);
}

#[test]
fn a_message_kept_before_mailing_lists_were_learns_its_list_when_listed_again() {
    let mut store = store();
    store.apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 10)])).unwrap();
    let id = named(&store, HOME, "1");
    let revision = store.revision();
    let list = Some("<rust.lists.example>".to_owned());
    let named_by_its_server = Header { list_id: list.clone(), ..header("1", &["INBOX"], 10) };
    store.apply_changes(HOME, upserts(inbox(), vec![named_by_its_server])).unwrap();
    assert_eq!(store.message(id).unwrap().list_id, list.map(Into::into));
    assert!(store.revision() > revision, "a search by it is made again");
}

/// A draft Outlook calls "d1", in `version`, saying only whether it carries files.
fn outlook_draft(version: &str, files: bool) -> Header {
    Header {
        flags: Flags::DRAFT.union(Flags::SEEN),
        attachments: Attachments::Unlisted { files },
        version: Some(DraftVersion::new(version)),
        ..header("d1", &["Drafts"], 10)
    }
}

/// [`outlook_draft`] in version 1, read here whole with nothing attached: all of it saved.
fn draft_read() -> (MailStore, MessageId) {
    let mut store = store();
    let drafts = SyncScope::Mailbox(name("Drafts"));
    store.apply_changes(HOME, upserts(drafts, vec![outlook_draft("1", false)])).unwrap();
    let draft = named(&store, HOME, "d1");
    store.set_body(draft, Body::text("The terms so far.")).unwrap();
    store.read_files(draft, Vec::new()).unwrap();
    store.take_changes();
    (store, draft)
}

/// Outlook changes a draft in place: under its name, with nothing but its version to say so when
/// what changed is a file attached to it.
#[test]
fn a_draft_changed_elsewhere_in_place_is_read_anew() {
    let (mut store, draft) = draft_read();
    let drafts = SyncScope::Mailbox(name("Drafts"));
    assert!(!store.may_read_more(draft));

    let applied = store.apply_changes(HOME, upserts(drafts.clone(), vec![outlook_draft("2", true)])).unwrap();
    assert_eq!(applied, Applied::default(), "the message it was");
    assert!(store.message(draft).unwrap().has_files(), "the file attached to it since");
    assert_eq!(store.draft_version(draft), Some(&DraftVersion::new("2")));
    assert!(store.may_read_more(draft));
    assert_eq!(store.take_changes().forgotten_bodies().collect::<Vec<_>>(), [draft]);

    let file = attached("2", "contract.pdf");
    store.set_body(draft, Body::text("The final terms.")).unwrap();
    store.read_files(draft, vec![file.clone()]).unwrap();
    store.take_changes();
    store.apply_changes(HOME, upserts(drafts, vec![outlook_draft("2", true)])).unwrap();
    assert_eq!(store.message(draft).unwrap().attachments, Attachments::Read(vec![file]), "it says what it said");
    assert!(store.take_changes().is_empty());
}

#[test]
fn a_draft_sent_elsewhere_after_it_was_read_here_is_read_as_it_went() {
    let (mut store, draft) = draft_read();
    let sent = Header { flags: Flags::SEEN, version: None, ..outlook_draft("2", true) };
    store.apply_changes(HOME, upserts(SyncScope::Mailbox(name("Drafts")), vec![sent])).unwrap();
    assert!(store.may_read_more(draft));
    assert_eq!(store.take_changes().forgotten_bodies().collect::<Vec<_>>(), [draft]);
}

/// Mail received comes with no version, however it is marked and filed.
#[test]
fn a_message_marked_or_listed_again_keeps_what_was_read_of_it() {
    let mut store = store();
    store.apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 10)])).unwrap();
    let one = named(&store, HOME, "1");
    store.set_body(one, Body::text("Noon?")).unwrap();
    store.take_changes();
    let marked = Header { flags: Flags::FLAGGED, ..header("1", &["INBOX"], 10) };
    store.apply_changes(HOME, upserts(inbox(), vec![marked])).unwrap();
    assert_eq!(store.take_changes().forgotten_bodies().count(), 0);
}
