use std::sync::Arc;

use super::*;
use crate::fixture::{self, PERSONAL, PERSONAL_DRAFTS, PERSONAL_INBOX, PERSONAL_SENT};
use crate::{
    AccountId, Address, DraftId, OutgoingAttachment, Phase, Prefill, Saved, Scope, Unsendable, outbox::Failure,
};

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(fixture::DAY0.as_second() + seconds).unwrap()
}

fn stamp() -> Stamp {
    Stamp { date: at(0), unique: 7 }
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
        in_reply_to: original.message_id.clone(),
        references: original.message_id.clone().into_iter().collect(),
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
    store.save_draft(draft.clone(), None, at(0)).unwrap();
    store.take_changes();
    (draft, answered)
}

fn in_mailbox(store: &MailStore, mailbox: crate::MailboxId) -> Vec<MessageId> {
    store.messages_in(Scope::Mailbox(mailbox)).into_owned()
}

fn phase(store: &MailStore, id: OutboxId) -> Phase {
    store.queued(id).unwrap().phase.clone()
}

/// A store with the reply queued at 0, held five seconds, and on its way.
fn sending() -> (MailStore, OutboxId, MessageId) {
    let mut store = store();
    let (draft, answered) = reply(&mut store);
    let id = store.queue(draft, stamp(), at(5)).unwrap();
    assert_eq!(store.send_due(at(5)), [id]);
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

    assert!(store.send_due(at(2)).is_empty());
    assert_eq!(store.send_due(at(5)), [first, second], "in the order they were sent");
    assert_eq!(phase(&store, first), Phase::Sending { tries: 1 });
    assert_eq!(store.outbox_due(), None, "both on their way");
    assert!(store.send_due(at(99)).is_empty(), "each handed over once");
}

#[test]
fn a_message_delivered_is_filed_in_sent_in_its_conversation() {
    let (mut store, id, answered) = sending();
    let copy = store.delivered(id, "abc@ore.example", at(6)).unwrap();

    assert_eq!(store.outbox().count(), 0);
    assert_eq!(in_mailbox(&store, PERSONAL_SENT)[0], copy, "the newest in Sent");
    let sent = store.message(copy).unwrap();
    assert_eq!(sent.from, Address::new("Nok Chaiyo", "nok@example.com"));
    assert_eq!(sent.to, [Address::new("Ploy Srisuk", "ploy@ore.example")]);
    assert_eq!(sent.bcc, [Address::email("anan@example.org")], "the sender's copy names Bcc");
    assert_eq!(sent.message_id.as_deref(), Some("abc@ore.example"));
    assert_eq!(sent.received, at(6));
    assert!(sent.is_read() && !sent.flags.contains(Flags::DRAFT));
    assert_eq!(sent.preview, "Sounds good.");
    assert_eq!(sent.files().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["plan.txt"]);
    assert!(store.conversation(answered).contains(&copy), "with the message it answers");

    let changes = store.take_changes();
    assert_eq!(changes.unqueued().collect::<Vec<_>>(), [id]);
    assert_eq!(changes.messages().map(|m| m.id).collect::<Vec<_>>(), [copy]);
    assert!(changes.body(copy).unwrap().plain.starts_with("Sounds good."));
    assert_eq!(changes.file(copy, "1").map(|data| &data[..]), Some(&b"step one"[..]));
}

#[test]
fn a_message_not_on_its_way_isnt_delivered() {
    let mut store = store();
    let (draft, _) = reply(&mut store);
    let id = store.queue(draft, stamp(), at(5)).unwrap();
    assert_eq!(store.delivered(id, "abc@ore.example", at(6)), None);
    assert_eq!(phase(&store, id), Phase::Held { until: at(5) });
    assert_eq!(store.delivered(OutboxId(99), "abc@ore.example", at(6)), None);
}

#[test]
fn a_try_that_fails_for_now_is_made_again_when_due() {
    let (mut store, id, _) = sending();
    assert!(store.not_delivered(id, Failure::Later("No connection.".to_owned()), at(6)));
    assert_eq!(phase(&store, id), Phase::Retrying { at: at(21), tries: 1, error: "No connection.".to_owned() });
    assert_eq!(store.outbox_due(), Some(at(21)));
    let kept: Vec<Phase> = store.take_changes().queued().map(|q| q.phase.clone()).collect();
    assert_eq!(kept, [phase(&store, id)], "kept as it now is");

    assert!(store.send_due(at(20)).is_empty());
    assert_eq!(store.send_due(at(21)), [id]);
    assert_eq!(phase(&store, id), Phase::Sending { tries: 2 });
}

#[test]
fn a_message_refused_waits_to_be_sent_again_or_withdrawn() {
    let (mut store, id, _) = sending();
    assert!(store.not_delivered(id, Failure::Refused("Mailbox full.".to_owned()), at(6)));
    assert_eq!(store.outbox_due(), None, "never tried again on its own");
    assert!(store.send_due(at(99_999)).is_empty());

    assert!(store.send_now(id));
    assert_eq!(phase(&store, id), Phase::Sending { tries: 2 });
    assert!(!store.send_now(id), "already on its way");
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
fn the_outbox_is_saved_and_a_try_cut_short_waits_for_the_person() {
    let (mut store, sending_id, _) = sending();
    let held_draft = Draft { id: DraftId::new("D-2"), ..store.queued(sending_id).unwrap().draft.clone() };
    let held = store.queue(held_draft, stamp(), at(50)).unwrap();
    let saved = Saved {
        accounts: store.accounts().iter().map(|a| (a.clone(), store.mailboxes_of(a.id).cloned().collect())).collect(),
        messages: Vec::new(),
        drafts: Vec::new(),
        outbox: store.outbox().cloned().collect(),
    };

    let mut restored = MailStore::restore(saved.clone()).unwrap();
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
    assert_eq!(MailStore::restore(twice).err(), Some(StoreError::DuplicateQueued(sending_id)));
    let mut orphan = saved;
    orphan.outbox[0].draft.account = AccountId(99);
    assert_eq!(MailStore::restore(orphan).err(), Some(StoreError::UnknownAccount(AccountId(99))));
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
