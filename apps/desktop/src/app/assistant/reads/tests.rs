use ore_ai::{Numbers, Question, Source, Turn};
use ore_core::{Scope, fixture};

use super::*;

/// A question about `messages`, each a source of its own.
fn about(store: &MailStore, messages: &[MessageId]) -> Asked {
    let sources: Vec<Source> = messages
        .iter()
        .map(|&message| Source::Messages { title: "Chosen".to_owned(), messages: vec![message] })
        .collect();
    let reading = ore_ai::read(store, &sources, &mut Numbers::default(), format::now(), &format::zone());
    Asked { reading, question: Question { said: vec![Turn::person("What is new?")], ..Question::default() } }
}

#[test]
fn a_question_about_no_mail_is_ready_at_once() {
    let store = fixture::demo();
    let mut reads = Reads::default();
    reads.add(AskId(1), about(&store, &[]));
    assert!(reads.wanted().is_empty());
    let ready = reads.ready(&store);
    let [Ready::Chat { ask, task, left_out }] = ready.as_slice() else { panic!("a question of the chat's: {ready:?}") };
    assert_eq!((*ask, *left_out), (AskId(1), 0));
    assert!(matches!(task, Task::Chat(question) if question.mail.is_empty()));
    assert!(reads.is_empty());
}

#[test]
fn bodies_are_wanted_a_few_at_a_time_the_first_question_first() {
    let store = fixture::demo();
    let inbox = store.messages_in(Scope::AllMail);
    assert!(inbox.len() > AT_ONCE + 2, "the demo has mail enough");
    let mut reads = Reads::default();
    reads.add(AskId(1), about(&store, &inbox[..AT_ONCE + 2]));
    // A message two questions read is wanted once.
    reads.add(AskId(2), about(&store, &inbox[..1]));
    let wanted = reads.wanted();
    assert_eq!(wanted.len(), AT_ONCE);
    assert_eq!(wanted, inbox[..AT_ONCE]);
    assert!(reads.ready(&store).is_empty(), "none goes before its mail is read");

    reads.drop(AskId(1));
    assert_eq!(reads.wanted(), inbox[..1], "a question let go of wants nothing");
    reads.drop(AskId(2));
    assert!(reads.is_empty());
}

#[test]
fn a_style_waits_for_the_sent_mail_it_is_learned_from() {
    let store = fixture::demo();
    let sent = store.messages_in(Scope::AllSent).to_vec();
    assert!(sent.len() >= style::FEWEST_SAMPLES, "the demo sent mail enough");
    let mut reads = Reads::default();
    reads.add_style(AskId(1), sent.clone());
    assert_eq!(reads.wanted(), sent[..sent.len().min(AT_ONCE)]);
    assert!(reads.ready(&store).is_empty(), "nothing is learned before its mail is read");

    // Bodies that can't be had give their previews.
    for read in &mut reads.waiting {
        read.said = sent.iter().map(|&message| (message, String::new())).collect();
    }
    let ready = reads.ready(&store);
    let [Ready::Style { ask, samples: Some(samples) }] = ready.as_slice() else {
        panic!("a style to learn: {ready:?}")
    };
    assert_eq!(*ask, AskId(1));
    let first = &store.message(sent[0]).unwrap().preview;
    assert!(samples.starts_with(first.trim()), "{samples}");
}

#[test]
fn too_little_sent_mail_is_nothing_to_learn_a_style_from() {
    let store = fixture::demo();
    let sent = store.messages_in(Scope::AllSent)[..style::FEWEST_SAMPLES - 1].to_vec();
    let mut reads = Reads::default();
    reads.add_style(AskId(1), sent.clone());
    for read in &mut reads.waiting {
        read.said = sent.iter().map(|&message| (message, "Thanks!".to_owned())).collect();
    }
    assert_eq!(reads.ready(&store), [Ready::Style { ask: AskId(1), samples: None }]);
    // And with none at all, at once.
    reads.add_style(AskId(2), Vec::new());
    assert_eq!(reads.ready(&store), [Ready::Style { ask: AskId(2), samples: None }]);
}

/// A question about the conversation the demo's `sync-notes.pdf` came with, and about the file.
fn about_a_file(store: &MailStore) -> (Asked, ore_ai::GivenFile) {
    let all = store.messages_in(Scope::AllMail).to_vec();
    let file = ore_ai::files::offered(store, all).into_iter().find(|file| file.name == "sync-notes.pdf").unwrap();
    let sources = [Source::Conversation(file.message), file.source()];
    let reading = ore_ai::read(store, &sources, &mut Numbers::default(), format::now(), &format::zone());
    let question = Question { said: vec![Turn::person("What was agreed?")], ..Question::default() };
    (Asked { reading, question }, file)
}

/// Writes down that every message `reads` waits for says nothing: their previews stand in.
fn read_all(reads: &mut Reads) {
    for read in &mut reads.waiting {
        read.said = read.about.messages().map(|message| (message, String::new())).collect();
    }
}

#[test]
fn a_questions_files_are_read_once_its_mail_is_and_go_with_it() {
    let store = fixture::demo();
    let (asked, file) = about_a_file(&store);
    let mut reads = Reads::default();
    reads.add(AskId(1), asked);
    assert!(reads.wanted().contains(&file.message), "the message the file came with is read first");
    assert!(reads.files_wanted().is_empty(), "the disk holds a message's files once it holds its words");

    read_all(&mut reads);
    assert_eq!(reads.files_wanted(), [(AskId(1), vec![FileRef::new(file.message, &file.part)])]);
    assert!(reads.files_wanted().is_empty(), "asked for once");
    assert!(reads.ready(&store).is_empty(), "the question waits for its files");

    let left_out = reads.files_read(AskId(1), vec![Some(b"%PDF-1.7 notes".as_slice().into())]);
    assert!(left_out.is_empty());
    let ready = reads.ready(&store);
    let [Ready::Chat { task: Task::Chat(question), .. }] = ready.as_slice() else { panic!("the question: {ready:?}") };
    let [read] = question.files.as_slice() else { panic!("the file read: {:?}", question.files) };
    assert_eq!((read.name.as_str(), &*read.data), ("sync-notes.pdf", b"%PDF-1.7 notes".as_slice()));
    assert!(question.mail.contains("Attached: sync-notes.pdf"), "the mail names it too");
    assert!(reads.is_empty());
}

#[test]
fn a_file_the_disk_doesnt_hold_or_that_isnt_what_it_was_sent_as_is_left_out_by_name() {
    let store = fixture::demo();
    for data in [None, Some(Arc::from(b"<html>Pay here</html>".as_slice()))] {
        let (asked, _) = about_a_file(&store);
        let mut reads = Reads::default();
        reads.add(AskId(1), asked);
        read_all(&mut reads);
        reads.files_wanted();
        assert_eq!(reads.files_read(AskId(1), vec![data]), ["sync-notes.pdf"]);
        let ready = reads.ready(&store);
        let [Ready::Chat { task: Task::Chat(question), .. }] = ready.as_slice() else { panic!("{ready:?}") };
        assert!(question.files.is_empty(), "the question goes without it");
    }
}

#[test]
fn files_read_for_a_question_let_go_of_are_nobodys() {
    let store = fixture::demo();
    let (asked, _) = about_a_file(&store);
    let mut reads = Reads::default();
    reads.add(AskId(1), asked);
    read_all(&mut reads);
    reads.files_wanted();
    reads.drop(AskId(1));
    assert!(reads.files_read(AskId(1), vec![None]).is_empty());
    assert!(reads.is_empty());
}
