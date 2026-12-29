use ore_core::{Account, Directory, DraftId, OutgoingAttachment, Provider};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::tests::{
    Host, added, asked, click, command, holding_keys, only, press_space, settle, texts, type_text, writing_new,
};

fn alert(title: &str) -> Alert {
    Alert::new(title, "Something to know.")
}

fn title(questions: &Questions) -> Option<&str> {
    match questions.asked()? {
        Asking::Alert(alert) => Some(&alert.title),
        _ => None,
    }
}

#[test]
fn what_there_is_to_tell_waits_for_what_is_asked_and_comes_in_turn() {
    let mut questions = Questions::default();
    questions.tell(alert("First"));
    assert_eq!(title(&questions), Some("First"), "at once, with nothing asked");
    questions.tell(alert("Second"));
    questions.settle();
    assert_eq!(title(&questions), Some("Second"));
    questions.settle();
    assert!(questions.asked().is_none());

    questions.ask(Asking::Discard);
    questions.tell(alert("Third"));
    assert!(matches!(questions.asked(), Some(Asking::Discard)), "the person is still asked what they were");
    assert!(questions.is_telling());
    assert!(matches!(questions.settle(), Some(Asking::Discard)));
    assert_eq!(title(&questions), Some("Third"));
}

#[test]
fn what_changed_again_before_it_was_read_is_told_once_as_it_is_now() {
    let told = |message: &str| Alert::new("Account Removed", message);
    let mut questions = Questions::default();
    questions.tell_anew(told("It goes from work instead."));
    questions.tell(alert("Couldn’t Attach"));
    questions.tell_anew(told("There is no other to send it from."));
    let Some(Asking::Alert(first)) = questions.settle() else { panic!("an alert") };
    assert_eq!(first, told("There is no other to send it from."));
    assert_eq!(title(&questions), Some("Couldn’t Attach"), "what else there is to tell is still told");
    questions.settle();
    assert!(questions.asked().is_none());
}

#[test]
fn an_alert_not_read_yet_comes_back_after_what_the_person_turned_to() {
    let mut questions = Questions::default();
    questions.tell(alert("First"));
    questions.tell(alert("Second"));
    questions.ask(Asking::Close);
    questions.settle();
    assert_eq!(title(&questions), Some("First"));
}

/// Presses Send on a message to someone from an account of `provider`'s with files of `sizes`.
fn sending(provider: Provider, sizes: &[usize]) -> Runtime<Host> {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    command(&mut rt, Key::Command('4'), false, true);
    type_text(&mut rt, "Films");
    let account = Account { provider, ..rt.state.store.accounts()[0].clone() };
    let mut store = ore_core::MailStore::new();
    store.add_account(account, Vec::new()).unwrap();
    rt.state.store = store;
    let files = sizes.iter().map(|&size| OutgoingAttachment {
        name: "film.mov".to_owned(),
        mime_type: "video/quicktime".to_owned(),
        data: vec![0; size].into(),
    });
    let files = files.collect();
    let id = rt.state.dock.front().unwrap();
    rt.update(|host, _| host.dock.writing_mut(id).unwrap().attach(files, 0.0));
    settle(&mut rt);
    command(&mut rt, Key::Enter, false, false);
    rt
}

fn says(rt: &Runtime<Host>, said: &str) -> bool {
    texts(rt).iter().any(|text| text.contains(said))
}

#[test]
fn files_too_many_for_the_account_to_send_are_said_before_the_message_leaves() {
    let mut rt = sending(Provider::Gmail, &[20_000_000, 20_000_000]);
    assert!(rt.state.sent.is_empty(), "it stays");
    assert!(says(&rt, "Its files come to 40 MB, and Gmail takes 25 MB in one message"), "{:?}", texts(&rt));
    // Return, pressed again out of habit, goes back to the message rather than sending it.
    command(&mut rt, Key::Enter, false, false);
    assert!(rt.state.sent.is_empty());
    if rt.find("composer-1-send-anyway").is_some() {
        click(&mut rt, "composer-1-send-anyway-cancel");
    }
    assert_eq!(only(&rt).draft.files.len(), 2);

    command(&mut rt, Key::Enter, false, false);
    click(&mut rt, "composer-1-send-anyway-confirm");
    assert_eq!(rt.state.sent.len(), 1, "their administrator may let them send more");
}

#[test]
fn a_limit_an_administrator_sets_is_said_as_one() {
    let rt = sending(Provider::Microsoft(Directory::Organization), &[20_000_000, 20_000_000]);
    assert!(says(&rt, "unless your organization allows more"), "{:?}", texts(&rt));
}

#[test]
fn files_the_account_takes_go_without_a_word() {
    let rt = sending(Provider::Gmail, &[12_000_000, 12_000_000]);
    assert_eq!(rt.state.sent.iter().map(|draft| draft.id.clone()).collect::<Vec<_>>(), [DraftId::new("D-1")]);
}

#[test]
fn a_menus_button_pressed_again_closes_it() {
    let mut rt = writing_new();
    // From offers more than one address to write from.
    rt.update(|host, _| _ = added(host, 9, true));
    type_text(&mut rt, "ploy@ore.example");
    let open = |rt: &Runtime<Host>| match rt.state.dock.composers()[0].questions.asked() {
        Some(Asking::InMenu(menu)) => Some(*menu),
        Some(other) => panic!("a menu, not {other:?}"),
        None => None,
    };
    for (button, menu) in [
        ("composer-1-from-trigger", InMenu::From { typing: true }),
        ("composer-1-schedule", InMenu::Schedule),
        ("composer-1-format-color", InMenu::Colour),
    ] {
        click(&mut rt, button);
        assert_eq!(open(&rt), Some(menu), "{button}");
        click(&mut rt, button);
        assert_eq!(open(&rt), None, "{button}");
    }
}

#[test]
fn the_from_menu_closes_to_where_the_person_was() {
    type Way = fn(&mut Runtime<Host>);
    fn press(rt: &mut Runtime<Host>, key: Key) {
        rt.key(KeyEvent { key, mods: Mods::default() });
        settle(rt);
    }
    let ways: [(&str, Way); 3] = [
        ("Escape", |rt| press(rt, Key::Escape)),
        ("its button", |rt| click(rt, "composer-1-from-trigger")),
        ("the address it goes from already", |rt| press(rt, Key::Enter)),
    ];
    for (closing, close) in ways {
        let mut rt = writing_new();
        rt.update(|host, _| _ = added(host, 9, true));
        click(&mut rt, "composer-1-subject");
        click(&mut rt, "composer-1-from-trigger");
        assert!(asked(&rt), "{closing}");
        close(&mut rt);
        assert!(!asked(&rt), "{closing}");
        type_text(&mut rt, "Lunch");
        assert_eq!(only(&rt).draft.subject, "Lunch", "typed on in Subject after {closing}");
    }

    // Who came to it by Tab stays on it.
    let mut rt = writing_new();
    rt.update(|host, _| _ = added(host, 9, true));
    rt.update(|_, tx| tx.focus("composer-1-from-trigger", true));
    settle(&mut rt);
    press_space(&mut rt);
    assert!(asked(&rt));
    press(&mut rt, Key::Escape);
    assert_eq!(holding_keys(&mut rt).as_deref(), Some("composer-1-from-trigger"));
}
