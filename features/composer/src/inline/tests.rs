use ore_core::{Answer, MessageId};
use rune::{Key, KeyEvent, Mods, Runtime};

use crate::tests::{Host, click, command, enter, focused, message, only, read_original, settle, type_text, window};
use crate::writing::Field;
use crate::{Request, follow_reader, open};

const LUNCH: &str = "Hey!\n\nAre you free for lunch on Friday?";

/// A window whose reader shows the lunch conversation, a reply to its message written under it
/// and started.
fn answering() -> (Runtime<Host>, MessageId) {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| host.reading = host.store.conversation(lunch).to_vec());
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Reply))));
    settle(&mut rt);
    assert!(rt.find("composer-1-preparing").is_some(), "it waits for what it quotes in its place");
    let composer = rt.state.reads[0].0;
    rt.update(|host, _| read_original(host, composer, LUNCH.to_owned()));
    settle(&mut rt);
    (rt, lunch)
}

#[test]
fn an_answer_to_the_conversation_the_reader_shows_is_written_under_it_as_gmail_writes_one() {
    let (mut rt, _) = answering();
    assert!(rt.find("composer-1-inline").is_some());
    assert!(rt.find("composer-dock").is_none() && rt.find("composer-1-title-bar").is_none(), "not in the corner");
    let names = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("composer-1-names")).expect("names");
    assert_eq!(names.label.as_deref(), Some("Recipients: Anan Thongdee"));
    assert!(rt.find("composer-1-to").is_none() && rt.find("composer-1-subject").is_none(), "no fields to fill");
    assert_eq!(focused(only(&rt)), Some(Field::Body), "the keyboard is in the message");
    assert_eq!(rt.state.dock.front(), rt.state.dock.composers().first().map(|composer| composer.id));

    type_text(&mut rt, "Friday works.");
    enter(&mut rt);
    type_text(&mut rt, "See you!");
    command(&mut rt, Key::Enter, false, false);
    assert_eq!(rt.state.sent.len(), 1, "⌘Return sends it from where it is");
    assert!(rt.state.sent[0].text.starts_with("Friday works.\nSee you!"), "{:?}", rt.state.sent[0].text);
    assert!(rt.find("composer-1-inline").is_none());
}

#[test]
fn pressing_the_names_shows_to_cc_and_bcc_in_their_place() {
    let (mut rt, _) = answering();
    click(&mut rt, "composer-1-names");
    assert!(rt.find("composer-1-names").is_none());
    assert!(rt.find("composer-1-to").is_some() && rt.find("composer-1-cc").is_some());
    assert!(rt.find("composer-1-subject").is_none(), "the subject stays the corner's");
    assert_eq!(focused(only(&rt)), Some(Field::To));
}

#[test]
fn pop_out_moves_the_answer_to_the_corner_as_it_was() {
    let (mut rt, _) = answering();
    type_text(&mut rt, "Friday works.");
    click(&mut rt, "composer-1-pop-out");
    assert!(rt.find("composer-1-inline").is_none());
    assert!(rt.find("composer-1-panel").is_some() && rt.find("composer-1-subject").is_some(), "with every field");
    assert!(only(&rt).draft.text.starts_with("Friday works."));
    assert_eq!(focused(only(&rt)), Some(Field::Body), "the keyboard where it was");
    assert_eq!(rt.state.dock.expanded(), rt.state.dock.front());
}

#[test]
fn escape_takes_away_an_answer_with_nothing_written_in_it_and_leaves_one_that_says_something() {
    let (mut rt, _) = answering();
    let escape = |rt: &mut Runtime<Host>| {
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        settle(rt);
    };
    type_text(&mut rt, "Friday");
    escape(&mut rt);
    type_text(&mut rt, " works.");
    assert!(only(&rt).draft.text.starts_with("Friday works."), "{:?}", only(&rt).draft.text);

    for _ in 0.."Friday works.".len() {
        rt.key(KeyEvent { key: Key::Backspace, mods: Mods::default() });
    }
    settle(&mut rt);
    escape(&mut rt);
    assert!(rt.state.dock.is_empty());
    assert_eq!(rt.state.saves, 0, "nor is it kept in Drafts");
}

#[test]
fn going_to_the_subject_pops_the_answer_out_to_where_it_shows() {
    let (mut rt, _) = answering();
    command(&mut rt, Key::Text("4".to_owned()), false, true);
    assert!(rt.find("composer-1-panel").is_some());
    assert_eq!(focused(only(&rt)), Some(Field::Subject));
}

#[test]
fn an_answer_takes_the_front_from_the_corner_which_minimizes_out_of_its_way() {
    let mut rt = window();
    rt.update(|host, _| assert!(open(host, Request::New(Box::default()))));
    settle(&mut rt);
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| host.reading = host.store.conversation(lunch).to_vec());
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Reply))));
    settle(&mut rt);
    assert_eq!(rt.state.dock.expanded(), None, "the new message is minimized to its title bar");
    assert!(rt.find("composer-1-title-bar").is_some() && rt.find("composer-2-inline").is_some());
}

#[test]
fn an_answer_left_without_a_word_goes_with_its_conversation() {
    let (mut rt, _) = answering();
    rt.update(|host, _| {
        host.reading.clear();
        follow_reader(host);
    });
    settle(&mut rt);
    assert!(rt.state.dock.is_empty(), "nothing of the person's is lost");
    assert_eq!(rt.state.saves, 0, "nor kept in Drafts");
}

#[test]
fn an_answer_written_in_waits_for_its_conversation_to_show_again() {
    let (mut rt, lunch) = answering();
    type_text(&mut rt, "Friday works.");
    rt.update(|host, _| {
        host.reading.clear();
        follow_reader(host);
    });
    settle(&mut rt);
    assert_eq!(rt.state.dock.composers().len(), 1);
    assert_eq!(rt.state.dock.front(), None, "out of the front while it can't be seen");
    assert!(rt.find("composer-1-inline").is_none() && rt.find("composer-dock").is_none());

    rt.update(|host, _| host.reading = host.store.conversation(lunch).to_vec());
    settle(&mut rt);
    assert!(rt.find("composer-1-inline").is_some(), "back under it, as it was");
    assert!(only(&rt).draft.text.starts_with("Friday works."));
}

#[test]
fn an_answer_asked_for_again_away_from_its_conversation_comes_to_the_corner() {
    let (mut rt, lunch) = answering();
    type_text(&mut rt, "Friday works.");
    rt.update(|host, _| {
        host.reading.clear();
        follow_reader(host);
    });
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Reply))));
    settle(&mut rt);
    assert_eq!(rt.state.dock.composers().len(), 1, "the same answer");
    assert!(rt.find("composer-1-panel").is_some() && rt.state.dock.expanded().is_some());
}

/// Deletes `message` for good from the mail of `host`.
fn delete_forever(host: &mut Host, message: MessageId) {
    for action in [ore_core::Action::Trash, ore_core::Action::DeleteForever] {
        host.store.apply(&ore_core::MailIntent::one(action, message), ore_core::fixture::DAY0).unwrap();
    }
}

#[test]
fn an_answer_whose_message_is_gone_comes_to_the_corner_with_what_it_says() {
    let (mut rt, lunch) = answering();
    type_text(&mut rt, "Friday works.");
    rt.update(|host, _| {
        delete_forever(host, lunch);
        follow_reader(host);
    });
    settle(&mut rt);
    assert!(rt.find("composer-1-title-bar").is_some(), "minimized in the corner, at hand");
    assert!(only(&rt).draft.text.starts_with("Friday works."));
}

#[test]
fn an_answer_whose_message_goes_while_its_menu_is_open_asks_nothing_in_the_corner() {
    let (mut rt, lunch) = answering();
    type_text(&mut rt, "Friday works.");
    click(&mut rt, "composer-1-kind");
    assert!(rt.state.dock.is_asking());
    rt.update(|host, _| {
        delete_forever(host, lunch);
        follow_reader(host);
    });
    settle(&mut rt);
    assert!(rt.find("composer-1-panel").is_some());
    assert!(!rt.state.dock.is_asking(), "a menu the corner doesn't show would hold the window's keys for nothing");
}

#[test]
fn an_answer_whose_message_goes_leaves_the_keyboard_where_the_person_took_it() {
    for typing in [true, false] {
        let (mut rt, lunch) = answering();
        type_text(&mut rt, "Friday works.");
        if !typing {
            rt.update(|_, tx| tx.blur());
            settle(&mut rt);
        }
        rt.update(|host, _| {
            delete_forever(host, lunch);
            follow_reader(host);
        });
        settle(&mut rt);
        assert_eq!(rt.state.dock.expanded(), rt.state.dock.front(), "expanded in the corner");
        assert_eq!(focused(only(&rt)), typing.then_some(Field::Body), "typing in it: {typing}");
        type_text(&mut rt, " See you!");
        assert_eq!(only(&rt).draft.text.contains("Friday works. See you!"), typing);
    }
}

#[test]
fn an_answer_the_assistant_is_writing_waits_for_its_conversation_with_what_it_wrote() {
    let (mut rt, lunch) = answering();
    rt.state.assistant = crate::tests::offering(ore_ai::Offer::Ready);
    rt.invalidate();
    settle(&mut rt);
    click(&mut rt, "composer-1-assist");
    click(&mut rt, "composer-1-assist-write");
    rt.update(|host, _| {
        host.reading.clear();
        follow_reader(host);
    });
    settle(&mut rt);
    assert_eq!(rt.state.dock.composers().len(), 1, "they asked for it, and read something else meanwhile");

    rt.update(|host, _| assert!(crate::assisted(host, ore_ai::AskId(1), Ok("Friday works.".to_owned()), 1.0)));
    rt.update(|host, _| host.reading = host.store.conversation(lunch).to_vec());
    settle(&mut rt);
    assert!(only(&rt).draft.text.starts_with("Friday works."));
}
