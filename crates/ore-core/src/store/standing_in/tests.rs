use crate::store::outbox::tests::{filing, message_id, sending_from, unnamed};
use crate::store::sync::tests::{
    HOME, WORK, at, cursor, header, inbox, mailbox, name, named, reference, upserts, work_listing,
};
use crate::store::tests::{delete_forever, saved};
use crate::{
    AccountId, Action, Applied, ChangeSet, Draft, DraftId, Flags, Header, MailIntent, MailStore, MailboxRole,
    MessageId, Prefill, Reading, Receipt, RemoteMailbox, Scope, ServerError, Stamp, SyncScope, fixture,
};

/// The Message-ID a server is said to have taken the message [`sending_from`] puts on its way under.
pub(in crate::store) const OURS: &str = "abc@work.example";

/// What Gmail says as it takes that message: it keeps its copy as `sent-1`.
pub(in crate::store) fn kept() -> Receipt {
    Receipt { message_id: OURS.to_owned(), kept_as: Some(reference("sent-1")) }
}

/// Gmail's copy of that message, filed in `mailboxes`: under a Message-ID of Gmail's own.
pub(in crate::store) fn gmails(mailboxes: &[&str]) -> Header {
    Header {
        subject: "Lunch".to_owned(),
        flags: Flags::SEEN,
        message_id: Some("<CAabc@mail.gmail.com>".to_owned()),
        ..header("sent-1", mailboxes, 6)
    }
}

/// `upserts` as a sync of `scope` that reads it up to the present.
fn read_to_now(scope: SyncScope, headers: Vec<Header>) -> ChangeSet {
    ChangeSet { cursor: cursor("now"), ..upserts(scope, headers) }
}

fn filed_in(store: &MailStore, account: AccountId, remote: &str) -> Vec<MessageId> {
    store.messages_in(Scope::Mailbox(mailbox(store, account, remote))).into_owned()
}

/// `store` as it is once Ore opens again, with nothing to save.
fn reopened(store: &MailStore) -> MailStore {
    let mut whole = store.clone();
    whole.journal.accounts.extend(store.accounts().iter().map(|account| account.id));
    whole.journal.messages.extend(store.messages.keys().copied());
    let mut opened = MailStore::restore(saved(&whole.take_changes())).unwrap();
    assert!(opened.take_changes().is_empty());
    opened
}

#[test]
fn a_servers_copy_takes_its_stand_ins_place_by_the_name_the_server_gave_it() {
    let mut store = filing();
    store.apply_changes(WORK, read_to_now(SyncScope::Account, Vec::new())).unwrap();
    let id = sending_from(&mut store, WORK);
    let stand_in = store.delivered(id, &kept(), at(6)).unwrap();
    assert_eq!(filed_in(&store, WORK, "SENT"), [stand_in], "there as it goes");
    assert_eq!(store.message_named(WORK, &reference("sent-1")), Some(stand_in));
    let wants = |store: &MailStore| store.sync_state(WORK, &SyncScope::Account).wants(&reference("sent-1"));
    assert!(wants(&store) && wants(&reopened(&store)), "Gmail is yet to describe it");

    let sized = Header { size: Some(900), ..gmails(&["SENT"]) };
    let applied = store.apply_changes(WORK, read_to_now(SyncScope::Account, vec![sized])).unwrap();
    assert!(!wants(&store), "and has");
    let copy = named(&store, WORK, "sent-1");
    assert_eq!(filed_in(&store, WORK, "SENT"), [copy], "once, whatever Message-ID it has");
    assert_eq!(store.message(copy).unwrap().message_id.as_deref(), Some("CAabc@mail.gmail.com"), "Gmail's own");
    assert!(store.message(stand_in).is_none());
    assert_eq!(applied, Applied { inserted: vec![copy], arrived: Vec::new() }, "its body is to come from Gmail");
}

#[test]
fn a_message_listed_as_a_draft_while_it_was_put_together_is_in_sent_once_it_went() {
    let mut store = filing();
    let mut listing = work_listing();
    for (remote, role) in [("DRAFT", MailboxRole::Drafts), ("SENT", MailboxRole::Sent)] {
        listing.push(RemoteMailbox::new(name(remote), role, remote));
    }
    store.replace_mailboxes(WORK, listing).unwrap();
    let id = sending_from(&mut store, WORK);
    // Outlook takes a large message as a draft, a file at a time, then sends that draft.
    let half_made = Header { flags: Flags::DRAFT, ..gmails(&["DRAFT"]) };
    store.apply_changes(WORK, read_to_now(SyncScope::Account, vec![half_made])).unwrap();
    let draft = named(&store, WORK, "sent-1");
    assert!(store.is_draft(draft));

    let sent = store.delivered(id, &kept(), at(6)).unwrap();
    assert_eq!(filed_in(&store, WORK, "SENT"), [sent]);
    assert_eq!(filed_in(&store, WORK, "DRAFT"), [], "nothing is left to send again");
    assert_eq!(named(&store, WORK, "sent-1"), sent);
    assert_eq!(store.message(sent).unwrap().flags, Flags::SEEN);
}

#[test]
fn a_stand_in_says_all_the_message_said_what_it_enclosed_too() {
    let mut store = filing();
    let mut draft = Draft::start(DraftId::new("D-10"), &Prefill::default(), store.account(HOME).unwrap());
    draft.to = "ploy@ore.example".to_owned();
    draft.text = "Noon works.".to_owned();
    draft.enclosure = Some(fixture::forward("---------- Forwarded message ----------", "Lunch on Friday?"));
    let id = store.queue(draft.clone(), Stamp { date: at(0), unique: 1 }, at(0)).unwrap();
    assert_eq!(store.send_due(at(5)), [id]);
    store.take_changes();

    let filed = store.delivered(id, &unnamed("abc@home.example"), at(6)).unwrap();
    let body = store.take_changes().body(filed).expect("its body goes to the disk").plain.clone();
    assert_eq!(body, draft.plain());
    assert!(body.ends_with("Lunch on Friday?"), "{body}");
}

#[test]
fn no_stand_in_is_filed_for_a_copy_a_sync_brought_first() {
    let mut store = filing();
    let id = sending_from(&mut store, WORK);
    store.apply_changes(WORK, upserts(SyncScope::Account, vec![gmails(&["SENT"])])).unwrap();
    let copy = named(&store, WORK, "sent-1");
    assert_eq!(store.delivered(id, &kept(), at(6)), Some(copy));
    assert_eq!(filed_in(&store, WORK, "SENT"), [copy]);
    assert_eq!(store.outbox().count(), 0, "gone all the same");

    // Told by its Message-ID, the message went before the server's answer is taken in.
    let mut store = filing();
    let id = sending_from(&mut store, WORK);
    let ours = message_id(&store, id);
    let same = Header { message_id: Some(ours.clone()), ..gmails(&["SENT"]) };
    store.apply_changes(WORK, upserts(SyncScope::Account, vec![same])).unwrap();
    assert_eq!(store.outbox().count(), 0);
    assert_eq!(store.delivered(id, &unnamed(&ours), at(6)), None);
    assert_eq!(filed_in(&store, WORK, "SENT"), [named(&store, WORK, "sent-1")]);
}

#[test]
fn mail_sent_to_oneself_that_is_only_in_the_inbox_yet_is_another_copy() {
    let mut store = filing();
    let id = sending_from(&mut store, HOME);
    let arrived = Header { message_id: Some("<abc@home.example>".to_owned()), ..header("1", &["INBOX"], 6) };
    store.apply_changes(HOME, upserts(inbox(), vec![arrived])).unwrap();
    let stand_in = store.delivered(id, &unnamed("abc@home.example"), at(6)).unwrap();
    assert_ne!(stand_in, named(&store, HOME, "1"));
    assert_eq!(filed_in(&store, HOME, "Sent"), [stand_in]);
    assert!(store.sent_copy(id).is_some(), "and its copy is yet to be filed on the server");
}

#[test]
fn mail_sent_to_oneself_stays_in_sent_as_its_other_copy_comes_to_the_inbox() {
    let mut store = filing();
    let id = sending_from(&mut store, HOME);
    let stand_in = store.delivered(id, &unnamed("abc@home.example"), at(6)).unwrap();
    let copy =
        |remote, folder| Header { message_id: Some("<abc@home.example>".to_owned()), ..header(remote, &[folder], 6) };
    store.apply_changes(HOME, upserts(inbox(), vec![copy("1", "INBOX")])).unwrap();
    assert_eq!(filed_in(&store, HOME, "Sent"), [stand_in], "the Inbox's is not Sent's");

    let sent = SyncScope::Mailbox(name("Sent"));
    store.apply_changes(HOME, upserts(sent, vec![copy("2", "Sent")])).unwrap();
    assert_eq!(filed_in(&store, HOME, "Sent"), [named(&store, HOME, "2")]);
    assert_eq!(filed_in(&store, HOME, "INBOX"), [named(&store, HOME, "1")]);
}

#[test]
fn a_stand_in_keeps_its_servers_name_when_ore_opens_again() {
    let mut store = filing();
    let id = sending_from(&mut store, WORK);
    let stand_in = store.delivered(id, &kept(), at(6)).unwrap();

    let mut store = reopened(&store);
    assert_eq!(filed_in(&store, WORK, "SENT"), [stand_in], "there without a word from the server");
    store.apply_changes(WORK, read_to_now(SyncScope::Account, vec![gmails(&["SENT"])])).unwrap();
    assert_eq!(filed_in(&store, WORK, "SENT"), [named(&store, WORK, "sent-1")]);
}

#[test]
fn a_stand_in_an_earlier_run_left_gives_way_once_its_account_is_read_up_to_now() {
    // As Ore left them before it kept the name: the stand-in beside Gmail's copy of the message.
    let mut store = filing();
    let id = sending_from(&mut store, WORK);
    let stand_in = store.delivered(id, &unnamed(OURS), at(6)).unwrap();
    store.apply_changes(WORK, read_to_now(SyncScope::Account, vec![gmails(&["SENT"])])).unwrap();
    let copy = named(&store, WORK, "sent-1");
    assert_eq!(filed_in(&store, WORK, "SENT").len(), 2, "nothing tells them for one");

    let mut store = reopened(&store);
    let unfinished = ChangeSet { reading: Reading::On { more: true }, ..read_to_now(SyncScope::Account, Vec::new()) };
    store.apply_changes(WORK, unfinished).unwrap();
    store.apply_changes(WORK, ChangeSet::new(SyncScope::Account)).unwrap();
    store.apply_changes(WORK, ChangeSet { cursor: cursor("then"), ..ChangeSet::older(SyncScope::Account) }).unwrap();
    store.apply_changes(HOME, read_to_now(SyncScope::Account, Vec::new())).unwrap();
    assert!(store.message(stand_in).is_some(), "the server's may be yet to come");
    store.take_changes();

    store.apply_changes(WORK, read_to_now(SyncScope::Account, Vec::new())).unwrap();
    assert_eq!(filed_in(&store, WORK, "SENT"), [copy]);
    assert_eq!(store.take_changes().removed().collect::<Vec<_>>(), [stand_in], "gone from the disk too");
}

#[test]
fn a_stand_in_read_a_mailbox_at_a_time_gives_way_once_its_own_is_read() {
    let mut store = filing();
    let id = sending_from(&mut store, WORK);
    let stand_in = store.delivered(id, &unnamed(OURS), at(6)).unwrap();
    let mut store = reopened(&store);
    store.apply_changes(WORK, read_to_now(inbox(), Vec::new())).unwrap();
    assert!(store.message(stand_in).is_some(), "its copy isn't there to read");
    store.apply_changes(WORK, read_to_now(SyncScope::Mailbox(name("SENT")), Vec::new())).unwrap();
    assert!(store.message(stand_in).is_none());
}

#[test]
fn the_only_copy_there_is_never_gives_way() {
    // An SMTP server keeps none, and the one Ore was to file in Sent there was turned down.
    let mut store = filing();
    let id = sending_from(&mut store, HOME);
    let only = store.delivered(id, &unnamed("abc@home.example"), at(6)).unwrap();
    store.file_due(at(6));
    store.copy_not_filed(id, &ServerError::Refused("Mailbox full.".to_owned()), at(7));

    let mut store = reopened(&store);
    store.apply_changes(HOME, read_to_now(SyncScope::Mailbox(name("Sent")), Vec::new())).unwrap();
    store.apply_changes(HOME, read_to_now(SyncScope::Account, Vec::new())).unwrap();
    assert_eq!(filed_in(&store, HOME, "Sent"), [only]);
}

/// Flags the stand-in `id`, then trashes it, as the person does before its server's copy comes.
fn flagged_and_trashed(store: &mut MailStore, id: MessageId) {
    for (action, seconds) in [(Action::Flag(true), 7), (Action::Trash, 8)] {
        store.apply(&MailIntent { action, messages: vec![id] }, at(seconds)).unwrap();
    }
}

#[test]
fn what_the_person_did_to_a_stand_in_is_done_to_its_servers_copy() {
    // Known by the name its server gave it, by its Message-ID, or by the one it was handed over
    // with, where the server says that.
    let unnamed_copy = Header { message_id: Some(format!("<{OURS}>")), ..gmails(&["SENT"]) };
    let renamed_copy = Header { original_message_id: Some(OURS.to_owned()), ..gmails(&["SENT"]) };
    let known = [(kept(), gmails(&["SENT"])), (unnamed(OURS), unnamed_copy), (unnamed(OURS), renamed_copy)];
    for (receipt, copy) in known {
        let mut store = filing();
        let id = sending_from(&mut store, WORK);
        let stand_in = store.delivered(id, &receipt, at(6)).unwrap();
        flagged_and_trashed(&mut store, stand_in);

        store.apply_changes(WORK, upserts(SyncScope::Account, vec![copy])).unwrap();
        let copy = store.message(named(&store, WORK, "sent-1")).unwrap();
        assert!(copy.is_flagged() && copy.is_read(), "as the person left it");
        assert!(copy.is_filed_in(mailbox(&store, WORK, "TRASH")));
        let calls = store.claim(WORK, at(60));
        let named: Vec<_> = calls.iter().flat_map(|call| call.references.clone()).collect();
        assert_eq!(named, [reference("sent-1")], "and its server is asked: {calls:?}");
    }
}

/// The server kept a copy of its own after all, or an earlier try to file one was made whose answer
/// never came: filed again, there would be two in its Sent.
#[test]
fn a_copy_its_server_lists_before_ore_files_it_is_filed_no_more() {
    let mut store = filing();
    let id = sending_from(&mut store, HOME);
    let sent = store.delivered(id, &unnamed("abc@home.example"), at(6)).unwrap();
    assert_eq!(store.sent_copy(id).unwrap().filed_as, Some(sent));

    let theirs = Header {
        subject: "Lunch".to_owned(),
        flags: Flags::SEEN,
        message_id: Some("<abc@home.example>".to_owned()),
        ..header("Sent/1", &["Sent"], 6)
    };
    store.apply_changes(HOME, read_to_now(SyncScope::Mailbox(name("Sent")), vec![theirs])).unwrap();
    assert_eq!(filed_in(&store, HOME, "Sent"), [named(&store, HOME, "Sent/1")], "once here too");
    assert_eq!(store.sent_copy(id), None);
    assert_eq!(store.file_due(at(60)), [], "and nothing to file");
}

#[test]
fn a_stand_in_deleted_for_good_is_filed_on_no_server() {
    let mut store = filing();
    let id = sending_from(&mut store, HOME);
    let stand_in = store.delivered(id, &unnamed(OURS), at(6)).unwrap();
    assert!(store.sent_copy(id).is_some(), "its server keeps none itself");
    delete_forever(&mut store, &[stand_in], at(7));
    assert_eq!(store.sent_copy(id), None);
    assert_eq!(store.outbox_due(), None);
}
