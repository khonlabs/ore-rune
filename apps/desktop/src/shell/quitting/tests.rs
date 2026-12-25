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
    let unsaved = Unfinished { is_unsaved: true, ..Unfinished::default() };
    let nothing_sent = asked(&unsaved);
    assert_eq!(nothing_sent.title, "Quit without saving?");
    assert_eq!(
        nothing_sent.body,
        "Ore can’t save anything on this computer right now. What you changed last is lost if you quit."
    );
    let waiting = vec![Waiting { subject: "Contract".to_owned(), until: Until::Tried }];
    assert_eq!(
        asked(&Unfinished { waiting, ..unsaved }).body,
        "Ore can’t save anything on this computer right now. “Contract” isn’t sent if you quit, and may be lost, with \
         what you changed last."
    );
}
