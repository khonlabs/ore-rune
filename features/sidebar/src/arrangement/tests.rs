use ore_core::{Account, Action, MailIntent, Mailbox, MailboxId, MailboxRole, Provider, fixture};

use super::*;

/// A store with the one account, nothing in it.
fn one_account() -> MailStore {
    let mut store = MailStore::new();
    let account = Account::new(AccountId(1), Provider::Imap(ore_core::fixture::servers()), "pim@ore.example", "Pim");
    let inbox = Mailbox::new(MailboxId(1), account.id, MailboxRole::Inbox, "INBOX");
    store.add_account(account, vec![inbox]).unwrap();
    store
}

fn names(arrangement: &Arrangement) -> Vec<&'static str> {
    arrangement.order()
}

#[test]
fn it_starts_in_the_order_mail_clients_share_with_every_account_open() {
    let arrangement = Arrangement::default();
    assert_eq!(names(&arrangement), ["all-inboxes", "flagged", "snoozed", "all-sent", "all-mail"]);
    assert_eq!(arrangement.closed().count(), 0);
    assert!(!arrangement.is_closed(fixture::WORK));
}

#[test]
fn what_it_keeps_brings_it_back_as_it_was() {
    let mut arrangement = Arrangement::default();
    let shown = arrangement.shown(&fixture::demo());
    arrangement.move_view(&shown, 4, 0);
    arrangement.toggle(fixture::WORK);
    let order: Vec<String> = arrangement.order().into_iter().map(str::to_owned).collect();

    let back = Arrangement::restore(&order, arrangement.closed());
    assert_eq!(names(&back), ["all-mail", "all-inboxes", "flagged", "snoozed", "all-sent"]);
    assert!(back.is_closed(fixture::WORK) && !back.is_closed(fixture::PERSONAL));
}

#[test]
fn an_order_kept_wrong_or_short_still_names_every_view_once() {
    let kept = ["flagged", "starred", "flagged", "all-mail"].map(str::to_owned);
    let arrangement = Arrangement::restore(&kept, []);
    assert_eq!(names(&arrangement), ["flagged", "all-mail", "all-inboxes", "snoozed", "all-sent"]);
}

#[test]
fn all_sent_shows_only_across_two_accounts_or_more() {
    let arrangement = Arrangement::default();
    let shown = |store: &MailStore| arrangement.shown(store).into_iter().map(View::scope).collect::<Vec<_>>();
    assert_eq!(
        shown(&fixture::demo()),
        [Scope::AllInboxes, Scope::Flagged, Scope::Snoozed, Scope::AllSent, Scope::AllMail]
    );
    assert_eq!(shown(&one_account()), [Scope::AllInboxes, Scope::Flagged, Scope::Snoozed, Scope::AllMail]);
}

#[test]
fn a_view_dragged_lands_where_it_is_dropped() {
    let store = fixture::demo();
    let mut arrangement = Arrangement::default();
    let shown = arrangement.shown(&store);
    arrangement.move_view(&shown, 0, 2);
    assert_eq!(names(&arrangement), ["flagged", "snoozed", "all-inboxes", "all-sent", "all-mail"]);

    let shown = arrangement.shown(&store);
    arrangement.move_view(&shown, 4, 1);
    assert_eq!(names(&arrangement), ["flagged", "all-mail", "snoozed", "all-inboxes", "all-sent"]);
}

#[test]
fn a_view_hidden_for_now_keeps_its_place_as_the_others_move() {
    let store = one_account();
    let mut arrangement = Arrangement::default();
    // Shown: All Inboxes, Flagged, Snoozed, All Mail. All Mail goes first, then All Inboxes last.
    let shown = arrangement.shown(&store);
    arrangement.move_view(&shown, 3, 0);
    assert_eq!(names(&arrangement), ["all-mail", "all-inboxes", "flagged", "snoozed", "all-sent"]);
    let shown = arrangement.shown(&store);
    arrangement.move_view(&shown, 1, 3);
    assert_eq!(names(&arrangement), ["all-mail", "flagged", "snoozed", "all-sent", "all-inboxes"]);
}

#[test]
fn a_drag_from_nowhere_changes_nothing() {
    let mut arrangement = Arrangement::default();
    let shown = arrangement.shown(&fixture::demo());
    arrangement.move_view(&shown, 7, 0);
    assert_eq!(names(&arrangement), ["all-inboxes", "flagged", "snoozed", "all-sent", "all-mail"]);
}

#[test]
fn an_account_closes_and_opens_again() {
    let mut arrangement = Arrangement::default();
    arrangement.toggle(fixture::PERSONAL);
    assert!(arrangement.is_closed(fixture::PERSONAL));
    assert_eq!(arrangement.closed().collect::<Vec<_>>(), [fixture::PERSONAL]);
    arrangement.toggle(fixture::PERSONAL);
    assert!(!arrangement.is_closed(fixture::PERSONAL));
}

#[test]
fn the_flagged_count_follows_the_store() {
    let mut store = fixture::demo();
    let arrangement = Arrangement::default();
    let before = arrangement.flagged(&store);
    assert_eq!(before, store.messages_in(Scope::Flagged).len());

    let unflagged = store
        .messages_in(Scope::AllMail)
        .iter()
        .copied()
        .find(|&id| store.message(id).is_some_and(|message| !message.is_flagged()));
    store.apply(&MailIntent::new(Action::Flag(true), unflagged), fixture::DAY0).unwrap();
    assert_eq!(arrangement.flagged(&store), before + 1);
}

#[test]
fn an_account_removed_is_forgotten_with_whether_it_was_closed() {
    let mut arrangement = Arrangement::restore(&[], [AccountId(1), AccountId(2)]);
    assert!(arrangement.forget(AccountId(2)));
    assert!(!arrangement.forget(AccountId(3)), "never closed: nothing to keep again");
    assert_eq!(arrangement.closed().collect::<Vec<_>>(), [AccountId(1)]);
}
