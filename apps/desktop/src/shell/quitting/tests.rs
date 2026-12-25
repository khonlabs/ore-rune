use super::*;
use crate::app::Waiting;

fn named(count: usize) -> Vec<String> {
    (0..count).map(|n| n.to_string()).collect()
}

/// `messages` on their way, `copies` going to Sent and `files` being saved.
fn unfinished(messages: usize, copies: usize, files: usize) -> Unfinished {
    Unfinished { sending: named(messages), filing: named(copies), saving: named(files), ..Unfinished::default() }
}

#[test]
fn the_window_says_what_ore_does_first_and_what_quitting_now_cuts_short() {
    let said = |messages, copies, files| {
        let unfinished = unfinished(messages, copies, files);
        (title(&unfinished), cut_short(&unfinished))
    };
    let (title, becomes) = said(1, 0, 0);
    assert_eq!(title, "Sending your message before quitting…");
    assert_eq!(becomes, "If you quit now, your message may not be sent, and waits in the Outbox.");
    let (title, becomes) = said(0, 1, 0);
    assert_eq!(title, "Copying your message to Sent before quitting…", "it went");
    assert_eq!(becomes, "If you quit now, the message you sent is copied to Sent when you open Ore again.");
    let (title, becomes) = said(0, 0, 1);
    assert_eq!(title, "Saving your file before quitting…");
    assert_eq!(becomes, "If you quit now, your file isn’t saved.");
    assert_eq!(said(2, 0, 0).0, "Sending 2 messages before quitting…");
    assert_eq!(said(0, 2, 0).0, "Copying 2 messages to Sent before quitting…");
    assert_eq!(said(0, 0, 3).0, "Saving 3 files before quitting…");
    let (title, becomes) = said(2, 0, 1);
    assert_eq!(title, "Finishing up before quitting…");
    assert_eq!(
        becomes,
        "If you quit now, your messages may not be sent, and wait in the Outbox, and your file isn’t saved."
    );
}

/// What is asked over messages left in the Outbox, each by its subject and what it waits for.
fn asked_over(sending: &[&str], left: &[(&str, Until)]) -> Asks {
    let waiting = left.iter().map(|(subject, until)| Waiting { subject: (*subject).to_owned(), until: *until });
    let sending = sending.iter().map(|subject| (*subject).to_owned()).collect();
    asked(&Unfinished { sending, waiting: waiting.collect(), ..Unfinished::default() })
}

#[test]
fn the_window_asks_before_ore_quits_over_messages_that_cant_go_yet() {
    let one = asked_over(&[], &[("Contract", Until::Tried)]);
    assert_eq!(one.title, "Quit with a message in the Outbox?");
    assert_eq!(one.body, "“Contract” hasn’t been sent, and Ore can’t send it until you open Ore again.");
    let two = asked_over(&[], &[("Contract", Until::Tried), ("Lunch", Until::Tried)]);
    assert_eq!(two.title, "Quit with 2 messages in the Outbox?");
    assert_eq!(two.body, "“Contract” and “Lunch” haven’t been sent, and Ore can’t send them until you open Ore again.");
}

#[test]
fn what_is_asked_is_true_of_each_message() {
    let one = |until| asked_over(&[], &[("Contract", until)]).body;
    assert_eq!(one(Until::SignedIn), "“Contract” hasn’t been sent, and waits for you to reconnect its account.");
    let doubted = "“Contract” may not have been sent, and Ore can’t find out until you open Ore again.";
    assert_eq!(one(Until::FoundOut), doubted);

    // Its next try came as the window asks.
    let again = asked_over(&["Contract"], &[]);
    assert_eq!(again.title, "Quit with a message in the Outbox?");
    assert_eq!(again.body, "“Contract” is on its way now, and may not go if you quit.");
    let both = asked_over(&["Contract"], &[("Lunch", Until::Tried)]);
    assert_eq!(both.title, "Quit with 2 messages in the Outbox?");
    assert_eq!(
        both.body,
        "“Contract” is on its way now, and may not go if you quit. “Lunch” hasn’t been sent, and Ore can’t send it \
         until you open Ore again."
    );
}

#[test]
fn the_window_asks_before_ore_quits_with_what_the_disk_doesnt_have() {
    let unsaved = |sending: usize, saving: usize, waiting: &[&str]| {
        let waiting = waiting.iter().map(|left| Waiting { subject: (*left).to_owned(), until: Until::Tried });
        let waiting = waiting.collect();
        let asks = asked(&Unfinished { waiting, keeps: Keeps::Not, ..unfinished(sending, 0, saving) });
        assert_eq!(asks.title, "Quit without saving?");
        asks.body.strip_prefix("Ore can’t save anything on this computer right now. ").unwrap().to_owned()
    };
    assert_eq!(unsaved(0, 0, &[]), "If you quit, what you changed last is lost.");
    assert_eq!(
        unsaved(0, 0, &["Contract"]),
        "If you quit, what you changed last is lost, and “Contract” may be lost without being sent."
    );
    assert_eq!(
        unsaved(1, 1, &["Contract"]),
        "If you quit, what you changed last is lost, and “0” and “Contract” may be lost without being sent, and “0” \
         isn’t saved."
    );
}

#[test]
fn the_window_says_that_ore_waits_for_the_disk() {
    let writing = Unfinished { keeps: Keeps::Asked, ..Unfinished::default() };
    assert_eq!(title(&writing), "Saving your mail before quitting…");
    assert_eq!(cut_short(&writing), "If you quit now, what you changed last may be lost.");
    let sending = Unfinished { keeps: Keeps::Asked, ..unfinished(1, 0, 0) };
    assert_eq!(title(&sending), "Sending your message before quitting…");
    assert_eq!(
        cut_short(&sending),
        "If you quit now, your message may not be sent, and waits in the Outbox, and what you changed last may be lost."
    );
}

#[test]
fn quitting_now_says_of_the_messages_that_wait_too() {
    let waiting = vec![Waiting { subject: "Lunch".to_owned(), until: Until::SignedIn }];
    assert_eq!(
        cut_short(&Unfinished { waiting, ..unfinished(1, 0, 0) }),
        "If you quit now, your message may not be sent, and waits in the Outbox, and “Lunch” stays in the Outbox."
    );
}
