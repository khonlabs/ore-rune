use std::path::PathBuf;

use ore_core::{Answer, DraftId, MessageId};
use rune::{ClipboardContent, ClipboardImage, Key, Runtime};

use crate::tests::{
    Host, click, command, compose, drafted, enter, file, focused, holding_keys, message, only, press_space,
    read_original, says, settle, type_text, window,
};
use crate::writing::Field;
use crate::{Request, attach, follow_reader, open};

/// A window where `answer` to the lunch message, written under it, waits for what it says.
fn waiting(answer: Answer) -> (Runtime<Host>, MessageId) {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| host.reading = host.store.conversation(lunch).to_vec());
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, answer))));
    settle(&mut rt);
    (rt, lunch)
}

/// What the message answered says came.
fn come(rt: &mut Runtime<Host>) {
    let composer = rt.state.reads[0].0;
    rt.update(|host, _| read_original(host, composer, "Lunch?".to_owned()));
    settle(rt);
}

#[test]
fn what_is_typed_ahead_is_in_the_reply_as_it_starts_and_goes_on_from_there() {
    let (mut rt, _) = waiting(Answer::Reply);
    type_text(&mut rt, "Hey,");
    enter(&mut rt);
    type_text(&mut rt, "Friday works");
    come(&mut rt);
    let writing = only(&rt);
    assert!(writing.draft.text.starts_with("Hey,\nFriday works"), "{:?}", writing.draft.text);
    assert!(writing.draft.enclosure.is_some(), "over what it quotes");
    assert_eq!(focused(writing), Some(Field::Body));
    assert!(rt.state.store.draft_message(&DraftId::new("D-1")).is_some(), "kept at once");
    type_text(&mut rt, " for me.");
    assert!(only(&rt).draft.text.starts_with("Hey,\nFriday works for me."));
}

#[test]
fn a_word_still_being_composed_ahead_is_in_the_reply_once() {
    let (mut rt, _) = waiting(Answer::Reply);
    type_text(&mut rt, "Friday ");
    compose(&mut rt, "にほん");
    come(&mut rt);
    assert!(only(&rt).draft.text.starts_with("Friday にほん"), "{:?}", only(&rt).draft.text);
    type_text(&mut rt, "!");
    assert!(only(&rt).draft.text.starts_with("Friday にほん!"), "{:?}", only(&rt).draft.text);
}

#[test]
fn a_reply_starting_late_leaves_the_keyboard_where_the_person_took_it() {
    let (mut rt, _) = waiting(Answer::Reply);
    rt.update(|_, tx| tx.blur());
    settle(&mut rt);
    come(&mut rt);
    assert_eq!(focused(only(&rt)), None, "they went on elsewhere meanwhile");
}

#[test]
fn who_a_forward_goes_to_can_be_typed_ahead() {
    let (mut rt, _) = waiting(Answer::Forward);
    assert!(rt.find("composer-1-to").is_some());
    type_text(&mut rt, "nok@ore.example, plo");
    come(&mut rt);
    let writing = only(&rt);
    assert_eq!(writing.draft.to, "nok@ore.example, plo");
    assert_eq!(writing.edit(Field::To).pills().count(), 1, "the one finished is a chip");
    assert_eq!(focused(writing), Some(Field::To));
}

#[test]
fn a_list_put_in_a_forward_ahead_of_its_start_keeps_each_address_apart() {
    let (mut rt, _) = waiting(Answer::Forward);
    rt.paste("a@x.com\nb@y.com\n");
    settle(&mut rt);
    let to = rt.find("composer-1-to").expect("To");
    rt.drop_text("c@z.com\nd@z.com", Some(to));
    settle(&mut rt);
    come(&mut rt);
    assert_eq!(only(&rt).draft.to, "a@x.com, b@y.com, c@z.com, d@z.com");
    assert_eq!(only(&rt).edit(Field::To).pills().count(), 4);
}

#[test]
fn a_draft_written_elsewhere_isnt_typed_in_before_its_words_are_there() {
    let mut rt = window();
    let elsewhere = message(&rt.state.store, "lunch-re@example.com");
    rt.update(|host, _| assert!(open(host, Request::Edit(elsewhere))));
    settle(&mut rt);
    assert!(rt.find("composer-1-body").is_none(), "nothing shows where its words will be but that they come");
    type_text(&mut rt, "PS");
    let composer = rt.state.reads[0].0;
    rt.update(|host, _| crate::read(host, composer, drafted("Regards, Ann")));
    settle(&mut rt);
    assert_eq!(only(&rt).draft.text, "Regards, Ann");
    assert_eq!(rt.state.saves, 0, "as it was");
}

#[test]
fn a_draft_written_elsewhere_has_the_keyboard_as_it_starts_unless_the_person_took_it_away() {
    for left in [false, true] {
        let mut rt = window();
        let elsewhere = message(&rt.state.store, "lunch-re@example.com");
        rt.update(|host, _| assert!(open(host, Request::Edit(elsewhere))));
        settle(&mut rt);
        assert_eq!(rt.presented_focus_key(), Some("composer-1-opening"), "it holds the keyboard while it waits");
        if left {
            rt.update(|_, tx| tx.blur());
            settle(&mut rt);
        }
        let composer = rt.state.reads[0].0;
        rt.update(|host, _| crate::read(host, composer, drafted("Regards, Ann")));
        settle(&mut rt);
        assert_eq!(focused(only(&rt)).is_none(), left);
    }
}

#[test]
fn an_answer_nothing_was_typed_in_starts_with_nothing_to_keep() {
    let (mut rt, _) = waiting(Answer::Reply);
    come(&mut rt);
    assert_eq!(rt.state.saves, 0);
}

#[test]
fn what_is_typed_ahead_is_not_lost_as_the_answer_is_left_or_closed() {
    let (mut rt, lunch) = waiting(Answer::Reply);
    type_text(&mut rt, "Friday works");
    rt.update(|host, _| {
        host.reading.clear();
        follow_reader(host);
    });
    settle(&mut rt);
    assert_eq!(rt.state.dock.composers().len(), 1, "it waits with its conversation");
    come(&mut rt);
    rt.update(|host, _| host.reading = host.store.conversation(lunch).to_vec());
    settle(&mut rt);
    assert!(only(&rt).draft.text.starts_with("Friday works"));

    let (mut rt, _) = waiting(Answer::Reply);
    type_text(&mut rt, "Friday works");
    rt.update(|host, _| {
        let id = host.dock.composers()[0].id;
        host.dock.pop_out(id);
    });
    settle(&mut rt);
    click(&mut rt, "composer-1-close");
    assert!(rt.find("composer-1-close-dialog").is_some(), "asked first, as it is kept nowhere yet");
    command(&mut rt, Key::Escape, false, false);
}

/// Lets go of the file at `path` on the answer, wherever it shows.
fn drop_on_it(rt: &mut Runtime<Host>, path: &str) {
    crate::tests::drop_on(rt, "composer-1-inline", &[path]);
}

#[test]
fn files_dropped_on_an_answer_getting_ready_go_in_as_it_starts() {
    let (mut rt, _) = waiting(Answer::Forward);
    drop_on_it(&mut rt, "/tmp/plan.pdf");
    drop_on_it(&mut rt, "/tmp/menu.pdf");
    assert!(rt.state.file_reads.is_empty(), "there is no message to read them for yet");
    assert!(says(&rt, "plan.pdf") && says(&rt, "menu.pdf"), "they show meanwhile");
    click(&mut rt, "composer-1-file-1-remove");
    assert!(!says(&rt, "menu.pdf"), "one can be let go");
    drop_on_it(&mut rt, "/tmp/menu.pdf");
    rt.update(|_, tx| tx.focus("composer-1-file-1-remove", true));
    settle(&mut rt);
    press_space(&mut rt);
    assert_eq!(holding_keys(&mut rt).as_deref(), Some("composer-1-file-0-remove"), "the keys go on to the one left");
    press_space(&mut rt);
    type_text(&mut rt, "nok@ore.example");
    assert!(says(&rt, "nok@ore.example"), "and from the last to who it goes to");
    drop_on_it(&mut rt, "/tmp/plan.pdf");

    come(&mut rt);
    let [(batch, paths)] = rt.state.file_reads.as_slice() else { panic!("one batch read") };
    let batch = *batch;
    assert_eq!(paths, &[PathBuf::from("/tmp/plan.pdf")]);
    rt.update(|host, tx| attach(host, batch, 0, Ok(file("plan.pdf", "application/pdf")), tx.clock()));
    settle(&mut rt);
    assert_eq!(only(&rt).draft.files.len(), 1);
}

#[test]
fn a_picture_pasted_ahead_is_in_the_reply_after_what_was_typed() {
    let (mut rt, _) = waiting(Answer::Reply);
    type_text(&mut rt, "Here it is: ");
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend([1u32.to_be_bytes(), 1u32.to_be_bytes()].concat());
    rt.paste_content(ClipboardContent::new("").with_image(ClipboardImage::from_png(png).unwrap()));
    settle(&mut rt);
    assert!(says(&rt, "image.png"), "it shows as waiting");
    come(&mut rt);
    let draft = &only(&rt).draft;
    assert!(draft.text.starts_with("Here it is: [image: image.png]"), "{:?}", draft.text);
    assert_eq!(draft.pictures.len(), 1);
}

#[test]
fn an_answer_getting_ready_that_holds_a_file_stays_as_the_reader_goes_on() {
    let (mut rt, _) = waiting(Answer::Reply);
    drop_on_it(&mut rt, "/tmp/plan.pdf");
    rt.update(|host, _| {
        host.reading = Vec::new();
        follow_reader(host);
    });
    settle(&mut rt);
    assert_eq!(rt.state.dock.composers().len(), 1, "what the person gave it isn’t lost");
}
