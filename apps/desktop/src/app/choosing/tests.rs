//! The reader following the list: each message it opens comes in from the side the list holds it
//! on, beside the one it showed before.

use std::sync::mpsc::Receiver;

use ore_core::{Action, Category, MailIntent, MailboxId, MailboxRole, MessageId, NewMessage, Scope, fixture};
use ore_feature_message_list as message_list;
use ore_feature_sidebar::{Arrangement, Space};
use ore_feature_workspace::{Adds, Shows, Way};
use rune::{ElementInfo, Key, Mods, Runtime};

use crate::app::{App, Half};
use crate::testing::{command, demo, go_to, go_to_mailbox, press, reading, rows, settle, type_key, window};

/// The Inbox in a window, its newest message open, and everything resting.
fn reading_inbox() -> (Runtime<App>, Receiver<()>, MessageId) {
    let (app, open) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    rest(&mut rt);
    (rt, woken, open)
}

/// Lands what moves, and has a frame take that in.
fn rest(rt: &mut Runtime<App>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// The page of `message`'s conversation, as the reader shows it.
fn page(rt: &Runtime<App>, message: MessageId) -> ElementInfo {
    let key = format!("reader-{}", message.0);
    let shown = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(&key) && !element.exiting);
    shown.unwrap_or_else(|| panic!("the reader shows {key}"))
}

/// How far below where it rests `message`'s page is drawn; above it, when that is negative.
fn below(rt: &Runtime<App>, message: MessageId) -> f32 {
    let page = page(rt, message);
    page.rect[1] - page.target[1]
}

/// Whether anything of `message`'s page is drawn, on its way out or not.
fn drawn(rt: &Runtime<App>, message: MessageId) -> bool {
    let key = format!("reader-{}", message.0);
    rt.elements().into_iter().any(|element| element.key.as_deref() == Some(&key))
}

#[test]
fn a_message_further_down_comes_up_from_below_and_one_further_up_down_from_above() {
    let (mut rt, _woken, first) = reading_inbox();
    let second = rows(&rt.state)[1];
    let actions = rt.presented("reader-actions").expect("the toolbar has the reader's actions").0;

    press(&mut rt, Key::Down, Mods::default());
    assert!(below(&rt, second) > 0.0, "it comes up from below");
    assert!(page(&rt, second).opacity < 1.0, "fading in");
    assert!(!drawn(&rt, first), "the message before goes at once");
    assert_eq!(rt.presented("reader-actions").map(|(rect, _)| rect), Some(actions), "the actions stay put");
    rest(&mut rt);
    assert_eq!((below(&rt, second), page(&rt, second).opacity), (0.0, 1.0));

    press(&mut rt, Key::Up, Mods::default());
    assert!(below(&rt, first) < 0.0, "it comes down from above");
    let reader = rt.presented("reader").expect("the reader shows").0;
    assert_eq!(page(&rt, first).visible[1], reader[1], "within the reader, never over the toolbar");
}

#[test]
fn a_message_opening_where_one_was_filed_away_shows_at_once_and_coming_back_it_comes_from_above() {
    let (mut rt, _woken, first) = reading_inbox();

    type_key(&mut rt, 'e');
    let next = rt.state.selection.open().expect("the next message opens");
    assert_ne!(next, first);
    assert_eq!((below(&rt, next), page(&rt, next).opacity), (0.0, 1.0), "where it rests, at once");
    rest(&mut rt);

    press(&mut rt, Key::Command('z'), command());
    assert_eq!(rt.state.selection.open(), Some(first), "the one filed away opens again where it was");
    assert!(below(&rt, first) < 0.0, "above the one shown");
}

#[test]
fn under_reduce_motion_the_next_message_only_fades_in() {
    let (mut rt, _woken, _) = reading_inbox();
    let second = rows(&rt.state)[1];
    rt.set_system_reduced_motion(true);

    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(below(&rt, second), 0.0, "it doesn't move");
    assert!(page(&rt, second).opacity < 1.0, "it fades in");
}

#[test]
fn back_from_the_calendar_the_message_shows_where_it_rests() {
    let (mut rt, woken, _) = reading_inbox();
    let second = rows(&rt.state)[1];
    press(&mut rt, Key::Down, Mods::default());
    rest(&mut rt);

    go_to(&mut rt, &woken, Half::Calendar);
    rt.update(|app, _| app.show_half(Half::Mail));
    rt.frame(1.0 / 60.0);
    assert_eq!(below(&rt, second), 0.0, "it doesn't come in from below again");
}

#[test]
fn going_to_an_older_message_of_a_conversation_the_list_shows_keeps_the_list() {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    assert!(rt.state.choices.group_conversations, "the list is by conversation");
    let shown = ore_feature_message_list::rows(&rt.state);
    let older = shown
        .iter()
        .flat_map(|row| ore_feature_message_list::stood_for(&rt.state, [*row]))
        .find(|id| !shown.contains(id))
        .expect("a conversation of the Inbox holds more than its row");
    // From no conversation open: one open beside it would keep the list anyway.
    rt.update(|app, _| app.choose(ore_core::selection::Event::Clear));
    rt.update(|app, _| app.go_to(older));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.scope, Scope::Mailbox(fixture::WORK_INBOX), "the list stays where it was");
    assert_eq!(rt.state.selection.open(), Some(older));
}

/// The demo in a window, its sidebar in `space`, and everything resting.
fn in_space(space: Space) -> (Runtime<App>, Receiver<()>) {
    let mut app = demo();
    app.arrangement = Arrangement::restore(&[], [], space);
    app.open_scope(match space {
        Space::All => Scope::AllInboxes,
        Space::Account(account) => Scope::Mailbox(app.store.mailbox_with_role(account, MailboxRole::Inbox).unwrap().id),
    });
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    assert_eq!(rt.state.arrangement.space(), space);
    (rt, woken)
}

/// Goes to `message` as its notification does, and says what the list then shows and the space the
/// sidebar is in.
fn go_to_mail(rt: &mut Runtime<App>, woken: &Receiver<()>, message: MessageId) -> (Scope, Space) {
    rt.update(|app, _| app.go_to(message));
    settle(rt, woken);
    assert_eq!(rt.state.selection.open(), Some(message));
    assert!(message_list::lists(&rt.state, message), "the list beside it has it");
    (rt.state.scope, rt.state.arrangement.space())
}

fn first_in(app: &App, mailbox: MailboxId) -> MessageId {
    app.store.messages_in(Scope::Mailbox(mailbox))[0]
}

/// Files a message of the personal account's inbox away, and gives it.
fn archived(rt: &mut Runtime<App>, woken: &Receiver<()>) -> MessageId {
    let message = first_in(&rt.state, fixture::PERSONAL_INBOX);
    let intent = MailIntent::new(Action::Archive, rt.state.store.conversation(message));
    rt.update(|app, _| drop(app.store.apply(&intent, fixture::DAY0).unwrap()));
    settle(rt, woken);
    message
}

#[test]
fn mail_opened_from_elsewhere_shows_in_the_space_the_person_is_in_where_that_lists_it() {
    let (mut rt, woken) = in_space(Space::Account(fixture::WORK));
    let work = Space::Account(fixture::WORK);
    rt.update(|app, _| app.show_scope(Scope::Mailbox(fixture::WORK_TRASH)));
    let mail = first_in(&rt.state, fixture::WORK_INBOX);
    assert_eq!(go_to_mail(&mut rt, &woken, mail), (Scope::Mailbox(fixture::WORK_INBOX), work), "not everyone's inbox");

    // Another account's isn't in this space: the sidebar turns to where it is.
    let other = first_in(&rt.state, fixture::PERSONAL_INBOX);
    assert_eq!(go_to_mail(&mut rt, &woken, other), (Scope::AllInboxes, Space::All));

    let (mut rt, woken) = in_space(Space::All);
    // Filed away, it is in All Mail there, its account's mailboxes being closed.
    let archived = archived(&mut rt, &woken);
    assert_eq!(go_to_mail(&mut rt, &woken, archived), (Scope::AllMail, Space::All));
    // What was thrown away is in none of those views, only in its account's Trash.
    let thrown = first_in(&rt.state, fixture::PERSONAL_TRASH);
    let trash = Scope::Mailbox(fixture::PERSONAL_TRASH);
    assert_eq!(go_to_mail(&mut rt, &woken, thrown), (trash, Space::Account(fixture::PERSONAL)));
}

#[test]
fn an_answered_conversations_earlier_mail_filed_away_is_gone_to_under_its_row() {
    let (mut rt, woken) = in_space(Space::All);
    let earlier = first_in(&rt.state, fixture::WORK_INBOX);
    let conversation = rt.state.store.conversation(earlier);
    // All of it filed away, then an answer that comes under another tab than its own.
    let answer = NewMessage {
        account: fixture::WORK,
        mailboxes: vec![fixture::WORK_INBOX],
        received: fixture::DAY0,
        thread_hint: Some("gm-reader".to_owned()),
        category: Category::Updates,
        ..NewMessage::default()
    };
    rt.update(|app, _| drop(app.store.apply(&MailIntent::new(Action::Archive, conversation), fixture::DAY0).unwrap()));
    let answer = rt.state.store.ingest(answer).unwrap();
    assert!(rt.state.store.conversation(answer).contains(&earlier));
    rt.update(|app, _| message_list::choose_tab(app, Some(Category::Promotions)));
    settle(&mut rt, &woken);

    assert_eq!(go_to_mail(&mut rt, &woken, earlier), (Scope::AllInboxes, Space::All), "the list its row is in");
    assert!(rows(&rt.state).contains(&answer), "under the tab its row is in");

    // Thrown away it is with the rest no more, only in Trash.
    rt.update(|app, _| drop(app.store.apply(&MailIntent::new(Action::Trash, [earlier]), fixture::DAY0).unwrap()));
    settle(&mut rt, &woken);
    assert!(!message_list::lists(&rt.state, earlier));
}

#[test]
fn the_open_message_chosen_again_brings_its_page_back_into_sight() {
    let (mut rt, woken, open) = reading_inbox();
    let page = |rt: &Runtime<App>| rt.state.workspace.tab().pane_showing(Shows::Page).expect("a page");
    for again in [App::go_to, App::open_message] {
        let id = page(&rt);
        rt.update(|app, _| app.workspace.minimize(id));
        settle(&mut rt, &woken);
        assert!(!rt.state.workspace.tab().has_open(Shows::Page));
        rt.update(|app, _| again(app, open));
        settle(&mut rt, &woken);
        assert!(rt.state.workspace.tab().has_open(Shows::Page));
        assert_eq!(rt.state.selection.open(), Some(open));
    }
}

#[test]
fn mail_under_another_tab_of_the_inbox_gone_to_shows_under_its_own() {
    let (mut rt, woken) = in_space(Space::All);
    rt.update(|app, _| message_list::choose_tab(app, Some(Category::Primary)));
    let inbox = rt.state.store.messages_in(Scope::AllInboxes).into_owned();
    let elsewhere = |id: &MessageId| rt.state.store.message(*id).unwrap().category == Category::Promotions;
    let offer = inbox.into_iter().find(elsewhere).expect("an offer in the inbox");
    rt.update(|app, _| app.show_scope(Scope::Flagged));
    settle(&mut rt, &woken);

    assert_eq!(go_to_mail(&mut rt, &woken, offer), (Scope::AllInboxes, Space::All));
    assert!(rows(&rt.state).contains(&offer), "its row shows, not Primary's alone");
}

#[test]
fn mail_a_search_found_and_the_mailbox_searched_doesnt_hold_is_gone_to_where_it_is() {
    let (mut rt, woken) = in_space(Space::All);
    let archived = archived(&mut rt, &woken);
    let subject = rt.state.store.message(archived).unwrap().subject.clone();
    rt.update(|app, _| message_list::search_for(app, &subject));
    settle(&mut rt, &woken);
    assert!(rows(&rt.state).contains(&archived), "it is among what was found");
    assert_eq!(go_to_mail(&mut rt, &woken, archived), (Scope::AllMail, Space::All));
}

#[test]
fn the_sidebar_stays_as_it_is_while_the_tab_has_no_list_to_mark_in_it_and_turns_once_it_has() {
    let (mut rt, woken) = in_space(Space::Account(fixture::WORK));
    let mail = first_in(&rt.state, fixture::PERSONAL_INBOX);
    rt.update(|app, _| {
        app.new_tab();
        app.go_to(mail);
    });
    settle(&mut rt, &woken);
    assert_eq!(rt.state.arrangement.space(), Space::Account(fixture::WORK));
    rt.update(|app, _| app.add(Adds::Pane(Shows::List)));
    settle(&mut rt, &woken);
    assert_eq!((rt.state.scope, rt.state.arrangement.space()), (Scope::AllInboxes, Space::All));

    // Back in the tab before, whose list is the work inbox still.
    let first = rt.state.workspace.tabs()[0].id;
    rt.update(|app, _| app.show_tab(first));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.scope, Scope::Mailbox(fixture::WORK_INBOX));
    assert_eq!(rt.state.arrangement.space(), Space::Account(fixture::WORK));
}

#[test]
fn going_back_to_a_mailbox_turns_the_sidebar_to_it() {
    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);
    for mailbox in [fixture::WORK_INBOX, fixture::PERSONAL_INBOX] {
        go_to_mailbox(&mut rt, &woken, mailbox);
        let first = rows(&rt.state)[0];
        rt.update(|app, _| app.open_message(first));
        settle(&mut rt, &woken);
    }
    assert_eq!(rt.state.arrangement.space(), Space::Account(fixture::PERSONAL));
    while rt.state.scope != Scope::Mailbox(fixture::WORK_INBOX) {
        rt.update(|app, _| assert!(app.go(Way::Back), "the work inbox is on the way back"));
        settle(&mut rt, &woken);
    }
    assert_eq!(rt.state.arrangement.space(), Space::Account(fixture::WORK));
}
