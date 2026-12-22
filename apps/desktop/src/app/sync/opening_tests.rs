//! Messages opened whose server has more of them than is here, or hasn't given them yet.

use ore_core::{Attachment, Attachments, Body, Header, MailboxRole, RemoteRef, ServerError};
use ore_feature_reader::Reading;
use ore_ui::format;

use super::tests::{named, open, saying, server, synced, trashed};
use crate::testing::{settle, shows};

fn offline() -> ServerError {
    ServerError::Unavailable("No connection.".to_owned())
}

/// A message with a file called `file`, sent as RFC 5322 source.
fn with_file(file: &str) -> Vec<u8> {
    format!(
        "Subject: Hello\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n\
         --b\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nYour quote.\r\n\
         --b\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"{file}\"\r\n\r\n%PDF-\r\n\
         --b--\r\n"
    )
    .into_bytes()
}

#[test]
fn a_message_that_couldnt_download_offline_comes_by_itself_once_its_server_is_reached_again() {
    let server = server();
    server.put_whole(trashed("m3"), saying("Hello from the server."));
    let (mut rt, woken) = synced(&server);
    server.fail_with(Some(offline()));
    open(&mut rt, &woken, MailboxRole::Trash, "m3");
    assert!(shows(&rt, "Couldn’t download this message. No connection."));

    server.fail_with(None);
    rt.update(|app, _| app.reconnect(format::now()));
    settle(&mut rt, &woken);
    assert!(shows(&rt, "Hello from the server."), "with no Try Again to press");
}

#[test]
fn a_message_its_server_refused_isnt_asked_for_again_with_each_pass() {
    let server = server();
    server.put_whole(trashed("m3"), saying("Hello from the server."));
    let (mut rt, woken) = synced(&server);
    server.fail_with(Some(ServerError::Refused("It won’t give that message.".to_owned())));
    open(&mut rt, &woken, MailboxRole::Trash, "m3");
    assert!(shows(&rt, "Couldn’t download this message. It won’t give that message."));

    server.fail_with(None);
    rt.update(|app, _| app.reconnect(format::now()));
    settle(&mut rt, &woken);
    assert!(shows(&rt, "Couldn’t download this message."), "what it said it said for good");
}

/// Its text is as it was kept, so only what it carries changes on screen.
#[test]
fn a_file_an_earlier_ore_didnt_find_shows_as_soon_as_the_message_is_read_again() {
    let server = server();
    server.put_whole(trashed("m3"), with_file("quote.pdf"));
    let (mut rt, woken) = synced(&server);
    let m3 = named(&rt.state, "m3").unwrap();
    rt.update(|app, _| app.store.set_body(m3, Body::text("Your quote.")).unwrap());
    settle(&mut rt, &woken);

    open(&mut rt, &woken, MailboxRole::Trash, "m3");
    assert!(shows(&rt, "Your quote."));
    assert!(shows(&rt, "quote.pdf"));
}

#[test]
fn only_the_message_still_shown_is_read_again_however_many_were_passed_on_the_way_to_it() {
    let server = server();
    for remote in ["m3", "m4", "m5"] {
        server.put_whole(trashed(remote), saying("Hello from the server."));
    }
    let (mut rt, woken) = synced(&server);
    for remote in ["m3", "m4", "m5"] {
        let message = named(&rt.state, remote).unwrap();
        rt.update(|app, _| app.store.set_body(message, Body::text("Hello, as it was kept.")).unwrap());
    }
    settle(&mut rt, &woken);
    let before = server.calls();

    let hold = server.hold(RemoteRef::new("m3"));
    for remote in ["m3", "m4", "m5"] {
        let message = named(&rt.state, remote).unwrap();
        rt.update(|app, _| app.open_message(message));
        while !matches!(rt.state.bodies.reading(message), Reading::Read(_)) {
            rt.frame(1.0 / 60.0);
        }
    }
    drop(hold);
    settle(&mut rt, &woken);
    assert!(shows(&rt, "Hello from the server."), "the one shown");
    assert_eq!(server.calls(), before + 2, "it, and the one on its way as it was opened");
}

#[test]
fn a_note_opened_while_a_long_message_downloads_shows_without_waiting_for_it() {
    let server = server();
    let long = Header { size: Some(90 << 20), attachments: photo(), ..trashed("m3") };
    server.put_whole(long, saying("All the photos."));
    server.put_whole(trashed("m4"), saying("Lunch at noon?"));
    let (mut rt, woken) = synced(&server);

    let hold = server.hold(RemoteRef::new("m3"));
    let [m3, m4] = ["m3", "m4"].map(|remote| named(&rt.state, remote).unwrap());
    rt.update(|app, _| app.open_message(m3));
    rt.frame(1.0 / 60.0);
    rt.update(|app, _| app.open_message(m4));
    while !shows(&rt, "Lunch at noon?") {
        woken.recv_timeout(std::time::Duration::from_secs(10)).expect("the note comes");
        rt.frame(1.0 / 60.0);
    }
    drop(hold);
    settle(&mut rt, &woken);
}

/// A photo, as a server lists it.
fn photo() -> Attachments {
    Attachments::Listed(vec![Attachment {
        part: "2".to_owned(),
        name: "Beach.jpg".to_owned(),
        sent_as: None,
        mime_type: "image/jpeg".to_owned(),
        size: 60 << 20,
        content_id: None,
        inline: false,
    }])
}
