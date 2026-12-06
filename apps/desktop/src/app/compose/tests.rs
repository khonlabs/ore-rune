use ore_core::document::Href;
use ore_core::{MessageId, Scope, fixture};
use rune::Key;

use crate::app::App;
use crate::testing::{
    click, command, demo, press, reading, rows, settle, shift_command, shows, texts, told, type_text, typing, window,
};

fn drafts(app: &App, mailbox: ore_core::MailboxId) -> Vec<MessageId> {
    app.store.messages_in(Scope::Mailbox(mailbox)).into_owned()
}

#[test]
fn the_new_message_button_and_command_n_open_composers_with_the_keyboard_in_to() {
    let (mut rt, woken) = window(demo());
    click(&mut rt, &woken, "new-message");
    assert!(rt.find("composer-1-page").is_some());
    assert!(typing(&mut rt), "the keyboard is in To");

    // ⌘N works from inside a composer too.
    press(&mut rt, Key::Text("n".to_owned()), command());
    settle(&mut rt, &woken);
    assert!(rt.find("composer-2-page").is_some());
    assert!(rt.find("composer-1-page").is_none(), "the first waits minimized");
}

#[test]
fn a_draft_is_kept_once_typing_pauses_and_when_the_window_closes() {
    let (mut rt, woken) = window(demo());
    let before = drafts(&rt.state, fixture::PERSONAL_DRAFTS).len();
    click(&mut rt, &woken, "new-message");
    type_text(&mut rt, "ploy@ore.example");
    assert_eq!(drafts(&rt.state, fixture::PERSONAL_DRAFTS).len(), before, "not while typing");
    rt.frame(1.0);
    assert_eq!(drafts(&rt.state, fixture::PERSONAL_DRAFTS).len(), before + 1, "kept once it paused");

    click(&mut rt, &woken, "composer-1-title-bar");
    click(&mut rt, &woken, "composer-1-title-bar");
    type_text(&mut rt, ", nok@ore.example");
    rt.update(|app, tx| app.close(tx));
    let kept = drafts(&rt.state, fixture::PERSONAL_DRAFTS);
    let to: Vec<String> = kept
        .iter()
        .filter_map(|id| rt.state.store.message(*id))
        .flat_map(|m| m.to.iter().map(|a| a.email.clone()))
        .collect();
    assert!(to.contains(&"nok@ore.example".to_owned()), "what was typed last is kept as the window goes: {to:?}");
}

#[test]
fn a_reply_quotes_the_open_message_once_the_disk_has_read_it() {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    click(&mut rt, &woken, "reader-reply-all");
    assert!(rt.find("composer-1-page").is_some(), "settled, it has started");
    assert!(shows(&rt, "Re: ร่างดีไซน์หน้า Reader รอบสอง"));
    assert!(shows(&rt, "Ploy Srisuk wrote:"), "it quotes the message: {:?}", texts(&rt));
}

#[test]
fn command_r_and_r_answer_the_open_message_while_nothing_takes_typing() {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    press(&mut rt, Key::Text("r".to_owned()), command());
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_some(), "⌘R replies");

    // Typing in the composer is typing, not a key of the window's.
    type_text(&mut rt, "f");
    assert!(rt.find("composer-2-page").is_none());

    rt.update(|app, _| app.dock = ore_feature_composer::Dock::default());
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Text("f".to_owned()), shift_command());
    settle(&mut rt, &woken);
    assert!(shows(&rt, "Forwarded message"), "⇧⌘F forwards");
}

#[test]
fn a_forward_carries_the_files_of_the_message_it_forwards() {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    click(&mut rt, &woken, "reader-forward");
    assert!(shows(&rt, "Fwd: Re: ร่างดีไซน์หน้า Reader รอบสอง"));
    assert!(shows(&rt, "reader-states.png"), "its file is attached: {:?}", texts(&rt));
}

#[test]
fn a_draft_written_elsewhere_opens_from_the_reader_and_the_list() {
    let (app, draft) = reading(Scope::Mailbox(fixture::WORK_DRAFTS));
    let (mut rt, woken) = window(app);
    assert!(rt.find("reader-reply").is_none(), "a draft is gone on with, not answered");
    click(&mut rt, &woken, "reader-edit-draft");
    assert!(rt.find("composer-1-page").is_some());
    assert!(shows(&rt, "Outbox design"));
    assert!(shows(&rt, "every send gets an id before it leaves"), "its text, read from the disk");

    // Asking again brings that composer forward rather than opening another.
    rt.click(&format!("message-{}", draft.0));
    rt.click(&format!("message-{}", draft.0));
    settle(&mut rt, &woken);
    assert!(rt.find("composer-2-panel").is_none());
}

#[test]
fn discarding_a_draft_takes_it_out_of_drafts_and_the_list() {
    let (app, draft) = reading(Scope::Mailbox(fixture::WORK_DRAFTS));
    let (mut rt, woken) = window(app);
    click(&mut rt, &woken, "reader-edit-draft");
    press(&mut rt, Key::Backspace, shift_command());
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "composer-1-discard-confirm");
    assert!(rt.state.store.message(draft).is_none(), "gone for good");
    assert!(!rows(&rt.state).contains(&draft));
    assert!(rt.find("composer-1-panel").is_none());
}

#[test]
fn files_dropped_on_a_composer_are_read_off_the_window_thread_and_attached() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("agenda.txt");
    std::fs::write(&path, "10:00 design review").unwrap();
    let (mut rt, woken) = window(demo());
    click(&mut rt, &woken, "new-message");
    let (x, y) = rt.find("composer-1-panel").unwrap();
    rt.drop_files(vec![path, folder.path().join("missing.pdf")], Some((x, y)));
    settle(&mut rt, &woken);
    assert!(shows(&rt, "agenda.txt"));
    assert!(shows(&rt, "Couldn’t read “missing.pdf”, so it isn’t attached."), "{:?}", texts(&rt));
}

#[test]
fn notices_keep_clear_of_the_composer_in_the_corner() {
    let (mut rt, woken) = window(demo());
    click(&mut rt, &woken, "new-message");
    rt.update(|app, _| app.tell("Couldn’t keep your draft: disk full.".to_owned()));
    rt.frame(1.0 / 60.0);
    let [id] = told(&rt).iter().map(|(id, _)| *id).collect::<Vec<_>>()[..] else { panic!("one notice") };
    let notice = rt.presented(&format!("notice-{id}")).unwrap().0;
    let composer = rt.presented("composer-1-panel").unwrap().0;
    assert!(notice[0] + notice[2] <= composer[0], "the notice {notice:?} ends before the composer {composer:?}");
}

#[test]
fn a_mailto_link_in_a_message_opens_a_composer_filled_in_as_it_asks() {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    let link = Href::parse("mailto:ploy@ore.example?subject=Reader%20notes&body=Two%20things").unwrap();
    rt.update(|app, tx| app.open_link(&link, tx));
    settle(&mut rt, &woken);

    assert!(rt.find("composer-1-page").is_some(), "Ore writes it itself");
    assert!(shows(&rt, "Reader notes") && shows(&rt, "Two things"));
    assert!(told(&rt).is_empty(), "nothing went to the system: {:?}", told(&rt));
}
