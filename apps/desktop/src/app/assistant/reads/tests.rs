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
    let [ready] = reads.ready(&store).try_into().unwrap();
    assert_eq!(ready.ask, AskId(1));
    assert_eq!(ready.left_out, 0);
    assert!(matches!(&ready.task, Task::Chat(question) if question.mail.is_empty()));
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
