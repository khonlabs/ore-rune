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
