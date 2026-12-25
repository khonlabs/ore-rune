use ore_core::{AccountEdit, AccountId, Answer, Prefill, SenderAlias, fixture};
use rune::Runtime;

use crate::tests::{Host, click, message, only, read_original, says, settle, window};
use crate::{Request, open};

const UNAVAILABLE: &str = "Not one of this account’s addresses. Choose another to send from.";

/// The person's accounts but `kept` are gone, and `kept` sends from `aliases` besides its own address.
fn sending_from(rt: &mut Runtime<Host>, kept: AccountId, aliases: &[&str]) {
    let aliases = AccountEdit::Aliases(aliases.iter().copied().map(SenderAlias::new).collect());
    rt.update(|host, _| {
        for account in host.store.accounts().iter().map(|account| account.id).collect::<Vec<_>>() {
            if account != kept {
                host.store.remove_account(account).unwrap();
            }
        }
        host.store.edit_account(kept, aliases).unwrap();
    });
    settle(rt);
}

#[test]
fn from_shows_while_there_is_a_choice_or_nothing_can_go_from_it() {
    let mut rt = window();
    sending_from(&mut rt, fixture::PERSONAL, &["hello@example.com"]);
    let prefill = Prefill { from: Some("hello@example.com".to_owned()), ..Prefill::default() };
    rt.update(|host, _| assert!(open(host, Request::New(Box::new(prefill)))));
    settle(&mut rt);
    assert!(rt.find("composer-1-from-trigger").is_some());
    assert!(!says(&rt, UNAVAILABLE));

    sending_from(&mut rt, fixture::PERSONAL, &[]);
    assert!(rt.find("composer-1-from-trigger").is_some(), "though the account has but one address left");
    assert!(says(&rt, UNAVAILABLE));
    click(&mut rt, "composer-1-from-trigger");
    click(&mut rt, "composer-1-from-option-1:hello@example.com");
    assert_eq!(only(&rt).draft.from, "hello@example.com", "it can't be chosen again");
    click(&mut rt, "composer-1-from-option-1:nok@example.com");
    assert_eq!(only(&rt).draft.from, "nok@example.com");
    assert!(rt.find("composer-1-from-trigger").is_none() && !says(&rt, UNAVAILABLE));
}

#[test]
fn an_answer_under_its_conversation_shows_from_once_nothing_can_go_from_it() {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    sending_from(&mut rt, fixture::PERSONAL, &["hello@example.com"]);
    rt.update(|host, _| host.reading = host.store.conversation(lunch).to_vec());
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Reply))));
    let composer = rt.state.reads[0].0;
    rt.update(|host, tx| {
        read_original(host, composer, "Lunch?".to_owned());
        let account = host.store.account(fixture::PERSONAL).unwrap().clone();
        host.dock.writing_mut(composer).unwrap().send_from(&account, "hello@example.com", tx.clock());
    });
    settle(&mut rt);
    assert!(rt.find("composer-1-names").is_some() && rt.find("composer-1-from-trigger").is_none());

    sending_from(&mut rt, fixture::PERSONAL, &[]);
    assert!(says(&rt, UNAVAILABLE));
    assert!(rt.find("composer-1-from-trigger").is_some() && rt.find("composer-1-names").is_none());
}
