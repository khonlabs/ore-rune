use std::sync::Arc;
use std::sync::mpsc::Receiver;

use ore_core::{Action, MailIntent, MessageId, Scope, Selection, fixture};
use ore_feature_sidebar::{Arrangement, Mailboxes, Space, recent_key, row_key};
use ore_feature_workspace::{Place, Shows};
use rune::{Key, Mods, Runtime};

use super::{MOST, Recents};
use crate::App;
use crate::app::Outside;
use crate::app::fake_web::FakeWeb;
use crate::testing::{demo, press, settle, tab_to, window};

#[test]
fn the_conversation_read_last_leads_and_one_read_again_keeps_its_place() {
    let store = fixture::demo();
    let mail = store.messages_in(Scope::AllMail).into_owned();
    let mut conversations: Vec<MessageId> = Vec::new();
    for message in mail {
        if !conversations.iter().any(|&other| store.conversation(other).contains(&message)) {
            conversations.push(message);
        }
    }
    assert!(conversations.len() > MOST, "the demo has more conversations than are kept");

    let mut recents = Recents::default();
    for &message in &conversations[..3] {
        recents.follow(&store, Some(message));
    }
    let [first, second, third] = [conversations[0], conversations[1], conversations[2]];
    assert_eq!(recents.messages(), [third, second, first]);

    recents.follow(&store, Some(first));
    assert_eq!(recents.messages(), [third, second, first], "read again: where it was");

    recents.forget(&store, second);
    assert_eq!(recents.messages(), [third, first]);
    assert_eq!(Recents::kept(recents.to_keep()).messages(), recents.messages(), "kept and read back");

    for &message in &conversations {
        recents.follow(&store, Some(message));
    }
    assert_eq!(recents.messages().len(), MOST);
}

#[test]
fn another_message_of_a_conversation_is_no_other_recent() {
    let store = fixture::demo();
    let all = store.messages_in(Scope::AllMail).into_owned();
    let of_several = all.into_iter().map(|message| store.conversation(message)).find(|all| all.len() > 1);
    let of_several = of_several.expect("the demo has a conversation of several messages");
    let mut recents = Recents::default();
    recents.follow(&store, Some(of_several[0]));
    recents.follow(&store, Some(of_several[1]));
    assert_eq!(recents.messages(), [of_several[0]]);
}

#[test]
fn mail_that_is_gone_makes_room() {
    let store = fixture::demo();
    let mut recents = Recents::kept(vec![u64::MAX]);
    let message = store.messages_in(Scope::AllMail)[0];
    recents.follow(&store, Some(message));
    assert_eq!(recents.messages(), [message]);
}

#[test]
fn one_taken_out_while_it_is_open_stays_out_until_the_person_comes_back_to_it() {
    let store = fixture::demo();
    let messages = store.messages_in(Scope::AllInboxes);
    let (open, other) =
        (messages[0], messages.iter().copied().find(|&id| !store.conversation(messages[0]).contains(&id)));
    let mut recents = Recents::default();
    recents.follow(&store, Some(open));
    recents.forget(&store, open);
    recents.follow(&store, Some(open));
    assert!(recents.messages().is_empty());
    recents.follow(&store, other);
    recents.follow(&store, Some(open));
    assert_eq!(recents.messages()[0], open);
}

#[test]
fn a_message_of_a_conversation_read_before_is_no_other_recent_though_that_one_was_thrown_away() {
    let mut store = fixture::demo();
    let all = store.messages_in(Scope::AllMail).into_owned();
    let conversation = all.into_iter().map(|message| store.conversation(message)).find(|all| all.len() > 1).unwrap();
    let (first, last) = (conversation[0], conversation[conversation.len() - 1]);
    let mut recents = Recents::default();
    recents.follow(&store, Some(first));
    store.apply(&MailIntent::new(Action::Trash, [first]), fixture::DAY0).unwrap();
    recents.follow(&store, Some(last));
    assert_eq!(recents.messages(), [first]);
    recents.forget(&store, last);
    assert!(recents.messages().is_empty(), "the conversation goes whole");
}

/// The demo with its accounts' mailboxes open under one another and `recents` read last, in a
/// window, the keyboard on All Mail.
fn on_all_mail(recents: &[MessageId]) -> (Runtime<App>, Receiver<()>) {
    let mut app = demo();
    let open = [fixture::PERSONAL, fixture::WORK].map(|account| (account, Mailboxes::Open));
    app.arrangement = Arrangement::restore(&[], open, Space::All);
    app.recents = Recents::kept(recents.iter().map(|message| message.0).collect());
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    tab_to(&mut rt, &row_key(Scope::AllInboxes));
    for _ in 0..4 {
        press(&mut rt, Key::Down, Mods::default());
    }
    assert_eq!(rt.presented_focus_key(), Some(&*row_key(Scope::AllMail)));
    (rt, woken)
}

/// Two unread messages of the demo, of conversations of their own.
fn two_unread() -> [MessageId; 2] {
    let store = fixture::demo();
    let mut unread = store.messages_in(Scope::AllInboxes).into_owned();
    unread.retain(|&message| !store.message(message).unwrap().is_read());
    [unread[0], unread[1]]
}

#[test]
fn the_arrows_go_from_mailbox_to_mailbox_past_recents_and_open_nothing() {
    let read = two_unread();
    let (mut rt, _woken) = on_all_mail(&read);
    let on = |rt: &Runtime<App>| rt.presented_focus_key().unwrap_or_default().to_owned();
    press(&mut rt, Key::Down, Mods::default());
    assert!(on(&rt).starts_with("mailbox-"), "an account's mailbox, not {}", on(&rt));
    assert!(matches!(rt.state.scope, Scope::Mailbox(_)), "which shows");
    press(&mut rt, Key::Up, Mods::default());
    assert_eq!(on(&rt), row_key(Scope::AllMail));
    assert_eq!(rt.state.selection.open(), None);
    assert!(read.iter().all(|&message| !rt.state.store.message(message).unwrap().is_read()));
}

#[test]
fn tab_goes_to_recents_where_the_arrows_move_and_return_opens() {
    let [first, second] = two_unread();
    let (mut rt, woken) = on_all_mail(&[first, second]);
    tab_to(&mut rt, &recent_key(first));
    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(rt.presented_focus_key(), Some(&*recent_key(second)));
    assert_eq!(rt.state.selection.open(), None, "coming to one opens nothing");
    press(&mut rt, Key::Enter, Mods::default());
    settle(&mut rt, &woken);
    assert_eq!(rt.state.selection.open(), Some(second));
}

#[test]
fn mail_gone_by_the_next_launch_is_in_neither_recents_nor_a_tab_for_new_mail_to_stand_in_for() {
    let folder = tempfile::tempdir().unwrap();
    let mail = folder.path().join("Mail.sqlite");
    let mut app = App::on_file(mail, Outside::memory(Arc::new(FakeWeb::default()), None));
    let gone = MessageId(1);
    app.recents = Recents::kept(vec![gone.0]);
    let place = Place { selection: Selection::One(gone), ..Place::default() };
    app.workspace.open_tab(&[Shows::Page], Place::default(), place);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);

    assert!(rt.state.recents.messages().is_empty());
    assert!(rt.state.workspace.tabs().iter().all(|tab| tab.left().selection == Selection::None));
}

#[test]
fn opening_one_filed_away_leaves_the_sidebar_and_the_keyboard_where_they_are() {
    let mut app = demo();
    let archived = app.store.messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX))[0];
    let conversation = app.store.conversation(archived);
    app.store.apply(&MailIntent::new(Action::Archive, conversation), fixture::DAY0).unwrap();
    app.recents = Recents::kept(vec![archived.0, two_unread()[0].0]);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    tab_to(&mut rt, &recent_key(archived));
    press(&mut rt, Key::Enter, Mods::default());
    settle(&mut rt, &woken);
    assert_eq!(rt.state.selection.open(), Some(archived));
    assert_eq!((rt.state.scope, rt.state.arrangement.space()), (Scope::AllMail, Space::All));
    assert_eq!(rt.presented_focus_key(), Some(&*recent_key(archived)));
}

#[test]
fn opening_one_thrown_away_takes_the_keyboard_to_the_mailbox_it_is_in() {
    let thrown = fixture::demo().messages_in(Scope::Mailbox(fixture::PERSONAL_TRASH))[0];
    let mut app = demo();
    app.recents = Recents::kept(vec![thrown.0]);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    tab_to(&mut rt, &recent_key(thrown));
    press(&mut rt, Key::Enter, Mods::default());
    settle(&mut rt, &woken);
    let trash = Scope::Mailbox(fixture::PERSONAL_TRASH);
    assert_eq!((rt.state.scope, rt.state.arrangement.space()), (trash, Space::Account(fixture::PERSONAL)));
    assert_eq!(rt.presented_focus_key(), Some(&*row_key(trash)), "the sidebar turned under it");
}

#[test]
fn delete_on_a_recent_takes_it_out_and_leaves_the_mail_that_is_open() {
    let [open, recent] = two_unread();
    let mut app = demo();
    app.open_message(open);
    app.recents = Recents::kept(vec![open.0, recent.0]);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let filed = rt.state.store.message(open).unwrap().mailboxes.clone();
    tab_to(&mut rt, &recent_key(open));
    press(&mut rt, Key::Down, Mods::default());
    press(&mut rt, Key::Backspace, Mods::default());
    settle(&mut rt, &woken);
    assert_eq!(rt.state.recents.messages(), [open]);
    assert_eq!(rt.state.store.message(open).unwrap().mailboxes, filed, "it wasn't thrown away");
}
