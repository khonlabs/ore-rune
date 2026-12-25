use ore_core::{AccountEdit, AccountId, Answer, Prefill, SenderAlias, fixture};
use rune::{Key, KeyEvent, Mods, Runtime};

use crate::tests::{
    Host, click, command, focused, holding_keys, message, only, read_original, says, settle, type_text, window,
    writing_new,
};
use crate::writing::Field;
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

/// Presses Tab, or ⇧Tab, and says which field it came to.
fn tab(rt: &mut Runtime<Host>, shift: bool) -> Option<Field> {
    rt.key(KeyEvent { key: Key::Tab, mods: Mods { shift, ..Mods::default() } });
    settle(rt);
    focused(only(rt))
}

#[test]
fn tab_goes_from_each_field_to_the_next_down_to_the_message_and_back() {
    let mut rt = writing_new();
    // As on a Mac with Keyboard navigation on, and on Windows and Linux: Tab visits buttons too.
    rt.set_full_keyboard_access(true);
    assert_eq!(focused(only(&rt)), Some(Field::To));
    for field in [Field::Cc, Field::Subject, Field::Body] {
        assert_eq!(tab(&mut rt, false), Some(field));
    }
    for field in [Field::Subject, Field::Cc, Field::To] {
        assert_eq!(tab(&mut rt, true), Some(field));
    }

    click(&mut rt, "composer-1-bcc-toggle");
    assert_eq!(focused(only(&rt)), Some(Field::Bcc), "the pointer still presses it");
    assert_eq!(tab(&mut rt, true), Some(Field::Cc));
    assert_eq!(tab(&mut rt, false), Some(Field::Bcc));
    assert_eq!(tab(&mut rt, false), Some(Field::Subject));
}

#[test]
fn tab_and_escape_never_take_the_keyboard_out_of_the_composer() {
    let mut rt = writing_new();
    // As a Mac comes: Tab visits fields alone.
    rt.set_full_keyboard_access(false);
    for _ in 0..3 {
        tab(&mut rt, false);
    }
    type_text(&mut rt, "Hello");
    assert_eq!(tab(&mut rt, false), Some(Field::Body), "the last field");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    type_text(&mut rt, " there");
    assert_eq!(only(&rt).draft.text, "Hello there");
    for _ in 0..3 {
        tab(&mut rt, true);
    }
    assert_eq!(tab(&mut rt, true), Some(Field::To), "the first");

    // Where Tab visits buttons, it stops at the last of them.
    rt.set_full_keyboard_access(true);
    for _ in 0..40 {
        tab(&mut rt, false);
    }
    assert_eq!(holding_keys(&mut rt).as_deref(), Some("composer-1-discard"));
}

#[test]
fn in_a_list_tab_moves_the_item_in_and_back_out() {
    let mut rt = writing_new();
    for _ in 0..3 {
        tab(&mut rt, false);
    }
    type_text(&mut rt, "Bring a coat");
    command(&mut rt, Key::Text("8".to_owned()), true, false);
    let nested = |rt: &Runtime<Host>| only(rt).edit(Field::Body).can_outdent_list();
    assert!(only(&rt).edit(Field::Body).selection_in_list() && !nested(&rt));
    assert_eq!(tab(&mut rt, false), Some(Field::Body));
    assert!(nested(&rt));
    assert_eq!(tab(&mut rt, true), Some(Field::Body));
    assert!(!nested(&rt));
    assert_eq!(tab(&mut rt, true), Some(Field::Subject), "at the outermost level it moves on");
}
