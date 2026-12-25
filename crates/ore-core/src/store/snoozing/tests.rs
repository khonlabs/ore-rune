use super::*;
use crate::fixture::{self, PERSONAL_ARCHIVE, PERSONAL_INBOX, WORK_INBOX};
use crate::store::sync::tests::{self as server, HOME, WORK, inbox, listed, mailbox, name, named, reference, upserts};
use crate::store::tests::{delete_forever, open_from, saved};
use crate::{Address, ChangeSet, Flags, Header, Outcome, Scope, SyncScope, Undo};

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(fixture::DAY0.as_second() + seconds).unwrap()
}

fn store() -> MailStore {
    let mut store = fixture::demo();
    store.take_changes();
    store
}

/// The newest message in `inbox`, read.
fn newest(store: &mut MailStore, inbox: crate::MailboxId) -> MessageId {
    let id = store.messages_in(Scope::Mailbox(inbox))[0];
    store.apply(&MailIntent::one(Action::MarkRead(true), id), at(0)).unwrap();
    id
}

fn snooze(store: &mut MailStore, id: MessageId, until: Timestamp) -> Undo {
    store.apply(&MailIntent::one(Action::Snooze { until }, id), at(1)).unwrap()
}

fn in_scope(store: &MailStore, scope: Scope) -> Vec<MessageId> {
    store.messages_in(scope)
}

#[test]
fn snoozing_archives_a_message_until_its_time_and_lists_it_as_snoozed() {
    let mut store = store();
    let id = newest(&mut store, PERSONAL_INBOX);
    snooze(&mut store, id, at(3600));
    assert!(!in_scope(&store, Scope::Mailbox(PERSONAL_INBOX)).contains(&id), "out of the inbox");
    assert!(in_scope(&store, Scope::Mailbox(PERSONAL_ARCHIVE)).contains(&id), "archived, as the server hears it");
    assert_eq!(in_scope(&store, Scope::Snoozed), [id]);
    assert_eq!((store.snoozed_until(id), store.snooze_due()), (Some(at(3600)), Some(at(3600))));
    assert_eq!(store.title(Scope::Snoozed), "Snoozed");
}

#[test]
fn a_snoozed_message_comes_back_to_its_inbox_unread_at_its_time() {
    let mut store = store();
    let id = newest(&mut store, WORK_INBOX);
    snooze(&mut store, id, at(3600));
    assert!(store.wake_snoozed(at(3599)).is_empty(), "not yet");
    assert_eq!(store.wake_snoozed(at(3600)), [id]);
    assert!(in_scope(&store, Scope::Mailbox(WORK_INBOX)).contains(&id), "back in the inbox");
    assert!(!store.message(id).unwrap().is_read(), "unread, to be seen");
    assert!(in_scope(&store, Scope::Snoozed).is_empty() && store.snooze_due().is_none());
}

#[test]
fn undo_takes_back_the_snooze_and_the_archive() {
    let mut store = store();
    let id = newest(&mut store, PERSONAL_INBOX);
    let undo = snooze(&mut store, id, at(3600));
    assert_eq!(undo.messages().collect::<Vec<_>>(), [id], "each message once");
    store.undo(&undo, at(2));
    assert!(in_scope(&store, Scope::Mailbox(PERSONAL_INBOX)).contains(&id));
    assert_eq!(store.snoozed_until(id), None);

    // Snoozing what is archived already changes its snooze alone, which Undo takes back too.
    store.apply(&MailIntent::one(Action::Archive, id), at(3)).unwrap();
    let undo = snooze(&mut store, id, at(3600));
    assert!(!undo.is_empty());
    store.undo(&undo, at(4));
    assert_eq!(store.snoozed_until(id), None);
    assert!(in_scope(&store, Scope::Mailbox(PERSONAL_ARCHIVE)).contains(&id), "still archived");
}

#[test]
fn putting_a_snoozed_message_somewhere_ends_its_snooze() {
    let mut store = store();
    let id = newest(&mut store, PERSONAL_INBOX);
    snooze(&mut store, id, at(3600));
    let undo = store.apply(&MailIntent::one(Action::Trash, id), at(2)).unwrap();
    assert_eq!(store.snoozed_until(id), None, "the person threw it away");
    assert!(store.wake_snoozed(at(9999)).is_empty(), "nothing comes back");
    store.undo(&undo, at(3));
    assert_eq!(store.snoozed_until(id), Some(at(3600)), "out of Trash, snoozed again");

    store.apply(&MailIntent::one(Action::Flag(true), id), at(4)).unwrap();
    assert_eq!(store.snoozed_until(id), Some(at(3600)), "a flag files it nowhere");
}

#[test]
fn snoozes_are_saved_and_go_with_their_message() {
    let mut store = store();
    let id = newest(&mut store, PERSONAL_INBOX);
    store.take_changes();
    snooze(&mut store, id, at(3600));
    let changes = store.take_changes();
    assert_eq!(changes.snoozed(id), Some(at(3600)));

    let mut whole = fixture::demo();
    snooze(&mut whole, id, at(3600));
    let mut restored = open_from(saved(&whole.take_changes())).unwrap();
    assert_eq!(restored.snoozed_until(id), Some(at(3600)));

    delete_forever(&mut restored, &[id], at(5));
    assert_eq!(restored.snooze_due(), None, "gone with it");
}

#[test]
fn the_persons_own_sent_mail_and_drafts_stay_where_they_are_neither_archived_nor_snoozed() {
    let mut store = store();
    let first = |store: &MailStore, mailbox| store.messages_in(Scope::Mailbox(mailbox))[0];
    let sent = first(&store, fixture::PERSONAL_SENT);
    let draft = first(&store, fixture::PERSONAL_DRAFTS);
    let inbox = first(&store, PERSONAL_INBOX);
    let snooze = Action::Snooze { until: at(3_600) };
    store.apply(&MailIntent::new(snooze, [sent, draft, inbox]), at(0)).unwrap();
    store.apply(&MailIntent::new(Action::Archive, [sent, draft]), at(0)).unwrap();

    let mailboxes = |id| store.message(id).unwrap().mailboxes.to_vec();
    assert_eq!(mailboxes(sent), [fixture::PERSONAL_SENT]);
    assert_eq!(mailboxes(draft), [fixture::PERSONAL_DRAFTS]);
    assert_eq!((store.snoozed_until(sent), store.snoozed_until(draft)), (None, None));
    assert_eq!(mailboxes(inbox), [PERSONAL_ARCHIVE]);
    assert_eq!(store.snoozed_until(inbox), Some(at(3_600)), "what is in the Inbox is snoozed");
}

/// Gmail lets the person put what they sent in their Inbox: set aside from there, it comes back there.
#[test]
fn the_persons_own_mail_snoozed_from_the_inbox_comes_back_to_it() {
    let mut store = store();
    let sent = in_scope(&store, Scope::Mailbox(fixture::WORK_SENT))[0];
    let in_inbox = Action::Labels { add: vec![WORK_INBOX], remove: Vec::new() };
    store.apply(&MailIntent::one(in_inbox, sent), at(0)).unwrap();
    snooze(&mut store, sent, at(3600));
    snooze(&mut store, sent, at(7200));
    assert_eq!(store.snoozed_until(sent), Some(at(7200)), "put off again");
    assert_eq!(store.wake_snoozed(at(7200)), [sent]);
    assert!(in_scope(&store, Scope::Mailbox(WORK_INBOX)).contains(&sent));
    assert_eq!(store.snoozed_until(sent), None);
}

#[test]
fn a_snooze_holds_while_its_server_keeps_it_archived_and_ends_once_it_is_put_back_in_the_inbox_elsewhere() {
    let mut store = listed();
    let first = server::header("1", &["INBOX"], 10);
    store.apply_changes(HOME, upserts(inbox(), vec![first])).unwrap();
    let one = named(&store, HOME, "1");
    let until = server::at(3_600);
    let snooze = MailIntent::one(Action::Snooze { until }, one);
    store.apply(&snooze, server::at(0)).unwrap();
    let calls = store.claim(HOME, server::at(5));
    let renamed = vec![(reference("1"), reference("Archive/7"))];
    store.answer(&calls[0], Outcome::Done { renamed }, server::at(6));

    let placed = |remote: &str| ChangeSet {
        placements: vec![(reference("Archive/7"), vec![name(remote)])],
        ..ChangeSet::new(inbox())
    };
    store.apply_changes(HOME, placed("Archive")).unwrap();
    assert_eq!(store.snoozed_until(one), Some(until), "archived on its server, as it was");

    store.apply_changes(HOME, placed("INBOX")).unwrap();
    assert_eq!(*store.message(one).unwrap().mailboxes, [mailbox(&store, HOME, "INBOX")]);
    assert_eq!(store.snoozed_until(one), None, "back in the inbox already");
    assert!(store.wake_snoozed(until).is_empty(), "so it never comes back again, unread");
}

#[test]
fn snoozed_mail_filed_in_a_folder_elsewhere_stays_there_and_a_label_put_on_it_lets_it_come_back() {
    let mut store = listed();
    store.apply_changes(HOME, upserts(inbox(), vec![server::header("1", &["INBOX"], 10)])).unwrap();
    store.apply_changes(WORK, upserts(SyncScope::Account, vec![server::header("w1", &["INBOX"], 10)])).unwrap();
    let (one, labelled) = (named(&store, HOME, "1"), named(&store, WORK, "w1"));
    let until = server::at(3_600);
    store.apply(&MailIntent::new(Action::Snooze { until }, [one, labelled]), server::at(0)).unwrap();
    for account in [HOME, WORK] {
        let calls = store.claim(account, server::at(5));
        let renamed = calls[0].references.iter().map(|name| (name.clone(), name.clone())).collect();
        store.answer(&calls[0], Outcome::Done { renamed }, server::at(6));
    }

    let placed = |remote: &str, mailbox: &str| ChangeSet {
        placements: vec![(reference(remote), vec![name(mailbox)])],
        ..ChangeSet::new(SyncScope::Account)
    };
    store.apply_changes(HOME, placed("1", "Projects")).unwrap();
    store.apply_changes(WORK, placed("w1", "Label_1")).unwrap();
    assert_eq!((store.snoozed_until(one), store.snoozed_until(labelled)), (None, Some(until)));

    assert_eq!(store.wake_snoozed(until), [labelled]);
    assert_eq!(*store.message(one).unwrap().mailboxes, [mailbox(&store, HOME, "Projects")]);
}

#[test]
fn filing_a_conversation_anew_ends_the_snooze_of_what_lies_set_aside_of_it() {
    for action in [Action::Archive, Action::Trash, Action::MarkJunk] {
        let mut store = store();
        let first = newest(&mut store, WORK_INBOX);
        snooze(&mut store, first, at(3600));
        let answered = store.message(first).unwrap().clone();
        let reply = store
            .ingest(crate::NewMessage {
                account: answered.account,
                mailboxes: vec![WORK_INBOX],
                from: answered.from.clone(),
                subject: format!("Re: {}", answered.subject),
                received: at(60),
                in_reply_to: answered.message_id.clone(),
                references: answered.message_id.clone().into_iter().collect(),
                ..crate::NewMessage::default()
            })
            .unwrap();
        assert!(store.conversation_at(reply).contains(&first), "it answers what is snoozed");

        let reached = store.reach(&action, &[reply], &[store.conversation_at(reply)]);
        store.apply(&MailIntent::new(action.clone(), reached), at(120)).unwrap();
        assert!(store.wake_snoozed(at(3600)).is_empty(), "{action:?}: the person has dealt with the conversation");
    }
}

/// WORK's Inbox holding a conversation of two messages, "w1" and "w2", read: the older snoozed with
/// the newer until `until`, as the server was asked.
fn snoozed_conversation(until: i64) -> (MailStore, [MessageId; 2]) {
    let mut store = listed();
    let read = |header: Header| Header { flags: Flags::SEEN, ..header };
    let both = vec![read(plans("w1", None, 10)), read(plans("w2", Some("w1"), 20))];
    store.apply_changes(WORK, upserts(SyncScope::Account, both)).unwrap();
    let both = ["w1", "w2"].map(|remote| named(&store, WORK, remote));
    store.apply(&MailIntent::new(Action::Snooze { until: server::at(until) }, both), server::at(30)).unwrap();
    let calls = store.claim(WORK, server::at(35));
    store.answer(&calls[0], Outcome::Done { renamed: Vec::new() }, server::at(35));
    (store, both)
}

/// A message of WORK's about "Plans" in its Inbox, from Ploy, answering `answered` when it does.
fn plans(remote: &str, answered: Option<&str>, seconds: i64) -> Header {
    let in_reply_to = answered.map(|answered| format!("<{answered}@example.com>"));
    Header { subject: "Plans".to_owned(), in_reply_to, ..server::header(remote, &["INBOX"], seconds) }
}

fn is_read(store: &MailStore, id: MessageId) -> bool {
    store.message(id).unwrap().is_read()
}

#[test]
fn a_conversation_comes_back_with_its_newest_message_alone_unread() {
    let (mut store, [one, two]) = snoozed_conversation(3_600);
    let mut woken = store.wake_snoozed(server::at(3_600));
    woken.sort_unstable();
    assert_eq!(woken, [one, two]);
    assert_eq!((is_read(&store, one), is_read(&store, two)), (true, false));
    let work_inbox = Scope::Mailbox(mailbox(&store, WORK, "INBOX"));
    assert_eq!(in_scope(&store, work_inbox), [two, one]);
}

#[test]
fn an_answer_from_someone_else_brings_a_snoozed_conversation_back_as_it_was() {
    let (mut store, [one, two]) = snoozed_conversation(3_600);
    let work_inbox = Scope::Mailbox(mailbox(&store, WORK, "INBOX"));
    let mut come = |header: Header| {
        let applied = store.apply_changes(WORK, upserts(SyncScope::Account, vec![header])).unwrap();
        store.wake_answered(&applied.inserted, server::at(100));
        (in_scope(&store, work_inbox), store.snooze_due())
    };
    let due = Some(server::at(3_600));

    // Neither the person's own answer, sent elsewhere, nor one kept out of the Inbox.
    let own = Header { from: Address::new("Me", "me@work.example"), ..plans("w3", Some("w2"), 40) };
    let (listed, snoozed) = come(own);
    assert_eq!((listed.len(), snoozed), (1, due));
    let filed = Header { mailboxes: vec![name("Label_1")], ..plans("w4", Some("w2"), 41) };
    assert_eq!(come(filed).1, due);
    assert_eq!(come(Header { subject: "Else".to_owned(), ..plans("w5", None, 42) }).1, due, "another conversation");

    let (listed, snoozed) = come(plans("w6", Some("w2"), 50));
    assert!(listed.contains(&one) && listed.contains(&two), "back with the answer");
    assert_eq!(snoozed, None, "and never again at its time");
    assert!(is_read(&store, one) && is_read(&store, two), "the answer is what is unread");
    assert!(!is_read(&store, named(&store, WORK, "w6")));
}

/// What was done to a conversation is done to the mail of it found later: a snooze that is over isn't.
#[test]
fn a_conversation_back_before_its_time_leaves_what_comes_of_it_in_the_inbox() {
    let earlier = || plans("w0", None, 5);
    let after = |back: fn(&mut MailStore)| {
        let (mut store, [one, _]) = snoozed_conversation(3_600);
        let until = server::at(3_600);
        let snoozed = store.note_deed(one, Action::Snooze { until }, server::at(30)).unwrap();
        let read = store.note_deed(one, Action::MarkRead(true), server::at(31)).unwrap();
        back(&mut store);
        store.apply_changes(WORK, upserts(SyncScope::Account, vec![earlier()])).unwrap();
        let found = named(&store, WORK, "w0");
        store.do_deeds([snoozed, read], &[found], server::at(110));
        assert!(is_read(&store, found), "the rest of what was done stands");
        store.snoozed_until(found)
    };
    assert_eq!(after(|_| ()), Some(server::at(3_600)), "set aside with the rest");
    let answered = after(|store| {
        let answer = vec![plans("w6", Some("w2"), 50)];
        let applied = store.apply_changes(WORK, upserts(SyncScope::Account, answer)).unwrap();
        store.wake_answered(&applied.inserted, server::at(100));
    });
    assert_eq!(answered, None);
    let put_back = after(|store| {
        let back = vec![plans("w1", None, 10), plans("w2", Some("w1"), 20)];
        store.apply_changes(WORK, upserts(SyncScope::Account, back)).unwrap();
    });
    assert_eq!(put_back, None, "moved back to the Inbox on Gmail's own page");
}
