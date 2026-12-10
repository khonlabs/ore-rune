use ore_core::{Scope, fixture};

use super::*;

fn pick(title: &str) -> Pick {
    Pick { source: Source::Search(title.to_owned()), title: title.to_owned(), detail: String::new() }
}

fn typed(at: usize, picks: &[&str]) -> Event {
    Event::Typed(Some(Mention { at, bare: false, picks: picks.iter().map(|title| pick(title)).collect() }))
}

#[test]
fn an_at_sign_that_starts_a_word_begins_a_mention_up_to_the_caret() {
    assert_eq!(mention("@", 1), Some((0, "")));
    assert_eq!(mention("ask @plo", 8), Some((4, "plo")));
    assert_eq!(mention("ask @plo about it", 8), Some((4, "plo")), "what follows the caret is no part of it");
    assert_eq!(mention("@design review", 14), Some((0, "design review")), "a few words, as a search is");
    assert_eq!(mention("สรุป @พลอย", "สรุป @พลอย".len()), Some(("สรุป ".len(), "พลอย")));
    assert_eq!(mention("@ploy@ore.example", 17), Some((0, "ploy@ore.example")), "an address after it");
}

#[test]
fn an_at_sign_inside_a_word_or_left_behind_is_the_questions_own() {
    assert_eq!(mention("write to bob@ore.example", 24), None);
    assert_eq!(mention("meet @ noon", 11), None, "a space after it");
    assert_eq!(mention("@nok\nand then", 13), None, "a mention ends with its line");
    assert_eq!(mention("no mention here", 15), None);
    let long = format!("@{}", "a".repeat(LONGEST + 1));
    assert_eq!(mention(&long, long.len()), None);
    assert_eq!(mention("@nok", 9), None, "a caret past the text");
}

#[test]
fn a_mention_offers_what_it_finds_and_return_adds_the_one_highlighted() {
    let mut adding = Adding::Idle;
    assert_eq!(step(&mut adding, typed(4, &["one", "two", "three"])), None);
    assert!(matches!(&adding, Adding::Offering { at: 4, picks, active: 0 } if picks.len() == 3));

    step(&mut adding, Event::Move { forward: false });
    assert!(matches!(adding, Adding::Offering { active: 2, .. }), "past the first, round to the last");
    step(&mut adding, Event::Move { forward: true });
    step(&mut adding, Event::Move { forward: true });
    assert!(matches!(adding, Adding::Offering { active: 1, .. }));
    step(&mut adding, Event::Highlight(7));
    assert!(matches!(adding, Adding::Offering { active: 1, .. }), "no such row");

    assert_eq!(step(&mut adding, Event::Choose(None)), Some((4, Source::Search("two".to_owned()))));
    assert_eq!(adding, Adding::Idle);
    assert_eq!(step(&mut adding, Event::Choose(None)), None, "nothing is offered now");
}

#[test]
fn a_pressed_row_is_added_whichever_is_highlighted() {
    let mut adding = Adding::Idle;
    step(&mut adding, typed(0, &["one", "two"]));
    assert_eq!(step(&mut adding, Event::Choose(Some(1))), Some((0, Source::Search("two".to_owned()))));
}

#[test]
fn a_mention_that_finds_nothing_offers_nothing_but_a_bare_one_says_what_to_type() {
    let mut adding = Adding::Idle;
    step(&mut adding, typed(0, &[]));
    assert_eq!(adding, Adding::Idle);

    step(&mut adding, Event::Typed(Some(Mention { at: 0, bare: true, picks: Vec::new() })));
    assert_eq!(adding, Adding::Offering { at: 0, picks: Vec::new(), active: 0 });
    step(&mut adding, Event::Move { forward: true });
    assert_eq!(step(&mut adding, Event::Choose(None)), None, "there is nothing to add yet");
    assert!(matches!(adding, Adding::Offering { .. }));

    step(&mut adding, Event::Typed(None));
    assert_eq!(adding, Adding::Idle, "the mention is gone from the field");
}

#[test]
fn a_list_sent_away_stays_away_for_its_mention() {
    let mut adding = Adding::Idle;
    step(&mut adding, typed(3, &["one"]));
    step(&mut adding, Event::Dismiss);
    assert_eq!(adding, Adding::Dismissed { at: 3 });
    step(&mut adding, typed(3, &["one", "two"]));
    assert_eq!(adding, Adding::Dismissed { at: 3 }, "as the same mention is typed on");

    step(&mut adding, typed(9, &["one"]));
    assert!(matches!(adding, Adding::Offering { at: 9, .. }), "another mention offers again");
    step(&mut adding, Event::Dismiss);
    step(&mut adding, Event::Typed(None));
    assert_eq!(adding, Adding::Idle);
}

#[test]
fn the_people_of_a_conversation_are_those_the_person_exchanges_it_with() {
    let store = fixture::demo();
    let open = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    let conversation = store.conversation(open);
    assert!(conversation.len() > 1);
    let people = people_of(&store, Some(&Source::Conversation(open)));
    assert!(!people.is_empty());
    for person in &people {
        assert!(!store.accounts().iter().any(|account| account.owns(&person.email)), "never the person: {person}");
        let met = conversation.iter().filter_map(|&id| store.message(id)).any(|message| {
            std::iter::once(&message.from).chain(&message.to).chain(&message.cc).any(|a| a.is(&person.email))
        });
        assert!(met, "{person} is on the conversation");
    }
    let emails: Vec<String> = people.iter().map(|person| person.email.to_lowercase()).collect();
    let mut once = emails.clone();
    once.dedup();
    assert_eq!(emails, once, "each once");

    assert!(people_of(&store, None).is_empty());
    assert!(people_of(&store, Some(&Source::Search("design".to_owned()))).is_empty());
}

#[test]
fn a_mention_offers_the_files_of_the_mail_the_chat_reads_and_finds_them_by_name() {
    use ore_ai::Offer;
    use ore_ai::files::offered;
    use ore_core::Selection;
    use rune::Key;

    use crate::tests::{click, press, type_text, window};

    let store = fixture::demo();
    let all = store.messages_in(Scope::AllMail).to_vec();
    let file = offered(&store, all).into_iter().find(|file| file.name == "sync-notes.pdf").unwrap();
    let mut rt = window(Selection::One(file.message), Offer::Ready);
    click(&mut rt, "assistant-button");

    type_text(&mut rt, "@");
    let Adding::Offering { picks, .. } = &rt.state.panel.shown_chat().unwrap().adding else {
        panic!("the mail's people and its files are offered before anything is typed");
    };
    let offered = picks.iter().find(|pick| pick.source == file.source()).expect("the conversation's file");
    assert_eq!(offered.title, "sync-notes.pdf");
    assert!(offered.detail.starts_with("PDF · "), "{}", offered.detail);

    type_text(&mut rt, "NOTES.p");
    let Adding::Offering { picks, .. } = &rt.state.panel.shown_chat().unwrap().adding else {
        panic!("a part of its name finds it, whatever its case");
    };
    let at = picks.iter().position(|pick| pick.source == file.source()).expect("the file");
    for _ in 0..at {
        press(&mut rt, Key::Down);
    }
    press(&mut rt, Key::Enter);
    let chat = rt.state.panel.shown_chat().unwrap();
    assert_eq!(chat.reading(&rt.state.store).files, vec![file.clone()]);
    assert_eq!(chat.field.text, "", "the mention is a chip now");

    // What the chat reads already is offered no more.
    type_text(&mut rt, "@sync-notes");
    let picks = match &rt.state.panel.shown_chat().unwrap().adding {
        Adding::Offering { picks, .. } => picks.clone(),
        _ => Vec::new(),
    };
    assert!(!picks.iter().any(|pick| pick.source == file.source()));
}
