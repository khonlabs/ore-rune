use super::*;

/// `messages` on their way and `files` being saved.
fn unfinished(messages: usize, files: usize) -> Unfinished {
    let names = |count: usize| (0..count).map(|n| n.to_string()).collect();
    Unfinished { sending: names(messages), saving: names(files) }
}

#[test]
fn the_window_says_what_ore_does_first_and_what_quitting_now_loses() {
    let said = |messages, files| {
        let unfinished = unfinished(messages, files);
        (title(&unfinished), lost_by_quitting(&unfinished))
    };
    let (title, lost) = said(1, 0);
    assert_eq!(title, "Sending your message before quitting…");
    assert_eq!(lost, "If you quit now, your message may not be sent, and waits in the Outbox.");
    let (title, lost) = said(0, 1);
    assert_eq!(title, "Saving your file before quitting…");
    assert_eq!(lost, "If you quit now, your file isn’t saved.");
    assert_eq!(said(2, 0).0, "Sending 2 messages before quitting…");
    assert_eq!(said(0, 3).0, "Saving 3 files before quitting…");
    let (title, lost) = said(2, 1);
    assert_eq!(title, "Finishing up before quitting…");
    assert_eq!(
        lost,
        "If you quit now, your messages may not be sent, and wait in the Outbox, and your file isn’t saved."
    );
}
