use super::{goes_in_a_command, size_of, write_data};
use crate::reply::Wanted;
use crate::testing::{client, sent};
use crate::{Error, Reply};

fn to(recipients: &[&str]) -> Vec<String> {
    recipients.iter().map(|&recipient| recipient.to_owned()).collect()
}

const MESSAGE: &[u8] = b"Subject: Hi\r\n\r\nHello\r\n.hidden dot\r\n";

#[test]
fn a_message_goes_to_its_envelope() {
    let mut client =
        client(&["SIZE 1000"], "250 OK\r\n250 OK\r\n251 Will forward\r\n354 Go ahead\r\n250 Queued as 12345\r\n");
    client.send("me@example.com", &to(&["a@example.com", "bcc@example.com"]), MESSAGE).unwrap();
    assert_eq!(
        sent(&client),
        "MAIL FROM:<me@example.com> SIZE=35\r\n\
         RCPT TO:<a@example.com>\r\n\
         RCPT TO:<bcc@example.com>\r\n\
         DATA\r\n\
         Subject: Hi\r\n\r\nHello\r\n..hidden dot\r\n.\r\n"
    );
}

/// A server far away is asked about everyone in a round trip or two (PIPELINING, RFC 2920), and for
/// the message once it took them all.
#[test]
fn an_envelope_goes_at_once_to_a_server_that_takes_it_so() {
    let everyone: Vec<String> = (0..120).map(|nth| format!("p{nth}@example.com")).collect();
    let script = |yes: usize| "250 OK\r\n".repeat(yes) + "354 Go\r\n250 OK\r\n";
    let turns = |extensions: &[&str]| {
        let mut client = client(extensions, &script(1 + everyone.len()));
        client.send("me@example.com", &everyone, MESSAGE).unwrap();
        assert_eq!(sent(&client).matches("RCPT TO:").count(), everyone.len());
        client.connection().turns() - 1
    };
    assert_eq!(turns(&[]), 1 + 120 + 2, "a command waits for the reply to the one before");
    assert_eq!(turns(&["PIPELINING"]), 3 + 2);
}

#[test]
fn a_recipient_refused_among_many_asked_about_at_once_stops_the_message_for_everyone() {
    let refused_by = |answers: &str| {
        let mut client = client(&["PIPELINING"], &format!("{answers}250 Reset\r\n"));
        let refused = client.send("me@example.com", &to(&["a@example.com", "b@example.com", "c@example.com"]), MESSAGE);
        assert!(sent(&client).ends_with("RCPT TO:<c@example.com>\r\nRSET\r\n"), "{answers}");
        assert!(matches!(client.expect(Wanted::Done), Err(Error::Closed(_))), "every answer was read");
        refused.unwrap_err()
    };
    let no = "550 5.1.1 No such user\r\n";
    let refused = refused_by(&format!("250 OK\r\n250 OK\r\n{no}{no}"));
    assert!(matches!(refused, Error::RecipientRefused { recipient, .. } if recipient == "b@example.com"));
    let refused = refused_by("250 OK\r\n250 OK\r\n250 OK\r\n452 4.5.3 Too many recipients\r\n");
    assert_eq!(refused, Error::TooManyRecipients { most: 2 });
    let refused = refused_by("553 5.7.1 Not your address\r\n503 Who from?\r\n503 Who from?\r\n503 Who from?\r\n");
    assert!(matches!(refused, Error::Refused(Reply { code: 553, .. })), "what matters is why the sender was refused");
}

/// A server tires of being asked about people it doesn't have, and hangs up: it said no before.
#[test]
fn a_recipient_refused_before_the_server_hangs_up_is_refused() {
    let mut client = client(&["PIPELINING"], "250 OK\r\n550 5.1.1 No such user\r\n421 4.7.0 Too many errors\r\n");
    let refused = client.send("me@example.com", &to(&["a@example.com", "b@example.com", "c@example.com"]), MESSAGE);
    assert!(matches!(refused, Err(Error::RecipientRefused { recipient, .. }) if recipient == "a@example.com"));
}

#[test]
fn a_server_without_size_isnt_told_one() {
    let mut client = client(&[], "250 OK\r\n250 OK\r\n354 Go\r\n250 OK\r\n");
    client.send("me@example.com", &to(&["a@example.com"]), b"x\r\n").unwrap();
    assert!(sent(&client).starts_with("MAIL FROM:<me@example.com>\r\n"));
}

#[test]
fn a_message_too_large_for_the_server_never_goes() {
    let mut client = client(&["SIZE 10"], "");
    let sent_too_large = client.send("me@example.com", &to(&["a@example.com"]), MESSAGE);
    assert_eq!(sent_too_large, Err(Error::TooLarge { size: 35, limit: 10 }));
    assert_eq!(sent(&client), "");
}

#[test]
fn an_envelope_that_would_break_a_command_never_goes() {
    let mut client = client(&[], "");
    for from in ["", "me@example.com> NOTIFY=NEVER", "me@exa\r\nmple.com", "me @example.com"] {
        assert!(matches!(client.send(from, &to(&["a@example.com"]), MESSAGE), Err(Error::Unsendable(_))), "{from:?}");
    }
    assert!(matches!(client.send("me@example.com", &to(&["<a@example.com>"]), MESSAGE), Err(Error::Unsendable(_))));
    assert!(matches!(client.send("me@example.com", &[], MESSAGE), Err(Error::Unsendable(_))));
    assert_eq!(sent(&client), "");
}

#[test]
fn addresses_outside_ascii_need_a_server_that_takes_them() {
    let mut client = crate::testing::client(&[], "");
    assert!(matches!(client.send("me@example.com", &to(&["ploy@ตัวอย่าง.th"]), MESSAGE), Err(Error::Unsendable(_))));
    let mut client = crate::testing::client(&["SMTPUTF8"], "250 OK\r\n250 OK\r\n354 Go\r\n250 OK\r\n");
    client.send("me@example.com", &to(&["ploy@ตัวอย่าง.th"]), MESSAGE).unwrap();
    assert!(sent(&client).starts_with("MAIL FROM:<me@example.com> SMTPUTF8\r\nRCPT TO:<ploy@ตัวอย่าง.th>\r\n"));
}

/// A message attached to this one in letters of its own is never encoded, so the message is more
/// than 7-bit text: the server is told, or it never goes (RFC 6152 §3).
#[test]
fn a_message_beyond_seven_bits_goes_only_where_it_is_taken() {
    let message = "Subject: Hi\r\n\r\nสวัสดี\r\n".as_bytes();
    let mut client = crate::testing::client(&["SIZE", "8bitmime"], "250 OK\r\n250 OK\r\n354 Go\r\n250 OK\r\n");
    client.send("me@example.com", &to(&["a@example.com"]), message).unwrap();
    assert_eq!(sent(&client).lines().next(), Some("MAIL FROM:<me@example.com> SIZE=35 BODY=8BITMIME"));
    assert!(sent(&client).contains("\r\n\r\nสวัสดี\r\n.\r\n"), "as it is");

    let mut client = crate::testing::client(&["SIZE"], "");
    assert!(!client.takes_eight_bit());
    assert!(matches!(client.send("me@example.com", &to(&["a@example.com"]), message), Err(Error::Unsendable(_))));
    assert_eq!(sent(&client), "");
}

#[test]
fn more_recipients_than_the_server_takes_stop_the_message_for_everyone() {
    let mut client = client(&[], "250 OK\r\n250 OK\r\n250 OK\r\n452 4.5.3 Too many recipients\r\n250 Reset\r\n");
    let everyone = to(&["a@example.com", "b@example.com", "c@example.com", "d@example.com"]);
    let refused = client.send("me@example.com", &everyone, MESSAGE);
    assert_eq!(refused, Err(Error::TooManyRecipients { most: 2 }));
    assert!(sent(&client).ends_with("RCPT TO:<c@example.com>\r\nRSET\r\n"), "none of them got it");
}

#[test]
fn a_server_that_says_so_in_words_alone_has_too_many_recipients_too() {
    // RFC 821 gave this answer the code 552; RFC 5321 §4.5.3.1.10 gives it 452. Neither needs an
    // enhanced code.
    for answer in ["452 Too many recipients", "552 too many recipients (max 1)", "452 Error: Too Many Recipients"] {
        let mut client = client(&[], &format!("250 OK\r\n250 OK\r\n{answer}\r\n250 Reset\r\n"));
        let refused = client.send("me@example.com", &to(&["a@example.com", "b@example.com"]), MESSAGE);
        assert_eq!(refused, Err(Error::TooManyRecipients { most: 1 }), "{answer}");
    }
    // A mailbox or a disk that is full now may not be later.
    for answer in
        ["452 4.2.2 Mailbox full", "452 4.3.1 Insufficient system storage", "450 4.7.1 Too many recipients today"]
    {
        let mut client = client(&[], &format!("250 OK\r\n250 OK\r\n{answer}\r\n250 Reset\r\n"));
        let refused = client.send("me@example.com", &to(&["a@example.com", "b@example.com"]), MESSAGE);
        assert!(matches!(refused, Err(Error::RecipientRefused { reply, .. }) if reply.is_transient()), "{answer}");
    }
}

#[test]
fn the_answer_to_a_message_that_went_is_read_however_long_the_connection_waits() {
    let mut client = client(&[], "250 OK\r\n250 OK\r\n354 Go\r\n250 Queued\r\n");
    client.connection.get_mut().impatient = true;
    assert_eq!(client.send("me@example.com", &to(&["a@example.com"]), MESSAGE), Ok(()), "never sent a second time");
}

#[test]
fn a_refused_recipient_stops_the_message_for_everyone() {
    let mut client = client(&[], "250 OK\r\n250 OK\r\n550 5.1.1 No such user\r\n250 Reset\r\n");
    let refused = client.send("me@example.com", &to(&["a@example.com", "ghost@example.com", "c@example.com"]), MESSAGE);
    assert_eq!(
        refused,
        Err(Error::RecipientRefused {
            recipient: "ghost@example.com".into(),
            reply: Reply { code: 550, lines: vec!["5.1.1 No such user".into()] },
        })
    );
    assert_eq!(
        sent(&client),
        "MAIL FROM:<me@example.com>\r\nRCPT TO:<a@example.com>\r\nRCPT TO:<ghost@example.com>\r\nRSET\r\n",
        "the rest never went, and the transaction is cleared"
    );
}

#[test]
fn a_refused_sender_is_refused() {
    let mut client = client(&[], "553 5.7.1 Sender not allowed\r\n");
    let refused = client.send("other@example.com", &to(&["a@example.com"]), MESSAGE);
    assert!(matches!(refused, Err(Error::Refused(Reply { code: 553, .. }))));
}

#[test]
fn a_message_refused_once_it_went_is_refused() {
    let mut client = client(&[], "250 OK\r\n250 OK\r\n354 Go\r\n554 5.7.1 Spam\r\n250 Reset\r\n");
    let refused = client.send("me@example.com", &to(&["a@example.com"]), MESSAGE);
    assert!(matches!(refused, Err(Error::Refused(Reply { code: 554, .. }))));
    assert!(sent(&client).ends_with(".\r\nRSET\r\n"));
}

/// A client goes by the first digit of a code it doesn't know (RFC 5321 §4.3.2).
#[test]
fn any_yes_after_the_whole_message_is_a_yes() {
    let mut client = client(&[], "250 OK\r\n252 Will try\r\n354 Go\r\n251 Taken, and on its way\r\n");
    assert_eq!(client.send("me@example.com", &to(&["a@example.com"]), MESSAGE), Ok(()), "never sent a second time");
}

#[test]
fn an_answer_that_asks_for_more_after_the_whole_message_leaves_it_uncertain() {
    let mut client = client(&[], "250 OK\r\n250 OK\r\n354 Go\r\n354 Go on\r\n");
    let uncertain = client.send("me@example.com", &to(&["a@example.com"]), MESSAGE);
    assert!(matches!(uncertain, Err(Error::Uncertain(why)) if why.contains("354 Go on")));
}

#[test]
fn a_yes_where_the_message_is_to_be_asked_for_makes_no_sense() {
    let mut client = client(&[], "250 OK\r\n250 OK\r\n250 OK\r\n");
    let refused = client.send("me@example.com", &to(&["a@example.com"]), MESSAGE);
    assert!(matches!(refused, Err(Error::Garbled(_))));
    assert!(sent(&client).ends_with("DATA\r\n"), "the message never went");
}

/// RFC 5321 §4.5.3.2: five minutes for a sender or a recipient, ten for a message whole.
#[test]
fn a_server_has_the_time_the_standard_gives_it_to_answer() {
    let mut client = client(&[], "250 OK\r\n250 OK\r\n354 Go\r\n250 OK\r\n");
    client.send("me@example.com", &to(&["a@example.com"]), MESSAGE).unwrap();
    let waits: Vec<_> =
        client.connection().waits.lock().unwrap().iter().map(|wait| wait.map(|wait| wait.as_secs())).collect();
    assert_eq!(waits, [Some(300), Some(600), None]);
}

#[test]
fn silence_after_the_whole_message_leaves_it_uncertain() {
    let mut client = client(&[], "250 OK\r\n250 OK\r\n354 Go\r\n");
    let uncertain = client.send("me@example.com", &to(&["a@example.com"]), MESSAGE);
    assert_eq!(uncertain, Err(Error::Uncertain("The server closed the connection.".into())));
}

#[test]
fn nonsense_after_the_whole_message_leaves_it_uncertain() {
    let mut client = client(&[], "250 OK\r\n250 OK\r\n354 Go\r\nwhat?\r\n");
    assert!(matches!(client.send("me@example.com", &to(&["a@example.com"]), MESSAGE), Err(Error::Uncertain(_))));
}

#[test]
fn one_message_follows_another() {
    let mut client = client(&[], "250 OK\r\n250 OK\r\n354 Go\r\n250 OK\r\n250 OK\r\n250 OK\r\n354 Go\r\n250 OK\r\n");
    client.send("me@example.com", &to(&["a@example.com"]), b"one\r\n").unwrap();
    client.send("me@example.com", &to(&["b@example.com"]), b"two\r\n").unwrap();
    assert!(sent(&client).ends_with("MAIL FROM:<me@example.com>\r\nRCPT TO:<b@example.com>\r\nDATA\r\ntwo\r\n.\r\n"));
}

#[test]
fn dots_are_stuffed_and_lines_end_in_crlf() {
    let stuffed = |message: &[u8]| {
        let mut data = Vec::new();
        write_data(message, &mut data).unwrap();
        data
    };
    assert_eq!(stuffed(b".start\r\nmid.dle\r\n..two\r\n"), b"..start\r\nmid.dle\r\n...two\r\n.\r\n");
    assert_eq!(stuffed(b"bare\nlf\n"), b"bare\r\nlf\r\n.\r\n");
    assert_eq!(stuffed(b"no end"), b"no end\r\n.\r\n");
    assert_eq!(stuffed(b"one\r\n.two\nthree\r\n.\n\n.four"), b"one\r\n..two\r\nthree\r\n..\r\n\r\n..four\r\n.\r\n");
    assert_eq!(stuffed(b"a\rb\r\n"), b"a\rb\r\n.\r\n", "a lone CR is data");
    assert_eq!(stuffed(b"."), b"..\r\n.\r\n");
    assert_eq!(stuffed(b""), b".\r\n");
    assert_eq!(stuffed(b"\r\n\r\n"), b"\r\n\r\n.\r\n");
}

#[test]
fn the_size_counts_the_message_not_its_stuffing() {
    assert_eq!(size_of(b".a\r\n.b\r\n"), 8);
    assert_eq!(size_of(b"bare\nlf"), 10, "each line ending counts as CRLF");
    assert_eq!(size_of(b""), 0);
}

#[test]
fn paths_that_would_break_a_command_are_caught() {
    assert!(goes_in_a_command("me@example.com") && goes_in_a_command("ploy@ตัวอย่าง.th"));
    for path in ["", "a b@c", "a@b>", "<a@b", "a@b\r\n", "a@b\t", "a\u{7f}@b"] {
        assert!(!goes_in_a_command(path), "{path:?}");
    }
}
