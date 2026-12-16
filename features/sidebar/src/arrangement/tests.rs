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
fn it_starts_in_the_order_mail_clients_share_with_nothing_closed_or_opened() {
    let arrangement = Arrangement::default();
    assert_eq!(names(&arrangement), ["all-inboxes", "flagged", "snoozed", "all-sent", "all-mail"]);
    assert_eq!(arrangement.turned().count(), 0);
}

#[test]
fn what_it_keeps_brings_it_back_as_it_was() {
    let store = fixture::demo();
    let mut arrangement = Arrangement::default();
    let shown = arrangement.shown(&store);
    arrangement.move_view(&shown, 4, 0);
    arrangement.turn(fixture::PERSONAL, Mailboxes::Open);
    arrangement.turn(fixture::WORK, Mailboxes::Closed);
    let order: Vec<String> = arrangement.order().into_iter().map(str::to_owned).collect();

    let back = Arrangement::restore(&order, arrangement.turned(), Space::All);
    assert_eq!(names(&back), ["all-mail", "all-inboxes", "flagged", "snoozed", "all-sent"]);
    assert!(back.is_closed(&store, fixture::WORK) && !back.is_closed(&store, fixture::PERSONAL));
}

#[test]
fn an_order_kept_wrong_or_short_still_names_every_view_once() {
    let kept = ["flagged", "starred", "flagged", "all-mail"].map(str::to_owned);
    let arrangement = Arrangement::restore(&kept, [], Space::All);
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
fn accounts_are_closed_from_the_start_where_there_are_several_and_as_the_person_turned_them() {
    let store = fixture::demo();
    let mut arrangement = Arrangement::default();
    assert!(arrangement.is_closed(&store, fixture::PERSONAL) && arrangement.is_closed(&store, fixture::WORK));
    arrangement.turn(fixture::PERSONAL, Mailboxes::Open);
    assert!(!arrangement.is_closed(&store, fixture::PERSONAL) && arrangement.is_closed(&store, fixture::WORK));
    arrangement.turn(fixture::PERSONAL, Mailboxes::Closed);
    assert!(arrangement.is_closed(&store, fixture::PERSONAL));

    // One account has nothing to be told from: it is open, until the person closes it.
    let (alone, mut arrangement) = (AccountId(1), Arrangement::default());
    assert!(!arrangement.is_closed(&one_account(), alone));
    arrangement.turn(alone, Mailboxes::Closed);
    assert!(arrangement.is_closed(&one_account(), alone));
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
    let closed = [AccountId(1), AccountId(2)].map(|account| (account, Mailboxes::Closed));
    let mut arrangement = Arrangement::restore(&[], closed, Space::All);
    let store = fixture::demo();
    assert!(arrangement.forget(&store, AccountId(2)));
    assert!(!arrangement.forget(&store, AccountId(3)), "never closed or opened: nothing to keep again");
    assert_eq!(arrangement.turned().collect::<Vec<_>>(), [(AccountId(1), Mailboxes::Closed)]);
}

#[test]
fn a_space_that_goes_with_an_account_doesnt_come_back_with_another() {
    let mut store = fixture::demo();
    store.remove_account(fixture::WORK).unwrap();
    // Its own, and that of the one account left, whose mail is everyone's now.
    for account in [fixture::WORK, fixture::PERSONAL] {
        let mut arrangement = Arrangement::restore(&[], [], Space::Account(account));
        assert!(arrangement.forget(&store, fixture::WORK), "kept again for the next launch");
        assert_eq!(arrangement.space(), Space::All);
    }
}
