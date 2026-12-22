use crate::store::sync::tests::{HOME, WORK, at, header, inbox, listed, name, named, reference, upserts};
use crate::store::tests::saved;
use crate::{Draft, DraftId, Flags, Header, MailStore, Prefill, SaveOutcome, SyncScope, fixture};

fn drafts() -> SyncScope {
    SyncScope::Mailbox(name("Drafts"))
}

/// HOME's draft "D-1" uploaded at 5 and thrown away, the answer to its upload lost at 6.
fn in_doubt() -> MailStore {
    let mut store = listed();
    let draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(HOME).unwrap());
    store.save_draft(draft, None, fixture::stamp(at(0))).unwrap();
    let save = store.claim_saves(HOME, at(5)).remove(0);
    store.discard_draft(&DraftId::new("D-1"), None, at(6));
    store.answer_save(&save, SaveOutcome::Later, at(6));
    store
}

/// Whether a copy of "D-1" the server lists in HOME's Drafts shows here.
fn shows_a_copy(store: &mut MailStore) -> bool {
    let copy = Header {
        flags: Flags::SEEN.union(Flags::DRAFT),
        draft_id: Some(DraftId::new("D-1")),
        ..header("D1", &["Drafts"], 5)
    };
    store.apply_changes(HOME, upserts(drafts(), vec![copy])).unwrap();
    store.message_named(HOME, &reference("D1")).is_some()
}

#[test]
fn a_copy_with_the_drafts_id_was_written_elsewhere_once_drafts_was_read_long_enough_after() {
    let mut store = in_doubt();
    store.settle_strays(HOME, &drafts(), at(3_605));
    assert!(!shows_a_copy(&mut store.clone()), "it may be yet to show");
    store.settle_strays(HOME, &inbox(), at(3_606));
    store.settle_strays(WORK, &SyncScope::Account, at(3_606));
    assert!(!shows_a_copy(&mut store.clone()), "Drafts itself wasn't read");

    let mut whole = store.clone();
    for (store, scope) in [(&mut store, drafts()), (&mut whole, SyncScope::Account)] {
        store.take_changes();
        store.settle_strays(HOME, &scope, at(3_606));
        assert_eq!(store.take_changes().no_strays().collect::<Vec<_>>(), [(HOME, &DraftId::new("D-1"))]);
        assert!(shows_a_copy(store), "{scope:?}");
    }
}

#[test]
fn a_draft_whose_upload_is_on_its_way_is_never_settled() {
    let mut store = listed();
    let draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(HOME).unwrap());
    let id = store.save_draft(draft, None, fixture::stamp(at(0))).unwrap();
    store.claim_saves(HOME, at(5));
    store.settle_strays(HOME, &drafts(), at(90_000));
    assert!(shows_a_copy(&mut store));
    assert_eq!(named(&store, HOME, "D1"), id, "it got there");
}

#[test]
fn an_account_removed_takes_what_was_in_doubt_with_it() {
    let mut store = in_doubt();
    store.take_changes();
    store.remove_account(HOME).unwrap();
    let changes = store.take_changes();
    assert_eq!(changes.no_strays().collect::<Vec<_>>(), [(HOME, &DraftId::new("D-1"))]);
}

#[test]
fn what_is_in_doubt_is_so_for_an_account_that_is_here() {
    let mut kept = saved(&in_doubt().take_changes());
    assert_eq!(kept.strays, [(HOME, DraftId::new("D-1"), at(6))]);
    assert!(!shows_a_copy(&mut MailStore::restore(kept.clone()).unwrap()));
    kept.accounts.retain(|(account, _)| account.id != HOME);
    kept.progress.clear();
    assert!(MailStore::restore(kept).is_err());
}
