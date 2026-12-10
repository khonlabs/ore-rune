use ore_ai::Offer;
use ore_ai::files::offered;
use ore_core::{MessageId, Scope, Selection, fixture};
use rune::Runtime;

use super::*;
use crate::tests::{Host, answer, click, says, shows, window};
use crate::{add_file, add_source, reads_file};

/// The panel open on the conversation that came with `name`, a file of the demo's.
fn chatting_about(name: &str) -> (Runtime<Host>, GivenFile) {
    let store = fixture::demo();
    let all = store.messages_in(Scope::AllMail).to_vec();
    let file = offered(&store, all).into_iter().find(|file| file.name == name).expect("the demo carries the file");
    let mut rt = window(Selection::One(file.message), Offer::Ready);
    click(&mut rt, "assistant-button");
    (rt, file)
}

/// Where the chat that shows suggests adding `source`, among what it suggests.
fn suggests(rt: &Runtime<Host>, source: &Source) -> Option<usize> {
    let chat = rt.state.panel.shown_chat().expect("a chat shows");
    chat.suggested(&rt.state.store).iter().position(|suggested| suggested == source)
}

#[test]
fn a_file_of_the_conversation_is_added_with_one_press_and_goes_with_what_is_asked() {
    let (mut rt, file) = chatting_about("sync-notes.pdf");
    let at = suggests(&rt, &file.source()).expect("the conversation's file is suggested");
    assert!(says(&rt, "sync-notes.pdf"), "by its name");

    click(&mut rt, &format!("assistant-suggest-{at}"));
    assert_eq!(suggests(&rt, &file.source()), None, "suggested no more");
    assert!(shows(&rt, "assistant-source-1"), "a chip of its own, after the conversation's");
    assert!(says(&rt, &ore_ui::format::file_size(file.size)), "which says how large it is");

    click(&mut rt, "assistant-starter-summarize");
    let asked = rt.state.asked.last().unwrap().clone();
    assert_eq!(asked.reading.files, vec![file.clone()]);
    assert_eq!(asked.reading.groups.len(), 1, "a file is no mail");
    answer(&mut rt, "Notes from the sync.");

    click(&mut rt, "assistant-source-1-remove");
    assert!(!shows(&rt, "assistant-source-1"));
    assert!(suggests(&rt, &file.source()).is_some(), "and it is suggested again");
    assert!(rt.state.panel.shown_chat().unwrap().reading(&rt.state.store).files.is_empty());
}

#[test]
fn a_file_is_added_from_its_own_menu_with_the_panel_closed() {
    let store = fixture::demo();
    let all = store.messages_in(Scope::AllMail).to_vec();
    let file = offered(&store, all).into_iter().next().expect("the demo carries files");
    let mut rt = window(Selection::One(file.message), Offer::Ready);
    assert!(reads_file(&rt.state, file.message, &file.part));
    rt.update(|host, _| add_file(host, file.message, &file.part));
    rt.frame(0.0);
    assert!(rt.state.panel.is_open(), "the panel opens on the conversation");
    assert_eq!(rt.state.panel.shown_chat().unwrap().reading(&rt.state.store).files, vec![file.clone()]);

    // Asked again, the chat reads it once.
    rt.update(|host, _| add_file(host, file.message, &file.part));
    assert_eq!(rt.state.panel.shown_chat().unwrap().sources().len(), 2);
}

#[test]
fn a_file_no_model_is_given_is_not_offered_nor_is_any_while_the_assistant_isnt_ready() {
    let store = fixture::demo();
    let all = store.messages_in(Scope::AllMail).to_vec();
    let file = offered(&store, all).into_iter().next().expect("the demo carries files");
    let mut unready = window(Selection::One(file.message), Offer::Unready);
    assert!(!reads_file(&unready.state, file.message, &file.part));
    unready.update(|host, _| add_file(host, file.message, &file.part));
    assert!(!unready.state.panel.is_open());

    let ready = window(Selection::One(file.message), Offer::Ready);
    assert!(!reads_file(&ready.state, file.message, "no-such-part"));
    assert!(!reads_file(&ready.state, MessageId(u64::MAX), &file.part));
}

#[test]
fn a_file_gone_from_the_mail_says_it_is_not_read() {
    let (mut rt, file) = chatting_about("sync-notes.pdf");
    rt.update(|host, _| add_source(host, Source::File { message: MessageId(u64::MAX), part: "2".to_owned() }));
    rt.update(|host, _| add_source(host, file.source()));
    rt.frame(0.0);
    assert!(says(&rt, "not read"), "the one that is gone");
    assert!(says(&rt, "sync-notes.pdf"), "beside the one that is read");

    click(&mut rt, "assistant-starter-summarize");
    assert_eq!(rt.state.asked.last().unwrap().reading.files, vec![file], "a question goes without it");
}

#[test]
fn a_long_file_name_keeps_its_start_and_its_end() {
    assert_eq!(shortened("notes.pdf"), "notes.pdf");
    let long = shortened("Statement of work for the autumn migration (final, signed).pdf");
    assert_eq!(long.chars().count(), LONGEST_NAME);
    assert!(long.starts_with("Statement of work") && long.ends_with("gned).pdf"), "{long}");
    assert_eq!(shortened("รายงานการประชุมประจำไตรมาสที่สามของปีงบประมาณ.pdf").chars().count(), LONGEST_NAME);
}
