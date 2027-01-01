use std::time::Duration;

use ore_core::{
    AccountEdit, AccountId, Action, MailIntent, MessageId, Prefill, Scope, Selection, SenderAlias, fixture,
};
use ore_feature_composer::{self as composer, Request};
use ore_feature_settings::Removal;
use ore_feature_sidebar::Arrangement;
use ore_ui::format;
use rune::{Key, Mods, Runtime};

use crate::app::App;
use crate::app::keys::unrevoked;
use crate::testing::{
    click, command, demo, press, press_tab, reading, rows, sent_from, settle, shift_command, shows, tab_to, told,
    window,
};

/// What From says of an address its account doesn't send from.
const UNAVAILABLE: &str = "Not one of this account’s addresses. Choose another to send from.";

fn account(app: &App, message: MessageId) -> AccountId {
    app.store.message(message).expect("listed messages are in the store").account
}

/// The first row of `of`'s mail in the list.
fn first_row(app: &App, of: AccountId) -> MessageId {
    rows(app).into_iter().find(|&m| account(app, m) == of).expect("the demo lists mail of both accounts")
}

/// Where the element keyed `key` is, from the window's top.
fn top(rt: &Runtime<App>, key: &str) -> f32 {
    let element = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key));
    element.unwrap_or_else(|| panic!("{key} is on screen")).rect[1]
}

#[test]
fn removing_an_account_in_settings_takes_it_and_what_the_window_held_of_it() {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    click(&mut rt, &woken, "reader-reply");
    let personal = Prefill { account: Some(fixture::PERSONAL), ..Prefill::default() };
    rt.update(|app, _| assert!(composer::open(app, Request::New(Box::new(personal)))));
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-inline").is_some() && rt.find("composer-2-panel").is_some());

    press(&mut rt, Key::Text(",".to_owned()), command());
    settle(&mut rt, &woken);
    press_tab(&mut rt, &woken, "Accounts");
    click(&mut rt, &woken, "settings-account-2");
    // At the foot of the page, out of sight: Tab brings it into view.
    tab_to(&mut rt, "settings-remove-account");
    click(&mut rt, &woken, "settings-remove-account");
    click(&mut rt, &woken, "settings-remove-account-confirm");

    let app = &rt.state;
    assert!(app.store.account(fixture::WORK).is_none());
    assert_eq!((app.scope, &app.selection), (Scope::AllInboxes, &Selection::None), "its inbox gave way");
    assert!(rt.find("account-2").is_none() && rt.find("account-1").is_some(), "the sidebar lists only the other");
    assert!(rt.find("settings-account-2").is_none(), "Settings is back on the accounts that are left");
    assert!(rt.find("settings-account-1").is_some());

    press(&mut rt, Key::Escape, Mods::default());
    settle(&mut rt, &woken);
    assert!(rt.find("composer-2-panel").is_some(), "the other account's message is still being written");
    click(&mut rt, &woken, "composer-1-title-bar");
    assert!(shows(&rt, "It will be sent from nok@example.com instead."), "the reply from it says where it goes");
    let kept = |app: &App| app.store.messages_in(Scope::Mailbox(fixture::PERSONAL_DRAFTS));
    let reply = |app: &App, draft: MessageId| app.store.message(draft).unwrap().subject.starts_with("Re: ");
    assert!(kept(&rt.state).into_iter().any(|draft| reply(&rt.state, draft)), "and is kept there");
}

#[test]
fn a_removed_account_takes_how_the_person_writes_from_it_along() {
    use ore_ai::{Change, Provider};
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, _woken) = window(app);
    let address = |app: &App, id| app.store.account(id).unwrap().email.clone();
    let (work, personal) = (address(&rt.state, fixture::WORK), address(&rt.state, fixture::PERSONAL));
    rt.update(|app, _| {
        for address in [work.clone(), personal.clone()] {
            app.change_ai(Change::Style { address, guide: "- Brief".to_owned() });
        }
        app.change_ai(Change::Provider(Some(Provider::OpenAi)));
        ore_feature_settings::learn_style(app, fixture::WORK);
        assert!(!app.assistant.is_idle(), "the mail it sent waits to be read");
    });
    rt.update(|app, tx| app.remove_account(fixture::WORK, Removal::Here, tx.clock()));
    let setup = rt.state.assistant.setup();
    assert_eq!((setup.style(&work), setup.style(&personal)), ("", "- Brief"));
    assert!(rt.state.assistant.is_idle(), "nor is it learned any longer");
}

#[test]
fn an_address_taken_from_an_account_stays_in_the_composers_going_from_it_which_say_it_cant() {
    let (mut rt, woken) = window(demo());
    let aliases = vec![SenderAlias::new("hello@example.com")];
    rt.update(|app, _| app.edit_account(fixture::PERSONAL, AccountEdit::Aliases(aliases)));
    let from = Some("hello@example.com".to_owned());
    let prefill = Prefill { account: Some(fixture::PERSONAL), from, ..Prefill::default() };
    rt.update(|app, _| assert!(composer::open(app, Request::New(Box::new(prefill)))));
    settle(&mut rt, &woken);
    assert_eq!(sent_from(&rt, 1), "Nok Chaiyo <hello@example.com>");

    rt.update(|app, _| app.edit_account(fixture::PERSONAL, AccountEdit::Aliases(Vec::new())));
    settle(&mut rt, &woken);
    assert!(shows(&rt, UNAVAILABLE));
    assert_eq!(sent_from(&rt, 1), "hello@example.com", "never from another the person didn't choose");
    click(&mut rt, &woken, "composer-1-from-trigger");
    click(&mut rt, &woken, "composer-1-from-option-1:nok@example.com");
    assert_eq!(sent_from(&rt, 1), "Nok Chaiyo <nok@example.com>");
    assert!(!shows(&rt, UNAVAILABLE));
}

#[test]
fn an_address_written_again_in_settings_stays_the_one_its_composers_go_from() {
    let (mut rt, woken) = window(demo());
    let hello = SenderAlias::new("hello@example.com");
    rt.update(|app, _| app.edit_account(fixture::PERSONAL, AccountEdit::Aliases(vec![hello.clone()])));
    let from = Some(hello.email.clone());
    let prefill = Prefill { account: Some(fixture::PERSONAL), from, ..Prefill::default() };
    rt.update(|app, _| assert!(composer::open(app, Request::New(Box::new(prefill)))));
    settle(&mut rt, &woken);

    press(&mut rt, Key::Text(",".to_owned()), command());
    settle(&mut rt, &woken);
    press_tab(&mut rt, &woken, "Accounts");
    click(&mut rt, &woken, "settings-account-1");
    click(&mut rt, &woken, "settings-account-aliases");
    // All of it written again, the field empty on the way.
    press(&mut rt, Key::Command('a'), command());
    press(&mut rt, Key::Backspace, Mods::default());
    press(&mut rt, Key::Text("hello@example.com, hi@example.com".to_owned()), Mods::default());
    settle(&mut rt, &woken);
    // Quitting with the field still in focus.
    rt.update(|app, tx| app.close(tx));
    settle(&mut rt, &woken);

    let aliases = &rt.state.store.account(fixture::PERSONAL).unwrap().aliases;
    assert_eq!(aliases, &[hello, SenderAlias::new("hi@example.com")], "kept as Ore quits");
    assert!(!shows(&rt, UNAVAILABLE));
    assert_eq!(sent_from(&rt, 1), "Nok Chaiyo <hello@example.com>");
}

#[test]
fn the_open_message_of_a_removed_account_closes_and_the_list_keeps_its_place_at_the_nearest_row_that_stays() {
    let mut app = demo();
    let listed = rows(&app);
    // A message with another of its account's right below it, which goes too.
    let at = (0..listed.len() - 1)
        .find(|&i| account(&app, listed[i]) == fixture::WORK && account(&app, listed[i + 1]) == fixture::WORK)
        .expect("All Inboxes lists two work messages together");
    let stays = listed[at + 1..].iter().chain(listed[..at].iter().rev()).copied();
    let expected = stays.clone().find(|&m| account(&app, m) == fixture::PERSONAL).expect("personal mail is listed");
    app.open_message(listed[at]);
    app.store.apply(&MailIntent::one(Action::MarkRead(false), expected), format::now()).unwrap();

    app.remove_account(fixture::WORK, Removal::Here, 0.0);
    assert_eq!(app.selection, Selection::Closed(expected));
    assert!(!app.store.message(expected).unwrap().is_read(), "nothing opened, so nothing read");
}

#[test]
fn another_accounts_open_message_stays_open() {
    let mut app = demo();
    let personal = first_row(&app, fixture::PERSONAL);
    app.open_message(personal);
    app.remove_account(fixture::WORK, Removal::Here, 0.0);
    assert_eq!((app.scope, &app.selection), (Scope::AllInboxes, &Selection::One(personal)));
}

#[test]
fn changes_to_a_removed_accounts_mail_are_no_longer_offered_to_take_back() {
    let (mut rt, woken) = window(demo());
    let (personal, work) = (first_row(&rt.state, fixture::PERSONAL), first_row(&rt.state, fixture::WORK));
    rt.update(|app, _| {
        app.perform(MailIntent::one(Action::Archive, personal));
        app.perform(MailIntent::one(Action::Archive, work));
    });
    settle(&mut rt, &woken);
    assert_eq!(rt.state.notices.showing().count(), 1, "the work message's archiving is offered to take back");

    rt.update(|app, tx| app.remove_account(fixture::WORK, Removal::Here, tx.clock()));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.notices.showing().count(), 0, "its notice closed with it");
    assert!(rt.state.undo(0.0), "⌘Z takes back the other account's archiving");
    assert!(rows(&rt.state).contains(&personal));
    assert!(!rt.state.undo(0.0), "and nothing of the account removed");
}

#[test]
fn a_message_held_to_send_from_a_removed_account_goes_with_it() {
    let (mut app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    app.choices.undo_send = Duration::from_secs(30);
    let (mut rt, woken) = window(app);
    click(&mut rt, &woken, "reader-reply");
    press(&mut rt, Key::Text("d".to_owned()), shift_command());
    settle(&mut rt, &woken);
    assert_eq!(rt.state.store.outbox().count(), 1);
    assert_eq!(rt.state.notices.showing().count(), 1, "Sending, with Undo");

    rt.update(|app, tx| app.remove_account(fixture::WORK, Removal::Here, tx.clock()));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.store.outbox().count(), 0);
    assert_eq!(rt.state.notices.showing().count(), 0);
    assert!(!rt.state.undo(0.0), "there is nothing to take back");
}

#[test]
fn a_copy_that_cant_end_an_accounts_access_says_so_as_it_removes_the_account() {
    let (mut rt, woken) = window(demo());
    rt.update(|app, tx| app.remove_account(fixture::WORK, Removal::Revoking, tx.clock()));
    settle(&mut rt, &woken);
    assert!(rt.state.store.account(fixture::WORK).is_none(), "removed all the same");
    let name = demo().store.account(fixture::WORK).unwrap().title().to_owned();
    assert_eq!(told(&rt).into_iter().map(|(_, said)| said).collect::<Vec<_>>(), [unrevoked(&name)]);
}

#[test]
fn the_sidebar_forgets_that_a_removed_accounts_mailboxes_were_closed() {
    let mut app = demo();
    app.arrangement = Arrangement::restore(&[], [fixture::PERSONAL, fixture::WORK]);
    app.remove_account(fixture::WORK, Removal::Here, 0.0);
    assert_eq!(app.arrangement.closed().collect::<Vec<_>>(), [fixture::PERSONAL]);
}

#[test]
fn a_new_name_and_a_new_place_show_in_the_sidebar() {
    let (mut rt, _) = window(demo());
    assert!(top(&rt, "account-1") < top(&rt, "account-2"));
    rt.update(|app, _| {
        app.edit_account(fixture::PERSONAL, AccountEdit::Nickname("Home".to_owned()));
        app.move_account(fixture::WORK, 0);
    });
    // The sections glide to their new places.
    rt.frame(1.0);
    rt.frame(1.0);
    assert!(top(&rt, "account-2") < top(&rt, "account-1"));
    assert!(shows(&rt, "Home"), "the sidebar shows the account's new name");
}

#[test]
fn blocking_a_sender_says_so_and_unblocking_takes_it_back() {
    let (mut app, open) = reading(Scope::AllInboxes);
    let message = app.store.message(open).unwrap().clone();
    let email = message.from.email.clone();
    app.block_sender(message.account, &email, true);
    assert!(app.store.account(message.account).unwrap().blocks(&email));
    let said = said(&mut app);
    assert_eq!(said, [format!("Blocked {email}. New mail from them goes to Junk.")]);

    app.block_sender(message.account, &email, false);
    assert!(app.store.account(message.account).unwrap().blocked.is_empty());
}

#[test]
fn a_filter_like_a_message_opens_settings_on_its_account() {
    let (mut app, open) = reading(Scope::AllInboxes);
    let account = app.store.message(open).unwrap().account;
    app.filter_like(open);
    assert!(app.settings.is_open());
    assert_eq!(app.settings.opened_account(), Some(account));
}

#[test]
fn a_filter_run_on_the_mail_here_says_what_it_found() {
    let (mut app, open) = reading(Scope::AllInboxes);
    let message = app.store.message(open).unwrap().clone();
    let filter = ore_core::Filter {
        criteria: ore_core::filter::Criteria::from(&message.from.email),
        actions: ore_core::filter::Actions { star: true, ..Default::default() },
    };
    app.filter_existing(message.account, &filter);
    assert!(app.store.message(open).unwrap().is_flagged());
    let applied = said(&mut app);
    assert_eq!(applied.len(), 1);
    assert!(applied[0].starts_with("Filter applied to"), "{applied:?}");

    assert!(app.undo(0.0), "the whole of it is taken back at once");
    assert!(!app.store.message(open).unwrap().is_flagged());
    assert!(said(&mut app).is_empty());
}

/// What the notices say, once they show.
fn said(app: &mut App) -> Vec<String> {
    app.notices.poll(0.0, true);
    app.notices.showing().map(|(_, notice)| notice.text().to_owned()).collect()
}
