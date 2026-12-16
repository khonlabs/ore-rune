use ore_core::{
    Account, AccountId, Action, MailIntent, MailStore, MailboxId, MailboxRole, NewMessage, Provider, Scope, fixture,
};
use rune::Runtime;

use super::Space;
use crate::tests::{Host, element, opened, press, settle, shown, window};
use crate::{Arrangement, Mailboxes, follow, row_key};

#[test]
fn choosing_an_account_lists_its_mailboxes_alone_and_goes_to_its_inbox() {
    let mut rt = window(fixture::demo(), opened());
    press(&mut rt, &Space::Account(fixture::WORK).key());

    assert_eq!(rt.state.arrangement.space(), Space::Account(fixture::WORK));
    assert_eq!(rt.state.scope, Scope::Mailbox(fixture::WORK_INBOX));
    assert_eq!(rt.state.kept, 1, "kept for the next launch");
    assert!(shown(&rt, &row_key(Scope::Mailbox(fixture::WORK_INBOX))));
    assert!(!shown(&rt, &row_key(Scope::Mailbox(fixture::PERSONAL_INBOX))));
    assert!(!shown(&rt, &row_key(Scope::AllInboxes)), "the views across accounts are everyone's");

    press(&mut rt, &Space::All.key());
    assert_eq!(rt.state.scope, Scope::AllInboxes);
    assert!(shown(&rt, &row_key(Scope::Mailbox(fixture::PERSONAL_INBOX))));
}

#[test]
fn an_account_closed_among_the_others_is_open_in_its_own_space() {
    let arrangement = Arrangement::restore(&[], [(fixture::WORK, Mailboxes::Closed)], Space::Account(fixture::WORK));
    let rt = window(fixture::demo(), arrangement);
    assert!(shown(&rt, &row_key(Scope::Mailbox(fixture::WORK_INBOX))));
}

#[test]
fn one_tile_is_chosen_at_a_time_the_calendars_while_it_shows() {
    let mut rt = window(fixture::demo(), Arrangement::default());
    // The tile chosen is the one with an edge.
    let chosen = |rt: &_, key: &str| {
        element(rt, |e| e.key.as_deref() == Some(key)).and_then(|e| e.border_color).is_some_and(|edge| edge.a > 0.0)
    };
    assert!(chosen(&rt, "space-all") && !chosen(&rt, "space-calendar"));

    press(&mut rt, "space-calendar");
    assert!(!chosen(&rt, "space-all") && chosen(&rt, "space-calendar"));
}

#[test]
fn the_space_of_an_account_thats_gone_is_everyones() {
    let gone = Space::Account(AccountId(99));
    assert_eq!(gone.within(&fixture::demo()), Space::All);
    let mut rt = window(fixture::demo(), Arrangement::restore(&[], [], gone));
    settle(&mut rt);
    assert!(shown(&rt, &row_key(Scope::AllInboxes)));
}

#[test]
fn the_sidebar_turns_to_the_space_that_has_a_row_for_what_the_list_comes_to_show() {
    let mut rt = window(fixture::demo(), Arrangement::restore(&[], [], Space::Account(fixture::WORK)));
    let go = |rt: &mut Runtime<Host>, scope: Scope| {
        let mut turned = false;
        rt.update(|host, tx| {
            host.scope = scope;
            turned = follow(host, tx);
        });
        settle(rt);
        (turned, rt.state.arrangement.space())
    };
    let (personal, work) = (Space::Account(fixture::PERSONAL), Space::Account(fixture::WORK));
    assert_eq!(go(&mut rt, Scope::Mailbox(fixture::WORK_INBOX)), (false, work), "it is there already");
    assert_eq!(go(&mut rt, Scope::Mailbox(fixture::PERSONAL_INBOX)), (true, personal));
    assert_eq!(go(&mut rt, Scope::AllInboxes), (true, Space::All), "what spans the accounts is listed for them all");
    assert_eq!(rt.state.kept, 2, "kept for the next launch each time it turned");

    // Closed there, as they start, a mailbox shows in its account's own space; opened, right there.
    assert_eq!(go(&mut rt, Scope::Mailbox(fixture::WORK_INBOX)), (true, work));
    rt.state.arrangement = opened();
    assert_eq!(go(&mut rt, Scope::Mailbox(fixture::WORK_INBOX)), (false, Space::All));
    assert!(!work.lists(&rt.state.store, Scope::Mailbox(MailboxId(9_999))));
}

#[test]
fn the_sidebar_stays_where_it_is_while_the_list_shows_the_same_or_doesnt_show() {
    let mut rt = window(fixture::demo(), opened());
    let go = |rt: &mut Runtime<Host>, scope: Scope, lists: bool| {
        rt.update(|host, tx| {
            (host.scope, host.lists) = (scope, lists);
            follow(host, tx);
        });
        rt.state.arrangement.space()
    };
    let inbox = Scope::Mailbox(fixture::WORK_INBOX);
    assert_eq!(go(&mut rt, inbox, true), Space::All);
    // The person closes the account there, the list still on its inbox.
    rt.update(|host, _| host.arrangement.turn(fixture::WORK, Mailboxes::Closed));
    assert_eq!(go(&mut rt, inbox, true), Space::All, "what they closed stays closed");
    assert_eq!(go(&mut rt, inbox, false), Space::All);
    assert_eq!(go(&mut rt, inbox, true), Space::Account(fixture::WORK), "a list that comes back is come to");
}

#[test]
fn mail_is_gone_to_where_the_space_the_person_is_in_lists_it() {
    let mut store = fixture::demo();
    let (inbox, archive, trash) = (fixture::PERSONAL_INBOX, fixture::PERSONAL_ARCHIVE, fixture::PERSONAL_TRASH);
    let mail = store.messages_in(Scope::Mailbox(inbox))[0];
    let (shared, opened) = (Arrangement::default(), opened());
    let [own, other] =
        [fixture::PERSONAL, fixture::WORK].map(|account| Arrangement::restore(&[], [], Space::Account(account)));
    let everywhere = |store: &MailStore| {
        [&shared, &opened, &own, &other].map(|each| each.scope_of(store, store.message(mail).unwrap()))
    };
    let (all, own) = (Scope::AllInboxes, Scope::Mailbox(inbox));
    assert_eq!(everywhere(&store), [all, all, own, all]);

    // Filed away, it is in the mailbox it was filed in where that shows, and in All Mail.
    store.apply(&MailIntent::new(Action::Archive, [mail]), fixture::DAY0).unwrap();
    let (all, own) = (Scope::AllMail, Scope::Mailbox(archive));
    assert_eq!(everywhere(&store), [all, own, own, all]);

    // Thrown away, it is in none of the views across accounts.
    store.apply(&MailIntent::new(Action::Trash, [mail]), fixture::DAY0).unwrap();
    assert_eq!(everywhere(&store), [Scope::Mailbox(trash); 4]);
}

#[test]
fn mail_filed_away_from_every_label_is_in_its_accounts_own_all_mail() {
    let mut store = fixture::demo();
    let mail = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    store.apply(&MailIntent::new(Action::Archive, [mail]), fixture::DAY0).unwrap();
    let all_mail = store.mailbox_with_role(fixture::WORK, MailboxRole::AllMail).unwrap().id;
    let filed = store.message(mail).unwrap().mailboxes.clone();
    let own = Arrangement::restore(&[], [], Space::Account(fixture::WORK));
    let expected = filed.first().map_or(all_mail, |&label| label);
    assert_eq!(own.scope_of(&store, store.message(mail).unwrap()), Scope::Mailbox(expected));
}

#[test]
fn mail_thrown_away_with_its_labels_on_is_where_it_was_thrown() {
    let mut store = fixture::demo();
    let labelled = NewMessage {
        account: fixture::WORK,
        mailboxes: vec![fixture::WORK_SENT, fixture::WORK_TRASH],
        received: fixture::DAY0,
        ..NewMessage::default()
    };
    let thrown = store.ingest(labelled).unwrap();
    let own = Arrangement::restore(&[], [], Space::Account(fixture::WORK));
    for arrangement in [Arrangement::default(), opened(), own] {
        let scope = arrangement.scope_of(&store, store.message(thrown).unwrap());
        assert_eq!(scope, Scope::Mailbox(fixture::WORK_TRASH));
        assert!(store.messages_in(scope).contains(&thrown));
    }
}

#[test]
fn an_account_added_turns_the_sidebar_where_its_coming_takes_the_row_of_what_shows() {
    let mut store = fixture::demo();
    store.remove_account(fixture::WORK).unwrap();
    let mut rt = window(store, Arrangement::default());
    let sent = Scope::Mailbox(fixture::PERSONAL_SENT);
    rt.update(|host, tx| {
        host.scope = sent;
        follow(host, tx);
    });
    settle(&mut rt);
    assert!(shown(&rt, &row_key(sent)), "one account's mailboxes are open");

    rt.update(|host, tx| {
        host.store
            .add_account(Account::new(AccountId(9), Provider::Demo, "new@home.example", "New"), Vec::new())
            .unwrap();
        follow(host, tx);
    });
    settle(&mut rt);
    assert_eq!(rt.state.arrangement.space(), Space::Account(fixture::PERSONAL), "beside another they start closed");
    assert!(shown(&rt, &row_key(sent)));
}
