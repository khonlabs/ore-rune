use std::sync::Arc;

use super::*;
use crate::fixture::{self, PERSONAL, PERSONAL_DRAFTS, PERSONAL_INBOX, PERSONAL_SENT};
use crate::store::sync::tests::{HOME, WORK, header, named, upserts};
use crate::store::tests::open_from;
use crate::{
    AccountId, Action, Address, ChangeSet, DraftId, Flags, Header, MailIntent, OutgoingAttachment, Phase, Prefill,
    RemoteMailbox, Saved, Scope, SyncScope, Unsendable, Went, outbox::Failure,
};

pub(in crate::store) mod by_draft;
mod signed_out;

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(fixture::DAY0.as_second() + seconds).unwrap()
}

pub(in crate::store) fn stamp() -> Stamp {
    Stamp { date: at(0), unique: 7 }
}

/// What a server says that took a message handed over as `message_id`, and doesn't say what it
/// calls the copy it keeps.
pub(in crate::store) fn unnamed(message_id: &str) -> Receipt {
    Receipt { message_id: message_id.to_owned(), kept_as: None }
}

/// The Message-ID message `id` of `store` is handed over with.
pub(in crate::store) fn message_id(store: &MailStore, id: OutboxId) -> String {
    let queued = store.queued(id).unwrap();
    queued.message_id(store.account(queued.account()).unwrap())
}

fn store() -> MailStore {
    let mut store = fixture::demo();
    store.take_changes();
    store
}

/// A reply to the newest message in the personal inbox, kept in Drafts, carrying a file.
fn reply(store: &mut MailStore) -> (Draft, MessageId) {
    let answered = store.messages_in(Scope::Mailbox(PERSONAL_INBOX))[0];
    let original = store.message(answered).unwrap().clone();
    let prefill = Prefill {
        in_reply_to: original.message_id.as_deref().map(str::to_owned),
        references: original.message_id.iter().map(|id| id.to_string()).collect(),
        ..Prefill::default()
    };
    let mut draft = Draft::start(DraftId::new("D-1"), &prefill, store.account(PERSONAL).unwrap());
    draft.to = "Ploy Srisuk <ploy@ore.example>".to_owned();
    draft.bcc = "anan@example.org".to_owned();
    draft.subject = format!("Re: {}", original.subject);
    draft.text.insert_str(0, "Sounds good.");
    draft.files.push(OutgoingAttachment {
        name: "plan.txt".to_owned(),
        mime_type: "text/plain".to_owned(),
        data: Arc::from(&b"step one"[..]),
    });
    store.save_draft(draft.clone(), None, fixture::stamp(at(0))).unwrap();
    store.take_changes();
    (draft, answered)
}

fn in_mailbox(store: &MailStore, mailbox: crate::MailboxId) -> Vec<MessageId> {
    store.messages_in(Scope::Mailbox(mailbox))
}

fn phase(store: &MailStore, id: OutboxId) -> Phase {
    store.queued(id).unwrap().phase.clone()
}

/// A store with the reply queued at 0, held five seconds, and on its way.
fn sending() -> (MailStore, OutboxId, MessageId) {
    let mut store = store();
    let (draft, answered) = reply(&mut store);
    let id = store.queue(draft, stamp(), at(5)).unwrap();
    assert_eq!(store.ask_due(at(5)), [id]);
    store.take_changes();
    (store, id, answered)
}

#[test]
fn a_message_sent_leaves_drafts_and_waits_held_in_the_outbox() {
    let mut store = store();
    let (draft, _) = reply(&mut store);
    let filed = store.draft_message(&draft.id).unwrap();

    let id = store.queue(draft.clone(), stamp(), at(5)).unwrap();
    assert!(!in_mailbox(&store, PERSONAL_DRAFTS).contains(&filed), "gone from Drafts");
    assert!(store.message(filed).is_none() && store.draft_message(&draft.id).is_none());
    let queued = store.queued(id).unwrap();
    assert_eq!((&queued.draft, queued.stamp, &queued.phase), (&draft, stamp(), &Phase::Held { until: at(5) }));
    assert_eq!(queued.account(), PERSONAL);
    assert_eq!(store.outbox().map(|q| q.id).collect::<Vec<_>>(), [id]);
    assert_eq!(store.outbox_due(), Some(at(5)));

    let changes = store.take_changes();
    assert_eq!(changes.queued().map(|q| q.id).collect::<Vec<_>>(), [id]);
    assert_eq!(changes.removed().collect::<Vec<_>>(), [filed], "the draft's copy goes with it");
}

#[test]
fn a_message_that_cant_go_as_it_is_is_not_queued() {
    let mut store = store();
    let (mut draft, _) = reply(&mut store);
    let filed = store.draft_message(&draft.id).unwrap();
    draft.to = "bob".to_owned();
    assert_eq!(
        store.queue(draft.clone(), stamp(), at(5)),
        Err(StoreError::Unsendable(Unsendable::Unreadable(vec!["bob".to_owned()])))
    );
    draft.account = AccountId(99);
    assert_eq!(store.queue(draft, stamp(), at(5)), Err(StoreError::UnknownAccount(AccountId(99))));
    assert!(store.message(filed).is_some(), "still in Drafts");
    assert_eq!(store.outbox().count(), 0);
    assert!(store.take_changes().is_empty());
}

#[test]
fn messages_go_once_their_hold_ends_oldest_first() {
    let mut store = store();
    let (draft, _) = reply(&mut store);
    let first = store.queue(draft.clone(), stamp(), at(5)).unwrap();
    let second = store.queue(Draft { id: DraftId::new("D-2"), ..draft }, stamp(), at(3)).unwrap();
    assert_eq!(store.outbox_due(), Some(at(3)), "the hold that ends first");

    assert!(store.ask_due(at(2)).is_empty());
    assert_eq!(store.ask_due(at(5)), [first], "in the order they were sent");
    assert_eq!(phase(&store, first), Phase::Sending { tries: 1, maybe_sent: false, name: None });
    assert_eq!(store.outbox_due(), None, "the server is at one");
    assert!(store.ask_due(at(99)).is_empty(), "handed over once");
    assert_eq!(phase(&store, second), Phase::Held { until: at(3) }, "in line, it can still be taken back");
    assert!(store.is_going(second, at(99)) && !store.is_going(second, at(2)));

    store.delivered(first, &unnamed("abc@ore.example"), at(100));
    assert_eq!(store.outbox_due(), Some(at(3)), "at once");
    assert_eq!(store.ask_due(at(100)), [second]);
}

#[test]
fn an_accounts_messages_wait_in_line_for_its_own_server_alone() {
    let mut store = filing();
    let [home, work] = [HOME, WORK].map(|account| sending_from(&mut store, account));
    let queue = |store: &mut MailStore, account, name: &str| {
        let mut draft = Draft::start(DraftId::new(name), &Prefill::default(), store.account(account).unwrap());
        draft.to = "ploy@ore.example".to_owned();
        store.queue(draft, stamp(), at(6)).unwrap()
    };
    let next = queue(&mut store, HOME, "D-10");
    let elsewhere = queue(&mut store, WORK, "D-11");
    assert!(store.ask_due(at(7)).is_empty(), "each server is at one");
    store.not_delivered(work, Failure::Later("Server busy.".to_owned()), at(8));
    assert_eq!(store.ask_due(at(8)), [elsewhere], "one put off holds no other back");

    store.delivered(home, &unnamed("abc@home.example"), at(9)).unwrap();
    assert_eq!(store.ask_due(at(30)), [next], "a message goes before the copy of the last is filed");
    store.delivered(next, &unnamed("abd@home.example"), at(31)).unwrap();
    assert_eq!(store.ask_due(at(31)), [home], "its copy, a moment later");
}

#[test]
fn closing_ends_every_hold_and_leaves_the_rest_as_they_are() {
    let (mut store, sending_id, _) = sending();
    let draft = store.queued(sending_id).unwrap().draft.clone();
    let first = store.queue(Draft { id: DraftId::new("D-2"), ..draft.clone() }, stamp(), at(50)).unwrap();
    let second = store.queue(Draft { id: DraftId::new("D-3"), ..draft }, stamp(), at(40)).unwrap();
    store.take_changes();

    store.end_holds(at(6));
    for id in [first, second] {
        assert_eq!(phase(&store, id), Phase::Held { until: at(6) });
    }
    let kept: Vec<OutboxId> = store.take_changes().queued().map(|queued| queued.id).collect();
    assert_eq!(kept, [first, second], "kept as they now are");
    assert_eq!(phase(&store, sending_id), Phase::Sending { tries: 1, maybe_sent: false, name: None });
    for next in [first, second] {
        assert!(store.ask_due(at(6)).is_empty(), "one at a time");
        let before = store.outbox().find(|queued| queued.phase.is_under_way()).unwrap().id;
        store.delivered(before, &unnamed("abc@ore.example"), at(6));
        assert_eq!(store.ask_due(at(6)), [next], "in the order they were sent");
    }
}

#[test]
fn a_message_delivered_is_filed_in_sent_in_its_conversation() {
    let (mut store, id, answered) = sending();
    let copy = store.delivered(id, &unnamed("abc@ore.example"), at(6)).unwrap();

    assert_eq!(store.outbox().count(), 0);
    assert_eq!(in_mailbox(&store, PERSONAL_SENT)[0], copy, "the newest in Sent");
    let sent = store.message(copy).unwrap();
    assert_eq!(*sent.from, Address::new("Nok Chaiyo", "nok@example.com"));
    assert_eq!(*sent.to, [Address::new("Ploy Srisuk", "ploy@ore.example")]);
    assert_eq!(*sent.bcc, [Address::email("anan@example.org")], "the sender's copy names Bcc");
    assert_eq!(sent.message_id.as_deref(), Some("abc@ore.example"));
    assert_eq!(sent.received, at(6));
    assert!(sent.is_read() && !sent.flags.contains(Flags::DRAFT));
    assert_eq!(sent.preview, "Sounds good.");
    assert_eq!(sent.files().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["plan.txt"]);
    assert!(store.conversation(answered).contains(&copy), "with the message it answers");
    assert!(store.message(answered).unwrap().flags.contains(Flags::ANSWERED), "which is marked answered");

    let changes = store.take_changes();
    assert_eq!(changes.unqueued().collect::<Vec<_>>(), [id]);
    assert_eq!(changes.messages().map(|m| m.id).collect::<Vec<_>>(), [answered, copy]);
    assert!(changes.body(copy).unwrap().plain.starts_with("Sounds good."));
    assert_eq!(changes.file(copy, "1").map(|data| &data[..]), Some(&b"step one"[..]));
}

#[test]
fn a_message_answered_is_marked_so_on_its_server_from_whichever_account_the_answer_goes() {
    let mut store = filing();
    let inbox = SyncScope::Mailbox(crate::RemoteMailboxId::new("INBOX"));
    store.apply_changes(HOME, upserts(inbox, vec![header("1", &["INBOX"], 0)])).unwrap();
    let asked = named(&store, HOME, "1");

    let prefill = Prefill { in_reply_to: named_as(&store, asked), ..Prefill::default() };
    let mut draft = Draft::start(DraftId::new("D-9"), &prefill, store.account(WORK).unwrap());
    draft.to = "ploy@ore.example".to_owned();
    let id = store.queue(draft, stamp(), at(0)).unwrap();
    store.ask_due(at(5));
    assert!(!store.message(asked).unwrap().flags.contains(Flags::ANSWERED), "not before it went");
    store.delivered(id, &unnamed("abc@work.example"), at(6)).unwrap();

    assert!(store.message(asked).unwrap().flags.contains(Flags::ANSWERED));
    let [call] = &store.claim(HOME, at(60))[..] else { panic!("its server is asked") };
    let change = crate::Change { set: Flags::ANSWERED, clear: Flags::empty(), refile: None };
    assert_eq!(call.work, crate::Work::Change(change));
}

#[test]
fn a_message_not_on_its_way_isnt_delivered() {
    let mut store = store();
    let (draft, _) = reply(&mut store);
    let id = store.queue(draft, stamp(), at(5)).unwrap();
    assert_eq!(store.delivered(id, &unnamed("abc@ore.example"), at(6)), None);
    assert_eq!(phase(&store, id), Phase::Held { until: at(5) });
    assert_eq!(store.delivered(OutboxId(99), &unnamed("abc@ore.example"), at(6)), None);
}

/// The `Message-ID` of a message, for an answer to name.
fn named_as(store: &MailStore, message: MessageId) -> Option<String> {
    store.message(message).unwrap().message_id.as_deref().map(str::to_owned)
}

/// A message of WORK's (Gmail) answering one in HOME's Inbox, on its way by the name its server gave it;
/// and the one it answers.
fn answering() -> (MailStore, OutboxId, MessageId) {
    let mut store = filing();
    let inbox = SyncScope::Mailbox(crate::RemoteMailboxId::new("INBOX"));
    store.apply_changes(HOME, upserts(inbox, vec![header("1", &["INBOX"], 0)])).unwrap();
    let asked = named(&store, HOME, "1");
    let prefill = Prefill { in_reply_to: named_as(&store, asked), ..Prefill::default() };
    let mut draft = Draft::start(DraftId::new("D-9"), &prefill, store.account(WORK).unwrap());
    draft.to = "ploy@ore.example".to_owned();
    let id = store.queue(draft, stamp(), at(0)).unwrap();
    assert_eq!(store.ask_due(at(5)), [id]);
    assert!(store.prepared(id, crate::RemoteRef::new("U1"), at(5)));
    (store, id, asked)
}

fn lost(store: &mut MailStore, id: OutboxId) {
    assert!(store.not_delivered(id, Failure::Uncertain("The connection was lost.".to_owned()), at(6)));
}

/// WORK's server lists `header` as well.
fn lists(store: &mut MailStore, header: Header) {
    store.apply_changes(WORK, upserts(SyncScope::Account, vec![header])).unwrap();
}

#[test]
fn a_message_that_may_have_gone_went_once_its_server_lists_its_copy() {
    // Under the Message-ID it was handed over with, or, as Gmail sends some, under one of the
    // server's own that says which that was.
    for renamed in [false, true] {
        let (mut store, id, asked) = answering();
        let ours = message_id(&store, id);
        lost(&mut store, id);
        store.take_changes();

        let copy = header("sent-1", &["SENT"], 6);
        let copy = if renamed {
            Header { original_message_id: Some(ours), ..copy }
        } else {
            Header { message_id: Some(format!("<{ours}>")), ..copy }
        };
        lists(&mut store, copy);
        assert_eq!(store.outbox().count(), 0, "renamed: {renamed}");
        assert_eq!(store.messages_in(Scope::AllSent), [named(&store, WORK, "sent-1")], "there once");
        assert!(store.message(asked).unwrap().flags.contains(Flags::ANSWERED));
        assert_eq!(store.outbox_due(), None, "nothing is left to send or to file");
        assert_eq!(store.take_changes().unqueued().collect::<Vec<_>>(), [id], "nor kept on the disk");
        assert_eq!(store.take_went().iter().map(|went| went.id).collect::<Vec<_>>(), [id], "the person is told");
    }
}

#[test]
fn a_message_that_went_is_told_of_once_and_one_thrown_away_never() {
    let (mut store, id, _) = sending();
    let queued = store.queued(id).unwrap().clone();
    let thrown = store.queue(Draft { id: DraftId::new("D-2"), ..queued.draft.clone() }, stamp(), at(5)).unwrap();
    store.take_back(thrown).unwrap();
    let ours = message_id(&store, id);
    store.delivered(id, &unnamed("abc@ore.example"), at(6));

    let subject = queued.draft.subject;
    assert_eq!(store.take_went(), [Went { id, account: PERSONAL, subject, message_id: ours }]);
    assert!(store.take_went().is_empty());
}

#[test]
fn a_message_that_may_have_gone_is_known_by_its_message_id_in_sent_alone() {
    let (mut store, id, _) = answering();
    let ours = message_id(&store, id);
    lost(&mut store, id);
    let subject = store.queued(id).unwrap().draft.subject.clone();
    lists(&mut store, Header { subject, ..header("sent-1", &["SENT"], 6) });
    lists(&mut store, Header { message_id: Some(ours), ..header("inbox-1", &["INBOX"], 6) });
    assert!(phase(&store, id).maybe_sent(), "neither is the copy its server kept of it");
}

#[test]
fn a_try_under_way_as_the_copy_is_listed_changes_nothing_whatever_comes_of_it() {
    let refused = Failure::Refused("Mailbox full.".to_owned());
    for taken in [false, true] {
        let (mut store, id, _) = answering();
        let ours = message_id(&store, id);
        lost(&mut store, id);
        assert_eq!(store.ask_due(at(11)), [id], "its server is asked what became of it");
        assert!(store.not_settled(id, Look::Unsent, at(11)));
        assert_eq!(store.ask_due(at(26)), [id], "and it is sent again");
        lists(&mut store, Header { message_id: Some(ours.clone()), ..header("sent-1", &["SENT"], 6) });
        assert_eq!(store.queued(id), None);

        if taken {
            assert_eq!(store.delivered(id, &unnamed(&ours), at(27)), None, "no stand-in beside the copy");
        } else {
            assert!(!store.not_delivered(id, refused.clone(), at(27)), "nothing to tell the person of");
        }
        assert_eq!((store.outbox().count(), store.messages_in(Scope::AllSent).len()), (0, 1), "taken: {taken}");
    }
}

#[test]
fn a_try_that_fails_for_now_is_made_again_when_due() {
    let (mut store, id, _) = sending();
    assert!(store.not_delivered(id, Failure::Later("No connection.".to_owned()), at(6)));
    assert_eq!(
        phase(&store, id),
        Phase::Retrying {
            at: at(21),
            tries: 1,
            error: "No connection.".to_owned(),
            maybe_sent: false,
            left: Left::Nothing
        }
    );
    assert_eq!(store.outbox_due(), Some(at(21)));
    let kept: Vec<Phase> = store.take_changes().queued().map(|q| q.phase.clone()).collect();
    assert_eq!(kept, [phase(&store, id)], "kept as it now is");

    assert!(store.ask_due(at(20)).is_empty());
    assert_eq!(store.ask_due(at(21)), [id]);
    assert_eq!(phase(&store, id), Phase::Sending { tries: 2, maybe_sent: false, name: None });
}

#[test]
fn a_message_refused_waits_to_be_sent_again_or_withdrawn() {
    let (mut store, id, _) = sending();
    assert!(store.not_delivered(id, Failure::Refused("Mailbox full.".to_owned()), at(6)));
    assert_eq!(store.outbox_due(), None, "never tried again on its own");
    assert!(store.ask_due(at(99_999)).is_empty());

    assert!(store.send_now(id, at(40)));
    assert_eq!(store.queued(id).unwrap().stamp, Stamp { date: at(40), ..stamp() }, "none of it went: dated anew");
    assert_eq!(store.ask_due(at(40)), [id]);
    assert_eq!(phase(&store, id), Phase::Sending { tries: 2, maybe_sent: false, name: None });
    assert!(!store.send_now(id, at(40)), "already on its way");
    assert_eq!(store.withdraw(id), None, "on its way");

    store.not_delivered(id, Failure::Uncertain("The connection dropped.".to_owned()), at(7));
    let draft = store.withdraw(id).unwrap();
    assert_eq!(draft.id, DraftId::new("D-1"));
    assert_eq!(store.outbox().count(), 0);
    assert_eq!(store.take_changes().unqueued().collect::<Vec<_>>(), [id]);
}

#[test]
fn a_message_is_taken_back_only_while_it_is_held() {
    let mut store = store();
    let (draft, _) = reply(&mut store);
    let id = store.queue(draft.clone(), stamp(), at(5)).unwrap();
    assert_eq!(store.withdraw(id), None, "held, it is taken back");
    assert_eq!(store.take_back(id), Some(draft));
    assert_eq!(store.outbox().count(), 0);
    assert_eq!(store.take_back(id), None, "gone");

    let (mut store, id, _) = sending();
    assert_eq!(store.take_back(id), None, "on its way");
    assert!(store.queued(id).is_some());
}

#[test]
fn a_message_taken_back_is_put_back_in_drafts_as_the_person_had_it_there() {
    let mut store = store();
    let (draft, _) = reply(&mut store);
    let filed = store.draft_message(&draft.id).unwrap();
    store.apply(&MailIntent::one(Action::Flag(true), filed), at(0)).unwrap();
    store.set_snooze(filed, Some(at(9_000)));
    store.set_muted(filed, true);
    let marks = |store: &MailStore, id| {
        (store.message(id).unwrap().is_flagged(), store.snoozed_until(id), store.mutes.contains(&id))
    };
    for by in [MailStore::take_back, MailStore::withdraw] {
        let id = store.schedule(draft.clone(), stamp(), at(3600)).unwrap();
        let back = by(&mut store, id).unwrap();
        let filed = store.save_draft(back, None, stamp()).unwrap();
        assert_eq!(marks(&store, filed), (true, Some(at(9_000)), true));
    }

    let id = store.queue(draft.clone(), stamp(), at(0)).unwrap();
    assert_eq!(store.ask_due(at(1)), [id]);
    store.delivered(id, &unnamed("<sent@ore.example>"), at(2)).unwrap();
    let anew = store.save_draft(draft, None, stamp()).unwrap();
    assert_eq!(marks(&store, anew), (false, None, false), "gone, it leaves nothing behind");
}

#[test]
fn a_message_scheduled_waits_for_its_time_and_is_dated_when_it_goes() {
    let mut store = store();
    let (draft, _) = reply(&mut store);
    let filed = store.draft_message(&draft.id).unwrap();
    let id = store.schedule(draft, stamp(), at(3600)).unwrap();
    assert!(!in_mailbox(&store, PERSONAL_DRAFTS).contains(&filed), "gone from Drafts");
    assert_eq!(phase(&store, id), Phase::Scheduled { at: at(3600) });
    assert_eq!(store.outbox_due(), Some(at(3600)));
    store.end_holds(at(60));
    assert_eq!(phase(&store, id), Phase::Scheduled { at: at(3600) }, "closing Ore leaves it for its time");
    assert!(store.ask_due(at(3599)).is_empty());

    assert_eq!(store.ask_due(at(7200)), [id], "Ore opened after its time: it goes at once");
    assert_eq!(store.queued(id).unwrap().stamp, Stamp { date: at(7200), ..stamp() }, "dated as it goes");
}

#[test]
fn a_message_scheduled_is_sent_now_or_taken_back_by_the_person() {
    let mut store = store();
    let (draft, _) = reply(&mut store);
    let id = store.schedule(draft.clone(), stamp(), at(3600)).unwrap();
    assert!(store.send_now(id, at(60)));
    assert_eq!(store.ask_due(at(60)), [id]);
    assert_eq!(phase(&store, id), Phase::Sending { tries: 1, maybe_sent: false, name: None });
    assert_eq!(store.queued(id).unwrap().stamp.date, at(60));

    let id = store.schedule(Draft { id: DraftId::new("D-2"), ..draft.clone() }, stamp(), at(3600)).unwrap();
    assert_eq!(store.withdraw(id).map(|draft| draft.id), Some(DraftId::new("D-2")), "Edit");
    let id = store.schedule(draft.clone(), stamp(), at(3600)).unwrap();
    assert_eq!(store.take_back(id), Some(draft), "Undo");
}

#[test]
fn the_outbox_is_saved_and_a_try_cut_short_waits_for_the_person() {
    let (mut store, sending_id, _) = sending();
    let held_draft = Draft { id: DraftId::new("D-2"), ..store.queued(sending_id).unwrap().draft.clone() };
    let held = store.queue(held_draft, stamp(), at(50)).unwrap();
    let saved = Saved {
        accounts: store.accounts().iter().map(|a| (a.clone(), store.mailboxes_of(a.id).cloned().collect())).collect(),
        outbox: store.outbox().cloned().collect(),
        ..Saved::default()
    };

    let mut restored = open_from(saved.clone()).unwrap();
    assert!(restored.take_changes().is_empty(), "nothing to save");
    assert_eq!(phase(&restored, held), Phase::Held { until: at(50) });
    let Phase::Unsent { tries: 1, maybe_sent: true, .. } = phase(&restored, sending_id) else {
        panic!("it may have arrived")
    };
    let draft = Draft { id: DraftId::new("D-3"), ..restored.queued(held).unwrap().draft.clone() };
    let next = restored.queue(draft, stamp(), at(60)).unwrap();
    assert!(next > held, "a new id");

    let mut twice = saved.clone();
    twice.outbox.push(saved.outbox[0].clone());
    assert_eq!(open_from(twice).err(), Some(StoreError::DuplicateQueued(sending_id)));
    let mut orphan = saved;
    orphan.outbox[0].draft.account = AccountId(99);
    assert_eq!(open_from(orphan).err(), Some(StoreError::UnknownAccount(AccountId(99))));
}

#[test]
fn a_later_change_to_a_message_in_the_outbox_stands() {
    let (mut store, id, _) = sending();
    store.not_delivered(id, Failure::Later("No connection.".to_owned()), at(6));
    let mut changes = store.take_changes();
    store.withdraw(id);
    changes.merge(store.take_changes());
    assert_eq!(changes.queued().count(), 0);
    assert_eq!(changes.unqueued().collect::<Vec<_>>(), [id]);
}

/// HOME (IMAP, whose server keeps no copy of what it sends) with a Sent on its server, and WORK
/// (Gmail, whose server does) with one, nothing to save.
pub(in crate::store) fn filing() -> MailStore {
    use crate::store::sync::tests::{home_listing, listed, name, work_listing};
    let mut store = listed();
    let with_sent = |mut listing: Vec<RemoteMailbox>, remote: &str| {
        listing.push(RemoteMailbox::new(name(remote), MailboxRole::Sent, remote));
        listing
    };
    store.replace_mailboxes(HOME, with_sent(home_listing(), "Sent")).unwrap();
    store.replace_mailboxes(WORK, with_sent(work_listing(), "SENT")).unwrap();
    store.take_changes();
    store
}

/// A message from `account` of `store` put in the outbox at 0 and on its way at 5.
pub(in crate::store) fn sending_from(store: &mut MailStore, account: AccountId) -> OutboxId {
    let mut draft = Draft::start(DraftId::new("D-9"), &Prefill::default(), store.account(account).unwrap());
    draft.to = "ploy@ore.example".to_owned();
    draft.subject = "Lunch".to_owned();
    let id = store.queue(draft, stamp(), at(0)).unwrap();
    assert_eq!(store.ask_due(at(5)), [id]);
    store.take_changes();
    id
}

fn stage(store: &MailStore, id: OutboxId) -> Stage {
    store.sent_copy(id).unwrap().stage
}

#[test]
fn a_message_whose_server_keeps_no_copy_is_filed_in_its_sent_too() {
    let mut store = filing();
    let id = sending_from(&mut store, HOME);
    let queued = store.queued(id).unwrap().clone();
    let filed = store.delivered(id, &unnamed("abc@home.example"), at(6)).unwrap();

    let sent = store.mailbox_with_role(HOME, MailboxRole::Sent).unwrap().id;
    assert_eq!(in_mailbox(&store, sent), [filed], "filed here at once");
    assert_eq!(store.outbox().count(), 0, "gone, as far as the person can tell");
    let copy = store.sent_copy(id).unwrap();
    assert_eq!((&copy.draft, copy.stamp, copy.stage), (&queued.draft, queued.stamp, Stage::first(at(16))));
    assert_eq!(copy.account(), HOME);
    assert_eq!(store.sent_copies().map(|copy| copy.id).collect::<Vec<_>>(), [id]);
    assert_eq!(store.outbox_due(), Some(at(16)), "once its server had the time to file one itself");
    let changes = store.take_changes();
    assert_eq!(changes.sent_copies().map(|c| c.id).collect::<Vec<_>>(), [id], "kept to file");
    assert_eq!((changes.queued().count(), changes.unqueued().count()), (0, 0));

    assert!(store.ask_due(at(15)).is_empty());
    assert_eq!(store.ask_due(at(16)), [id]);
    assert_eq!(stage(&store, id), Stage::Asked { since: at(16), tries: 1 });
    assert_eq!(store.outbox_due(), None, "on its way");
    assert!(store.ask_due(at(99)).is_empty(), "handed over once");
    assert_eq!(store.take_changes().sent_copies().map(|c| c.stage).collect::<Vec<_>>(), [stage(&store, id)]);

    store.copy_filed(id);
    assert_eq!(store.sent_copy(id), None);
    assert_eq!(store.take_changes().unqueued().collect::<Vec<_>>(), [id], "nothing more to do");
    store.copy_filed(id);
    assert!(store.take_changes().is_empty(), "filed once");
}

#[test]
fn closing_files_a_copy_at_once_unless_it_waits_to_be_tried_again() {
    let mut store = filing();
    let id = sending_from(&mut store, HOME);
    store.delivered(id, &unnamed("abc@home.example"), at(6));
    store.take_changes();

    store.end_holds(at(7));
    assert_eq!(store.ask_due(at(7)), [id], "no one is there to file it once Ore goes");
    assert_eq!(store.take_changes().sent_copies().count(), 1);
    store.copy_not_filed(id, &ServerError::Unavailable("No connection.".to_owned()), at(8));
    store.end_holds(at(9));
    assert!(store.ask_due(at(9)).is_empty(), "closing doesn't wait for a server that is away");
}

#[test]
fn a_copy_not_filed_for_now_is_tried_again_and_one_turned_down_is_given_up() {
    let mut store = filing();
    let id = sending_from(&mut store, HOME);
    store.delivered(id, &unnamed("abc@home.example"), at(6));
    store.ask_due(at(16));
    store.take_changes();

    let busy = ServerError::Unavailable("No connection.".to_owned());
    assert_eq!(store.copy_not_filed(id, &busy, at(17)), None);
    assert_eq!(stage(&store, id), Stage::Due { at: at(32), tries: 1 }, "later, as requests are");
    assert_eq!(store.outbox_due(), Some(at(32)));
    assert_eq!(store.take_changes().sent_copies().count(), 1);
    assert_eq!(store.copy_not_filed(id, &busy, at(18)), None);
    assert!(store.take_changes().is_empty(), "not asked: nothing came back");

    assert_eq!(store.ask_due(at(32)), [id]);
    let signed_out = ServerError::SignInRefused("Wrong password.".to_owned());
    assert_eq!(store.copy_not_filed(id, &signed_out, at(33)), None, "once the person signs in again");
    assert_eq!(stage(&store, id), Stage::Due { at: at(63), tries: 2 });

    let refused = ServerError::Refused("Mailbox full.".to_owned());
    let mut now = at(63);
    for tries in 3..5 {
        assert_eq!(store.ask_due(now), [id]);
        assert_eq!(store.copy_not_filed(id, &refused, now), None, "what stops it may pass");
        assert_eq!(stage(&store, id).tries(), tries);
        now = store.outbox_due().unwrap();
    }
    assert_eq!(store.ask_due(now), [id]);
    store.take_changes();
    let given_up = store.copy_not_filed(id, &refused, now).unwrap();
    assert_eq!((given_up.id, given_up.draft.subject.as_str()), (id, "Lunch"));
    assert_eq!(store.sent_copy(id), None);
    assert_eq!(store.outbox_due(), None);
    assert_eq!(store.take_changes().unqueued().collect::<Vec<_>>(), [id]);
    let sent = store.mailbox_with_role(HOME, MailboxRole::Sent).unwrap().id;
    assert_eq!(in_mailbox(&store, sent).len(), 1, "the copy here stays");
    assert_eq!(store.copy_not_filed(id, &refused, now), None, "gone");
}

#[test]
fn a_message_that_arrived_after_all_is_filed_as_one_that_went() {
    let mut store = filing();
    let id = sending_from(&mut store, HOME);
    assert_eq!(store.arrived(id), None, "its server may answer yet");
    store.not_delivered(id, Failure::Refused("No such user.".to_owned()), at(7));
    assert_eq!(store.arrived(id), None, "it certainly didn't");
    store.send_now(id, at(8));
    store.ask_due(at(8));
    store.not_delivered(id, Failure::Uncertain("No answer.".to_owned()), at(9));

    let went = store.queued(id).unwrap().stamp.date;
    let filed = store.arrived(id).unwrap();
    assert_eq!(store.message(filed).unwrap().received, went, "when it was sent");
    assert_eq!(store.outbox().count(), 0);
    assert_eq!(store.sent_copy(id).unwrap().filed_as, Some(filed), "its server is to have it in Sent too");
}

#[test]
fn an_accounts_waiting_mail_is_tried_again_at_once_when_its_server_is_reached() {
    let mut store = filing();
    let offline = || Failure::Later("No connection.".to_owned());
    let copy = sending_from(&mut store, HOME);
    store.delivered(copy, &unnamed("abc@home.example"), at(6));
    store.ask_due(at(16));
    store.copy_not_filed(copy, &ServerError::Unavailable("No connection.".to_owned()), at(17));
    let [waiting, elsewhere] = [HOME, WORK].map(|account| sending_from(&mut store, account));
    for id in [waiting, elsewhere] {
        assert!(store.not_delivered(id, offline(), at(17)));
    }
    store.take_changes();

    store.hurry_outbox(HOME, at(19));
    assert_eq!(phase(&store, waiting).due(), Some(at(19)));
    assert_eq!(stage(&store, copy), Stage::Due { at: at(19), tries: 1 });
    assert_eq!(phase(&store, elsewhere).due(), Some(at(32)), "another account's server may be out of reach still");
    let changes = store.take_changes();
    assert_eq!(changes.queued().map(|queued| queued.id).collect::<Vec<_>>(), [waiting], "kept as it now waits");
    assert_eq!(changes.sent_copies().map(|copy| copy.id).collect::<Vec<_>>(), [copy]);

    store.hurry_outbox(HOME, at(20));
    assert!(store.take_changes().is_empty(), "due already");
}

#[test]
fn a_copy_is_left_to_a_server_that_keeps_its_own_or_to_no_sent_on_the_server() {
    let mut store = filing();
    let id = sending_from(&mut store, WORK);
    assert!(store.delivered(id, &unnamed("abc@work.example"), at(6)).is_some(), "filed here");
    assert_eq!(store.sent_copy(id), None, "Gmail files what it sends");
    assert_eq!(store.take_changes().unqueued().collect::<Vec<_>>(), [id]);

    let (mut store, id, _) = sending();
    assert!(store.delivered(id, &unnamed("abc@ore.example"), at(6)).is_some());
    assert_eq!(store.sent_copy(id), None, "a Sent known here alone");
    assert!(store.ask_due(at(99)).is_empty());
}

#[test]
fn a_copy_to_file_is_saved_and_one_on_its_way_is_tried_again_when_ore_opens() {
    let mut store = filing();
    let id = sending_from(&mut store, HOME);
    store.delivered(id, &unnamed("abc@home.example"), at(6));
    store.ask_due(at(16));
    let accounts = store.accounts().iter().map(|a| (a.clone(), store.mailboxes_of(a.id).cloned().collect()));
    let saved = Saved {
        accounts: accounts.collect(),
        sent_copies: store.take_changes().sent_copies().cloned().collect(),
        ..Saved::default()
    };

    let mut restored = open_from(saved.clone()).unwrap();
    assert!(restored.take_changes().is_empty(), "nothing to save");
    assert_eq!(stage(&restored, id), Stage::Due { at: at(16), tries: 1 }, "it may have been filed");
    assert_eq!(restored.ask_due(at(17)), [id]);
    restored.copy_filed(id);
    let next = sending_from(&mut restored, HOME);
    assert!(next > id, "a new id");

    let mut twice = saved.clone();
    twice.sent_copies.push(saved.sent_copies[0].clone());
    assert_eq!(open_from(twice).err(), Some(StoreError::DuplicateQueued(id)));
    let mut queued_too = saved.clone();
    let draft = saved.sent_copies[0].draft.clone();
    let phase = Phase::Held { until: at(0) };
    queued_too.outbox.push(Queued { id, draft, stamp: stamp(), given: stamp().date, phase });
    assert_eq!(open_from(queued_too).err(), Some(StoreError::DuplicateQueued(id)));
    let mut orphan = saved;
    orphan.sent_copies[0].draft.account = AccountId(99);
    assert_eq!(open_from(orphan).err(), Some(StoreError::UnknownAccount(AccountId(99))));
}

#[test]
fn a_copy_to_file_is_work_left_undone_and_goes_with_its_account() {
    let mut store = filing();
    let id = sending_from(&mut store, HOME);
    store.delivered(id, &unnamed("abc@home.example"), at(6));
    assert_eq!(store.pending_work(HOME).changes, 1, "Sent on the server doesn't have it yet");
    assert_eq!(store.pending_work(WORK).changes, 0);
    store.take_changes();

    store.remove_account(HOME).unwrap();
    assert_eq!(store.sent_copy(id), None);
    assert!(store.ask_due(at(99)).is_empty());
    assert!(store.take_changes().unqueued().any(|gone| gone == id));
}

/// An answer to `asked`, sent from HOME and taken by its server: the copy filed in Sent.
fn answer_goes(store: &mut MailStore, asked: MessageId) -> MessageId {
    goes(store, asked, crate::Answer::Reply)
}

/// What answering `original` as `answer` makes, sent as [`answer_goes`] sends it.
fn goes(store: &mut MailStore, original: MessageId, answer: crate::Answer) -> MessageId {
    let original = store.message(original).unwrap().clone();
    let prefill = crate::compose::answer(store, &original, "", None, answer, &jiff::tz::TimeZone::UTC).unwrap();
    let mut draft = Draft::start(DraftId::new("D-9"), &prefill, store.account(HOME).unwrap());
    draft.to = "ploy@ore.example".to_owned();
    let id = store.queue(draft, stamp(), at(0)).unwrap();
    store.ask_due(at(5));
    store.delivered(id, &unnamed("abc@home.example"), at(6)).unwrap()
}

#[test]
fn an_answer_to_a_message_taken_out_of_junk_joins_it_and_marks_it_answered() {
    let mut store = filing();
    let junk = SyncScope::Mailbox(crate::RemoteMailboxId::new("Junk"));
    store.apply_changes(HOME, upserts(junk, vec![header("1", &["Junk"], 0)])).unwrap();
    let asked = named(&store, HOME, "1");
    let rescued = crate::MailIntent { action: crate::Action::MoveToInbox, messages: vec![asked] };
    store.apply(&rescued, at(1)).unwrap();

    let sent = answer_goes(&mut store, asked);
    assert_eq!(store.message(sent).unwrap().thread, store.message(asked).unwrap().thread, "one conversation");
    assert!(store.message(asked).unwrap().flags.contains(Flags::ANSWERED));
}

#[test]
fn a_forward_stays_in_the_conversation_and_answers_no_one() {
    let mut store = filing();
    let inbox = SyncScope::Mailbox(crate::RemoteMailboxId::new("INBOX"));
    store.apply_changes(HOME, upserts(inbox, vec![header("1", &["INBOX"], 0)])).unwrap();
    let original = named(&store, HOME, "1");

    let sent = goes(&mut store, original, crate::Answer::Forward);
    assert_eq!(store.conversation(original), [original, sent]);
    assert!(!store.message(original).unwrap().flags.contains(Flags::ANSWERED));
}

#[test]
fn an_answer_joins_the_message_it_answers_though_one_about_something_else_named_it_first() {
    let mut store = filing();
    let inbox = || SyncScope::Mailbox(crate::RemoteMailboxId::new("INBOX"));
    let later = Header {
        subject: "Lunch".to_owned(),
        references: vec!["1@example.com".to_owned()],
        ..header("2", &["INBOX"], 10)
    };
    store.apply_changes(HOME, upserts(inbox(), vec![later])).unwrap();
    let asked = Header { subject: "Budget".to_owned(), ..header("1", &["INBOX"], 0) };
    store.apply_changes(HOME, upserts(inbox(), vec![asked])).unwrap();
    let (asked, later) = (named(&store, HOME, "1"), named(&store, HOME, "2"));
    let thread = |store: &MailStore, id| store.message(id).unwrap().thread;
    assert_ne!(thread(&store, asked), thread(&store, later), "about something else");

    let sent = answer_goes(&mut store, asked);
    assert_eq!(thread(&store, sent), thread(&store, asked));
    assert!(store.message(asked).unwrap().flags.contains(Flags::ANSWERED));

    // The one that named it first goes, and takes nothing of the other's with it.
    store
        .apply_changes(HOME, ChangeSet { vanished: vec![crate::RemoteRef::new("2")], ..ChangeSet::new(inbox()) })
        .unwrap();
    let again = Header {
        subject: "Re: Budget".to_owned(),
        references: vec!["1@example.com".to_owned()],
        ..header("3", &["INBOX"], 20)
    };
    store.apply_changes(HOME, upserts(inbox(), vec![again])).unwrap();
    assert_eq!(thread(&store, named(&store, HOME, "3")), thread(&store, asked));
}
