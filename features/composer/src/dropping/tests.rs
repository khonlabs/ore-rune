use std::path::PathBuf;

use ore_core::Answer;
use rune::Runtime;

use super::{Event, Held, step};
use crate::dock::ComposerId;
use crate::files::Place;
use crate::tests::{Host, message, read_original, rect, says, settle, window, writing_new};
use crate::{Request, Unattached, attach, open};

fn after(events: &[Event]) -> Held {
    let mut held = Held::default();
    for &event in events {
        step(&mut held, event);
    }
    held
}

#[test]
fn where_files_would_go_follows_what_they_are_over_in_whichever_order_it_is_heard() {
    use Event::{Entered, Left, OffMessage, OverMessage};
    let pictures = OverMessage { pictures: true };
    let files = OverMessage { pictures: false };
    assert_eq!(after(&[Entered]), Held::Over(Place::Files));
    assert_eq!(after(&[Entered, pictures]), Held::Over(Place::Text));
    assert_eq!(after(&[pictures, Entered]), Held::Over(Place::Text));
    assert_eq!(after(&[Entered, files]), Held::Over(Place::Files));
    assert_eq!(after(&[Entered, pictures, OffMessage]), Held::Over(Place::Files), "over its margins again");
    assert_eq!(after(&[Entered, pictures, OffMessage, Left]), Held::Elsewhere);
    assert_eq!(after(&[Entered, pictures, Left, OffMessage]), Held::Elsewhere);
}

/// Files at `paths` are held over element `key`.
fn hold(rt: &mut Runtime<Host>, key: &str, paths: &[&str]) {
    let at = rt.find(key);
    assert!(at.is_some(), "no {key}");
    rt.drag_files(paths.iter().map(PathBuf::from).collect(), at);
    settle(rt);
}

#[test]
fn files_held_over_a_composer_are_told_what_letting_go_does() {
    let mut rt = writing_new();
    hold(&mut rt, "composer-1-subject", &["/tmp/cat.png"]);
    assert!(says(&rt, "Drop to Attach"), "anywhere on it they attach");
    hold(&mut rt, "composer-1-body", &["/tmp/cat.png"]);
    assert!(says(&rt, "Drop to Insert") && !says(&rt, "Drop to Attach"), "pictures on the message are set in it");
    rt.drag_files(vec![PathBuf::from("/tmp/cat.png")], Some((5.0, 5.0)));
    settle(&mut rt);
    assert!(!says(&rt, "Drop to Insert") && !says(&rt, "Drop to Attach"), "gone with them");

    let mut rt = writing_new();
    hold(&mut rt, "composer-1-body", &["/tmp/cat.png", "/tmp/plan.pdf"]);
    assert!(says(&rt, "Drop to Attach"), "other files are attached there as well");
}

/// An answer under its conversation, and a new message in the corner, in front of it.
fn an_answer_behind_a_new_message() -> (Runtime<Host>, ComposerId) {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| host.reading = host.store.conversation(lunch).to_vec());
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Reply))));
    settle(&mut rt);
    let answer = rt.state.reads[0].0;
    rt.update(|host, _| read_original(host, answer, "Lunch?".to_owned()));
    settle(&mut rt);
    rt.update(|host, _| assert!(open(host, Request::New(Box::default()))));
    settle(&mut rt);
    (rt, answer)
}

#[test]
fn a_file_let_go_on_an_answers_message_brings_it_forward_where_what_went_wrong_shows() {
    let (mut rt, answer) = an_answer_behind_a_new_message();
    assert_ne!(rt.state.dock.front(), Some(answer));
    let [x, y, _, _] = rect(&rt, "composer-1-body");
    rt.drop_files(vec![PathBuf::from("/tmp/Photos")], Some((x + 10.0, y + 5.0)));
    settle(&mut rt);
    assert_eq!(rt.state.dock.front(), Some(answer));
    let (batch, _) = rt.state.file_reads[0];
    rt.update(|host, tx| attach(host, batch, 0, Err(Unattached::Folder("Photos".into())), tx.clock()));
    settle(&mut rt);
    assert!(says(&rt, "Couldn’t Attach"));
}
