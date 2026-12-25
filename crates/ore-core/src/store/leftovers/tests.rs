use super::*;
use crate::AccountId;
use crate::outbox::Failure;
use crate::store::outbox::tests::by_draft::{outlook, sending_draft};
use crate::store::outbox::tests::message_id;
use crate::store::sync::tests::{HOME, at, reference};
use crate::store::tests::{open_from, saved};

/// An Outlook account, one message of which was withdrawn, leaving its draft there.
fn withdrawn() -> (MailStore, OutboxId) {
    let mut store = outlook();
    let id = sending_draft(&mut store);
    store.not_delivered(id, Failure::Later("No connection.".to_owned()), at(6));
    store.withdraw(id).unwrap();
    (store, id)
}

fn offline() -> ServerError {
    ServerError::Unavailable("No connection.".to_owned())
}

#[test]
fn what_a_withdrawn_message_left_is_kept_until_its_server_has_it_no_more() {
    let mut store = outlook();
    let id = sending_draft(&mut store);
    let ours = message_id(&store, id);
    store.not_delivered(id, Failure::Later("No connection.".to_owned()), at(6));
    store.withdraw(id).unwrap();
    let leftover = store.leftover(id).unwrap().clone();
    assert_eq!((leftover.message_id.as_str(), &leftover.left), (ours.as_str(), &Left::Ready(reference("D1"))));
    let changes = store.take_changes();
    assert_eq!(changes.leftovers().collect::<Vec<_>>(), [&leftover]);
    assert_eq!((changes.queued().count(), changes.unqueued().count()), (0, 0));

    assert_eq!(store.ask_due(at(7)), [id], "at once");
    assert!(store.ask_due(at(99)).is_empty(), "asked once");
    store.not_cleared(id, &offline(), at(8));
    assert_eq!(store.outbox_due(), Some(at(23)));
    store.hurry_outbox(HOME, at(9));
    assert_eq!(store.ask_due(at(9)), [id]);
    store.cleared(id);
    assert_eq!((store.leftover(id), store.outbox_due()), (None, None));
    assert_eq!(store.take_changes().unqueued().collect::<Vec<_>>(), [id]);
}

#[test]
fn a_server_that_wont_take_a_draft_away_is_asked_no_more_after_a_few_tries() {
    let (mut store, id) = withdrawn();
    let mut asked = 0;
    while let Some(due) = store.outbox_due() {
        assert_eq!(store.ask_due(due), [id]);
        store.not_cleared(id, &ServerError::Refused("Access is denied.".to_owned()), due);
        asked += 1;
    }
    assert_eq!((asked, store.leftover(id)), (CLEARING_TRIES, None));
}

#[test]
fn a_message_that_left_nothing_leaves_nothing_to_do() {
    let mut store = outlook();
    let id = sending_draft(&mut store);
    let cleared =
        crate::outbox::Failed { why: Failure::Refused("Mailbox full.".to_owned()), left: Some(Left::Nothing) };
    store.not_delivered(id, cleared, at(6));
    store.withdraw(id).unwrap();
    assert_eq!((store.leftovers().count(), store.outbox_due()), (0, None));
    store.left_since(id, Left::Spoiled(reference("D1")), at(7));
    assert_eq!(store.leftovers().count(), 0);
}

#[test]
fn a_leftover_is_saved_and_one_being_taken_away_is_asked_for_again_when_ore_opens() {
    let (mut store, id) = withdrawn();
    store.ask_due(at(7));
    store.journal.accounts.insert(HOME);
    let kept = saved(&store.take_changes());

    let mut restored = open_from(kept.clone()).unwrap();
    assert!(restored.take_changes().is_empty(), "nothing to save");
    assert_eq!(restored.ask_due(at(8)), [id]);
    restored.cleared(id);
    assert!(sending_draft(&mut restored) > id, "a new id");

    let mut twice = kept.clone();
    twice.beside.leftovers.push(kept.beside.leftovers[0].clone());
    assert_eq!(open_from(twice).err(), Some(StoreError::DuplicateQueued(id)));
    let mut orphan = kept;
    orphan.beside.leftovers[0].account = AccountId(99);
    assert_eq!(open_from(orphan).err(), Some(StoreError::UnknownAccount(AccountId(99))));
}

#[test]
fn a_leftover_goes_with_its_account() {
    let (mut store, id) = withdrawn();
    store.take_changes();
    assert_eq!(store.ask_due(at(7)), [id]);
    store.remove_account(HOME).unwrap();
    assert_eq!((store.leftovers().count(), store.awaited_from(id)), (0, None));
    assert!(store.take_changes().unqueued().any(|gone| gone == id));
}
