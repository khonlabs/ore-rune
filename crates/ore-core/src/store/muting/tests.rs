use super::*;
use crate::store::sync::tests::{HOME, at, header, inbox, mailbox, name, named, reference, store, upserts};
use crate::store::tests::{delete_forever, open_from, saved};
use crate::{Address, ChangeSet, Draft, DraftId, Header, OutboxId, Prefill, Scope, SyncScope, fixture};

/// A message its server calls `remote` in HOME's Inbox, answering `answers` when it does, written
/// to the person and someone else.
fn written(remote: &str, answers: Option<&str>, seconds: i64) -> Header {
    let mut header = header(remote, &["INBOX"], seconds);
    header.subject = "Plans".to_owned();
    header.cc = vec![Address::new("Nok", "nok@example.com")];
    if let Some(answered) = answers {
        header.subject = "Re: Plans".to_owned();
        header.in_reply_to = Some(format!("<{answered}@example.com>"));
        header.references = vec![format!("<{answered}@example.com>")];
    }
    header
}

/// `headers` come from HOME's server, as mail that arrived: what keeping muted conversations out of
/// the inbox leaves of it.
fn arrive(store: &mut MailStore, headers: Vec<Header>) -> Applied {
    let applied = store.apply_changes(HOME, upserts(inbox(), headers)).unwrap();
    let applied = Applied { arrived: applied.inserted.clone(), ..applied };
    store.keep_muted_out(applied, at(100))
}

fn in_inbox(store: &MailStore, id: MessageId) -> bool {
    store.messages_in(Scope::Mailbox(mailbox(store, HOME, "INBOX"))).contains(&id)
}

fn mute(store: &mut MailStore, ids: &[MessageId], muted: bool) -> crate::Undo {
    store.apply(&MailIntent::new(Action::Mute(muted), ids.iter().copied()), at(50)).unwrap()
}

#[test]
fn muting_archives_the_conversation_and_keeps_what_comes_to_it_out_of_the_inbox_unannounced() {
    let mut store = store();
    arrive(&mut store, vec![written("1", None, 10), written("other", None, 11)]);
    let (one, other) = (named(&store, HOME, "1"), named(&store, HOME, "other"));
    mute(&mut store, &[one], true);
    assert!(!in_inbox(&store, one), "archived, as the server hears it");
    assert!(store.is_muted(one) && !store.is_muted(other));

    let applied = arrive(&mut store, vec![written("2", Some("1"), 20), written("3", Some("other"), 21)]);
    let (two, three) = (named(&store, HOME, "2"), named(&store, HOME, "3"));
    assert_eq!(store.message(two).unwrap().thread, store.message(one).unwrap().thread, "the same conversation");
    assert!(!in_inbox(&store, two) && store.is_muted(two), "the answer skips the inbox");
    assert!(in_inbox(&store, three) && !store.is_muted(three), "another conversation comes in");
    assert_eq!(applied.inserted, [two, three], "both are new here");
    assert_eq!(applied.arrived, [three], "only the conversation not muted is new mail");
}

#[test]
fn mail_written_to_the_person_alone_comes_in_though_its_conversation_is_muted() {
    let mut store = store();
    arrive(&mut store, vec![written("1", None, 10)]);
    let one = named(&store, HOME, "1");
    mute(&mut store, &[one], true);

    let mut alone = written("2", Some("1"), 20);
    alone.cc.clear();
    let applied = arrive(&mut store, vec![alone]);
    let two = named(&store, HOME, "2");
    assert!(in_inbox(&store, two), "written to them alone");
    assert_eq!(applied.arrived, [two]);
    assert!(store.is_muted(two), "the conversation stays muted");
}

#[test]
fn unmuting_ends_the_muting_of_the_whole_conversation_and_leaves_it_where_it_is() {
    let mut store = store();
    arrive(&mut store, vec![written("1", None, 10)]);
    let one = named(&store, HOME, "1");
    mute(&mut store, &[one], true);
    arrive(&mut store, vec![written("2", Some("1"), 20)]);
    let two = named(&store, HOME, "2");

    let undo = mute(&mut store, &[one], false);
    assert!(!store.is_muted(one) && !store.is_muted(two), "muted while any of it was");
    assert!(!in_inbox(&store, one) && !in_inbox(&store, two), "still archived");
    store.undo(&undo, at(60));
    assert!(store.is_muted(one) && store.is_muted(two), "Undo mutes it again");

    mute(&mut store, &[one], false);
    let applied = arrive(&mut store, vec![written("3", Some("2"), 30)]);
    assert_eq!(applied.arrived, [named(&store, HOME, "3")], "unmuted, what comes arrives");
}

#[test]
fn undo_takes_back_the_mute_and_the_archive() {
    let mut store = store();
    arrive(&mut store, vec![written("1", None, 10)]);
    let one = named(&store, HOME, "1");
    let undo = mute(&mut store, &[one], true);
    assert_eq!(undo.messages().collect::<Vec<_>>(), [one], "each message once");
    store.undo(&undo, at(60));
    assert!(in_inbox(&store, one) && !store.is_muted(one));
}

/// Taken back, a mute lets in what it kept out meanwhile, but for what the person dealt with.
#[test]
fn undoing_a_mute_lets_in_what_came_to_the_conversation_meanwhile() {
    let mut store = store();
    arrive(&mut store, vec![written("1", None, 10)]);
    let one = named(&store, HOME, "1");
    let undo = mute(&mut store, &[one], true);
    arrive(&mut store, vec![written("2", Some("1"), 20), written("3", Some("1"), 21)]);
    let (two, three) = (named(&store, HOME, "2"), named(&store, HOME, "3"));
    assert!(!in_inbox(&store, two) && !in_inbox(&store, three));
    store.apply(&MailIntent::one(Action::Trash, three), at(55)).unwrap();

    store.undo(&undo, at(60));
    assert!(!store.is_muted(one), "no message of it is muted any more");
    assert!(in_inbox(&store, one) && in_inbox(&store, two));
    assert!(!in_inbox(&store, three), "thrown away since");
    let applied = arrive(&mut store, vec![written("4", Some("2"), 30)]);
    assert_eq!(applied.arrived, [named(&store, HOME, "4")], "and what comes next arrives");
}

/// A conversation muted before stays so when muting more of it is taken back.
#[test]
fn undoing_a_mute_of_a_conversation_muted_before_leaves_it_muted() {
    let mut store = store();
    arrive(&mut store, vec![written("1", None, 10)]);
    let one = named(&store, HOME, "1");
    mute(&mut store, &[one], true);
    let mut alone = written("2", Some("1"), 20);
    alone.cc.clear();
    arrive(&mut store, vec![alone]);
    let two = named(&store, HOME, "2");
    let undo = mute(&mut store, &[two], true);
    store.undo(&undo, at(60));
    assert!(in_inbox(&store, two), "back where it was");
    assert!(store.is_muted(one) && !in_inbox(&store, one));
}

#[test]
fn a_muted_message_another_device_moves_to_the_inbox_stays_there() {
    let mut store = store();
    arrive(&mut store, vec![written("1", None, 10)]);
    let one = named(&store, HOME, "1");
    mute(&mut store, &[one], true);
    let moved = Header { reference: reference("2"), ..written("1", None, 10) };
    arrive(&mut store, vec![moved, written("3", Some("1"), 20)]);
    assert!(in_inbox(&store, named(&store, HOME, "2")), "it is where the person put it");
    assert!(!in_inbox(&store, named(&store, HOME, "3")), "the answer skips the inbox");
}

/// As mail does that is written to the person and to a list they are on.
#[test]
fn an_answer_that_comes_twice_at_once_skips_the_inbox_both_times() {
    let mut store = store();
    arrive(&mut store, vec![written("1", None, 10)]);
    let one = named(&store, HOME, "1");
    mute(&mut store, &[one], true);
    let again = Header { reference: reference("3"), ..written("2", Some("1"), 20) };
    let applied = arrive(&mut store, vec![written("2", Some("1"), 20), again]);
    let copies = ["2", "3"].map(|name| named(&store, HOME, name));
    assert!(copies.iter().all(|copy| !in_inbox(&store, *copy)));
    assert_eq!(applied.arrived, []);
}

/// A message another device moves is another by its server's word, and may be here before the one it was
/// is gone.
#[test]
fn a_conversation_stays_muted_while_any_of_it_is_here() {
    let mut store = store();
    arrive(&mut store, vec![written("1", None, 10)]);
    let one = named(&store, HOME, "1");
    mute(&mut store, &[one], true);
    let moved = Header { mailboxes: vec![name("Archive")], ..written("2", Some("1"), 10) };
    let archive = SyncScope::Mailbox(name("Archive"));
    store.apply_changes(HOME, upserts(archive, vec![moved])).unwrap();
    let gone = ChangeSet { vanished: vec![reference("1")], ..ChangeSet::new(inbox()) };
    store.apply_changes(HOME, gone).unwrap();
    assert!(store.message(one).is_none());

    let two = named(&store, HOME, "2");
    assert!(store.is_muted(two));
    arrive(&mut store, vec![written("3", Some("2"), 20)]);
    assert!(!in_inbox(&store, named(&store, HOME, "3")), "the answer skips the inbox");
    mute(&mut store, &[two], false);
    assert!(!store.is_muted(two));
}

#[test]
fn mutes_are_saved_and_go_with_their_message() {
    let mut store = store();
    arrive(&mut store, vec![written("1", None, 10)]);
    let one = named(&store, HOME, "1");
    store.take_changes();
    mute(&mut store, &[one], true);
    assert!(store.take_changes().muted(one));

    let mut whole = crate::store::sync::tests::listed();
    arrive(&mut whole, vec![written("1", None, 10)]);
    mute(&mut whole, &[one], true);
    let mut restored = open_from(saved(&whole.take_changes())).unwrap();
    assert!(restored.is_muted(one));

    delete_forever(&mut restored, &[one], at(70));
    assert!(restored.mutes.is_empty(), "gone with it");
}

/// A message filed in Drafts, that answers the message `answers` where it does, muted with all its conversation
/// and scheduled to go.
fn scheduled(store: &mut MailStore, answers: Option<MessageId>) -> OutboxId {
    let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(HOME).unwrap());
    draft.to = "ploy@example.com".to_owned();
    if let Some(message) = answers.and_then(|id| store.message(id)) {
        draft.subject = format!("Re: {}", message.subject);
        draft.in_reply_to = message.message_id.as_deref().map(str::to_owned);
        draft.references.extend(draft.in_reply_to.clone());
    }
    let filed = store.save_draft(draft.clone(), None, fixture::stamp(at(20))).unwrap();
    let conversation: Vec<MessageId> = answers.into_iter().chain([filed]).collect();
    assert_eq!(store.threads.members(store.message(filed).unwrap().thread).len(), conversation.len());
    mute(store, &conversation, true);
    store.schedule(draft, fixture::stamp(at(60)), at(9_000)).unwrap()
}

/// What message `id`, taken back, is filed in Drafts as again.
fn taken_back(store: &mut MailStore, id: OutboxId) -> MessageId {
    let draft = store.take_back(id).unwrap();
    store.save_draft(draft, None, fixture::stamp(at(80))).unwrap()
}

#[test]
fn an_answer_taken_back_leaves_its_conversation_muted_only_while_the_person_does() {
    for is_unmuted in [false, true] {
        let mut store = store();
        arrive(&mut store, vec![written("1", None, 10)]);
        let one = named(&store, HOME, "1");
        let id = scheduled(&mut store, Some(one));
        assert!(store.is_muted(one), "without the answer too");
        if is_unmuted {
            mute(&mut store, &[one], false);
        }
        let answer = taken_back(&mut store, id);
        assert_eq!((store.is_muted(one), store.is_muted(answer)), (!is_unmuted, !is_unmuted));
    }
}

#[test]
fn a_conversation_that_is_all_in_the_outbox_is_muted_again_as_it_is_taken_back() {
    let mut store = store();
    let id = scheduled(&mut store, None);
    let draft = taken_back(&mut store, id);
    assert!(store.is_muted(draft));
}
