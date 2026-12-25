use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::{goes_in_a_command, size_of, write_content};
use crate::testing::{Stall, Wire, after_hello, client};
use crate::{Client, Error, RefusedRecipient, Reply};

const MESSAGE: &[u8] = b"Subject: Hi\r\n\r\nHello\r\n.hidden dot\r\n";

/// What a server that took the message whole said so far.
const TAKEN: &str = "250 OK\r\n250 OK\r\n354 Go\r\n";

fn to(recipients: &[&str]) -> Vec<String> {
    recipients.iter().map(|&recipient| recipient.to_owned()).collect()
}

/// Sends `message` from me@example.com to `recipients` with `client`: what came of it, and what the
/// server was told after its EHLO.
fn send(client: Client<Wire>, recipients: &[&str], message: &[u8]) -> (Result<(), Error>, String) {
    let told = Arc::clone(&client.connection().sent);
    let sent = client.send("me@example.com", &to(recipients), message);
    let told = String::from_utf8_lossy(&told.lock().unwrap()).into_owned();
    (sent, after_hello(&told))
}

/// [`MESSAGE`] sent to a@example.com through a server that says `script`.
fn sent_to_one(script: &str) -> (Result<(), Error>, String) {
    send(client(&[], script), &["a@example.com"], MESSAGE)
}

fn reply(code: u16, text: &str) -> Reply {
    Reply { code, lines: vec![text.to_owned()] }
}

#[test]
fn a_message_goes_to_its_envelope() {
    let script = "250 OK\r\n250 OK\r\n251 Will forward\r\n354 Go ahead\r\n250 Queued as 12345\r\n";
    let (sent, told) = send(client(&["SIZE 1000"], script), &["a@example.com", "bcc@example.com"], MESSAGE);
    assert_eq!(sent, Ok(()));
    assert_eq!(
        told,
        "MAIL FROM:<me@example.com> SIZE=35\r\n\
         RCPT TO:<a@example.com>\r\n\
         RCPT TO:<bcc@example.com>\r\n\
         DATA\r\n\
         Subject: Hi\r\n\r\nHello\r\n..hidden dot\r\n.\r\n\
         QUIT\r\n"
    );
}

#[test]
fn a_server_without_size_isnt_told_one() {
    let (sent, told) = sent_to_one("250 OK\r\n250 OK\r\n354 Go\r\n250 OK\r\n");
    assert_eq!(sent, Ok(()));
    assert!(told.starts_with("MAIL FROM:<me@example.com>\r\n"));
}

#[test]
fn a_message_too_large_for_the_server_never_goes() {
    let (sent, told) = send(client(&["SIZE 10"], ""), &["a@example.com"], MESSAGE);
    assert_eq!(sent, Err(Error::TooLarge { size: 35, limit: 10 }));
    assert_eq!(told, "QUIT\r\n");
}

#[test]
fn an_envelope_that_would_break_a_command_never_goes() {
    for from in ["", "me@example.com> NOTIFY=NEVER", "me@exa\r\nmple.com", "me @example.com"] {
        let sent = client(&[], "").send(from, &to(&["a@example.com"]), MESSAGE);
        assert!(matches!(sent, Err(Error::Unsendable(_))), "{from:?}");
    }
    for recipients in [&["<a@example.com>"][..], &[]] {
        let (sent, told) = send(client(&[], ""), recipients, MESSAGE);
        assert!(matches!(sent, Err(Error::Unsendable(_))), "{recipients:?}");
        assert_eq!(told, "QUIT\r\n");
    }
}

#[test]
fn addresses_outside_ascii_need_a_server_that_takes_them() {
    let (sent, _) = send(client(&[], ""), &["ploy@ตัวอย่าง.th"], MESSAGE);
    assert!(matches!(sent, Err(Error::Unsendable(why)) if why.contains("ploy@ตัวอย่าง.th")));
    let taking = client(&["SMTPUTF8"], &format!("{TAKEN}250 OK\r\n"));
    let (sent, told) = send(taking, &["ploy@ตัวอย่าง.th"], MESSAGE);
    assert_eq!(sent, Ok(()));
    assert!(told.starts_with("MAIL FROM:<me@example.com> SMTPUTF8\r\nRCPT TO:<ploy@ตัวอย่าง.th>\r\n"));
}

/// A header may name an address the message doesn't go to, as the one to answer it at (RFC 6531
/// §3.1.2); what is said below the header is no address, whatever it is written in.
#[test]
fn a_header_outside_ascii_needs_a_server_that_takes_it_too() {
    let message = "Reply-To: พลอย@example.com\r\n\r\nHello\r\n".as_bytes();
    let (sent, told) = send(client(&["8BITMIME"], ""), &["a@example.com"], message);
    assert!(matches!(sent, Err(Error::Unsendable(_))), "{sent:?}");
    assert_eq!(told, "QUIT\r\n");
    let taking = client(&["8BITMIME", "SMTPUTF8"], &format!("{TAKEN}250 OK\r\n"));
    let (sent, told) = send(taking, &["a@example.com"], message);
    assert_eq!(sent, Ok(()));
    assert!(told.starts_with("MAIL FROM:<me@example.com> BODY=8BITMIME SMTPUTF8\r\n"), "{told}");
}

/// A message attached to this one in letters of its own is never encoded, so the message is more
/// than 7-bit text: the server is told, or it never goes (RFC 6152 §3).
#[test]
fn a_message_beyond_seven_bits_goes_only_where_it_is_taken() {
    let message = "Subject: Hi\r\n\r\nสวัสดี\r\n".as_bytes();
    let taking = client(&["SIZE", "8bitmime"], &format!("{TAKEN}250 OK\r\n"));
    let (sent, told) = send(taking, &["a@example.com"], message);
    assert_eq!(sent, Ok(()));
    assert_eq!(told.lines().next(), Some("MAIL FROM:<me@example.com> SIZE=35 BODY=8BITMIME"));
    assert!(told.contains("\r\n\r\nสวัสดี\r\n.\r\n"), "as it is");

    let refusing = client(&["SIZE"], "");
    assert!(!refusing.takes_eight_bit());
    let (sent, told) = send(refusing, &["a@example.com"], message);
    assert!(matches!(sent, Err(Error::Unsendable(_))));
    assert_eq!(told, "QUIT\r\n");
}

#[test]
fn more_recipients_than_the_server_takes_stop_the_message_for_everyone() {
    let script = "250 OK\r\n250 OK\r\n250 OK\r\n452 4.5.3 Too many recipients\r\n";
    let everyone = ["a@example.com", "b@example.com", "c@example.com", "d@example.com"];
    let (refused, told) = send(client(&[], script), &everyone, MESSAGE);
    assert_eq!(refused, Err(Error::TooManyRecipients { most: 2 }));
    assert!(told.ends_with("RCPT TO:<c@example.com>\r\nQUIT\r\n"), "none of them got it");
}

#[test]
fn a_server_that_says_so_in_words_alone_has_too_many_recipients_too() {
    // RFC 821 gave this answer the code 552; RFC 5321 §4.5.3.1.10 gives it 452. Neither needs an
    // enhanced code.
    let two = ["a@example.com", "b@example.com"];
    for answer in ["452 Too many recipients", "552 too many recipients (max 1)", "452 Error: Too Many Recipients"] {
        let (refused, _) = send(client(&[], &format!("250 OK\r\n250 OK\r\n{answer}\r\n")), &two, MESSAGE);
        assert_eq!(refused, Err(Error::TooManyRecipients { most: 1 }), "{answer}");
    }
    // A mailbox or a disk that is full now may not be later.
    for answer in
        ["452 4.2.2 Mailbox full", "452 4.3.1 Insufficient system storage", "450 4.7.1 Too many recipients today"]
    {
        let (refused, _) = send(client(&[], &format!("250 OK\r\n250 OK\r\n{answer}\r\n")), &two, MESSAGE);
        let Err(Error::RecipientsRefused(refused)) = refused else { panic!("{answer}: {refused:?}") };
        assert_eq!(refused.iter().map(|refused| refused.address.as_str()).collect::<Vec<_>>(), ["b@example.com"]);
    }
}

/// A server far away is asked about everyone in a round trip or two (PIPELINING, RFC 2920), and for
/// the message once it took them all.
#[test]
fn an_envelope_goes_at_once_to_a_server_that_takes_it_so() {
    let everyone: Vec<String> = (0..120).map(|nth| format!("p{nth}@example.com")).collect();
    let everyone: Vec<&str> = everyone.iter().map(String::as_str).collect();
    let script = "250 OK\r\n".repeat(1 + everyone.len()) + "354 Go\r\n250 OK\r\n";
    let turns = |extensions: &[&str]| {
        let client = client(extensions, &script);
        let turns = Arc::clone(&client.connection().turns);
        let (sent, told) = send(client, &everyone, MESSAGE);
        assert_eq!(sent, Ok(()));
        assert_eq!(told.matches("RCPT TO:").count(), everyone.len());
        // But for its EHLO, the message, the line that ends it, and its goodbye.
        turns.load(Ordering::Relaxed) - 4
    };
    assert_eq!(turns(&[]), 1 + 120 + 1, "a command waits for the reply to the one before");
    assert_eq!(turns(&["PIPELINING"]), 3 + 1);
}

#[test]
fn recipients_refused_among_many_asked_about_at_once_stop_the_message_for_everyone() {
    let refused_by = |answers: &str| {
        let everyone = ["a@example.com", "b@example.com", "c@example.com"];
        let (refused, told) = send(client(&["PIPELINING"], answers), &everyone, MESSAGE);
        assert!(told.ends_with("RCPT TO:<c@example.com>\r\nQUIT\r\n"), "{answers}");
        refused.unwrap_err()
    };
    let no = "550 5.1.1 No such user\r\n";
    let Error::RecipientsRefused(refused) = refused_by(&format!("250 OK\r\n{no}250 OK\r\n{no}")) else { panic!() };
    assert_eq!(refused.iter().map(|one| one.address.as_str()).collect::<Vec<_>>(), ["a@example.com", "c@example.com"]);
    let refused = refused_by("250 OK\r\n250 OK\r\n250 OK\r\n452 4.5.3 Too many recipients\r\n");
    assert_eq!(refused, Error::TooManyRecipients { most: 2 });
    let refused = refused_by("553 5.7.1 Not your address\r\n503 Who from?\r\n503 Who from?\r\n503 Who from?\r\n");
    assert!(matches!(refused, Error::Refused(Reply { code: 553, .. })), "what matters is why the sender was refused");
    let refused = refused_by(&format!("250 OK\r\n{no}421 4.7.0 Too many errors\r\n"));
    assert!(matches!(refused, Error::RecipientsRefused(_)), "it tires of being asked, and hangs up: it said no before");
}

/// The person hears of everyone the server won't take at once, not of one more each time they send.
#[test]
fn a_message_goes_to_no_one_when_any_is_refused_and_each_who_was_is_named() {
    let script = "250 OK\r\n250 OK\r\n550 5.1.1 No such user\r\n250 OK\r\n450 4.7.1 Greylisted\r\n";
    let everyone = ["a@example.com", "ghost@example.com", "c@example.com", "grey@example.com"];
    let (refused, told) = send(client(&[], script), &everyone, MESSAGE);
    let ghost = RefusedRecipient { address: "ghost@example.com".into(), reply: reply(550, "5.1.1 No such user") };
    let grey = RefusedRecipient { address: "grey@example.com".into(), reply: reply(450, "4.7.1 Greylisted") };
    assert_eq!(refused, Err(Error::RecipientsRefused(vec![ghost, grey])));
    assert!(told.ends_with("RCPT TO:<grey@example.com>\r\nQUIT\r\n"), "nothing of the message went: {told}");
}

#[test]
fn a_server_that_hangs_up_among_the_recipients_says_nothing_of_them() {
    let three = ["a@example.com", "ghost@example.com", "c@example.com"];
    for (code, text) in [(421, "4.3.2 Going down"), (530, "5.7.0 Sign in first")] {
        let (closing, _) = send(client(&[], &format!("250 OK\r\n{code} {text}\r\n")), &three, MESSAGE);
        assert_eq!(closing, Err(Error::Refused(reply(code, text))));
    }
    let (gone, _) = send(client(&[], "250 OK\r\n250 OK\r\n"), &three, MESSAGE);
    assert!(matches!(gone, Err(Error::Closed(_))));
    // Unless it is one of them it hung up on.
    let ghost = RefusedRecipient { address: "ghost@example.com".into(), reply: reply(550, "No such user") };
    for last in ["", "421 Too many errors\r\n"] {
        let (gone, _) = send(client(&[], &format!("250 OK\r\n250 OK\r\n550 No such user\r\n{last}")), &three, MESSAGE);
        assert_eq!(gone, Err(Error::RecipientsRefused(vec![ghost.clone()])), "{last:?}");
    }
}

#[test]
fn a_refused_sender_is_refused() {
    let (refused, told) = sent_to_one("553 5.7.1 Sender not allowed\r\n");
    assert_eq!(refused, Err(Error::Refused(reply(553, "5.7.1 Sender not allowed"))));
    assert_eq!(told, "MAIL FROM:<me@example.com>\r\nQUIT\r\n");
}

#[test]
fn any_code_of_a_kind_means_what_the_usual_one_does() {
    let (sent, _) = sent_to_one("200 Fine\r\n299 Fine\r\n300 Go on\r\n255 Mine now\r\n");
    assert_eq!(sent, Ok(()));
    for script in ["354 Go\r\n", "250 OK\r\n334 What?\r\n", "250 OK\r\n250 OK\r\n250 OK\r\n"] {
        let (garbled, told) = sent_to_one(script);
        assert!(matches!(garbled, Err(Error::Garbled(_))), "{script:?}: {garbled:?}");
        assert!(!told.contains("Hello") && !told.contains("QUIT"), "out of step: {told}");
    }
}

#[test]
fn a_message_refused_once_it_went_is_refused() {
    let (refused, told) = sent_to_one(&format!("{TAKEN}554 5.7.1 Spam\r\n"));
    assert_eq!(refused, Err(Error::Refused(reply(554, "5.7.1 Spam"))));
    assert!(told.ends_with(".\r\nQUIT\r\n"));
}

#[test]
fn an_answer_that_never_comes_or_makes_no_sense_leaves_it_uncertain() {
    let (uncertain, _) = sent_to_one(TAKEN);
    assert_eq!(uncertain, Err(Error::Uncertain("The server closed the connection.".into())));
    for nonsense in ["what?", "354 Go on"] {
        let (uncertain, _) = sent_to_one(&format!("{TAKEN}{nonsense}\r\n"));
        assert!(matches!(uncertain, Err(Error::Uncertain(_))), "{nonsense}: {uncertain:?}");
    }
}

/// [`MESSAGE`] sent through a server that says `script`, on a connection that stops taking what is
/// sent as `stall` says.
fn stalled(script: &str, at: &'static [u8], writes: usize) -> (Result<(), Error>, String) {
    let mut client = client(&[], script);
    client.connection.get_mut().stall = Some(Stall { at, writes });
    send(client, &["a@example.com"], MESSAGE)
}

/// Ore says the message didn't go, and sends it again: the server must never have taken it, however
/// soon the connection takes what is sent again.
#[test]
fn a_message_cut_short_never_ends() {
    let (failed, told) = stalled(TAKEN, b"DATA\r\n", 1);
    assert_eq!(failed, Err(Error::Closed("The server took too long to answer.".into())));
    assert!(told.ends_with("DATA\r\n"), "not a word after: {told}");
}

#[test]
fn a_server_that_stops_taking_a_message_says_why_if_it_said() {
    for (code, text) in [(552, "5.3.4 Too big"), (421, "4.3.2 Going down")] {
        let (failed, told) = stalled(&format!("{TAKEN}{code} {text}\r\n"), b"DATA\r\n", usize::MAX);
        assert_eq!(failed, Err(Error::Refused(reply(code, text))));
        assert!(told.ends_with("DATA\r\n"), "{told}");
    }
}

#[test]
fn a_message_whose_last_line_couldnt_be_written_is_uncertain_until_the_server_answers() {
    let stalled = |script: &str| stalled(script, b"..hidden dot\r\n", usize::MAX).0;
    assert!(matches!(stalled(TAKEN), Err(Error::Uncertain(_))));
    assert_eq!(stalled(&format!("{TAKEN}250 OK\r\n")), Ok(()));
    let too_big = Err(Error::Refused(reply(552, "5.3.4 Too big")));
    assert_eq!(stalled(&format!("{TAKEN}552 5.3.4 Too big\r\n")), too_big);
}

/// An answer that came before the message ended is no answer to it.
#[test]
fn a_message_the_server_answered_too_soon_never_goes() {
    let mut early = client(&[], &format!("{TAKEN}250 Queued\r\n"));
    early.connection.get_mut().at_once = Some(b"354");
    let (garbled, told) = send(early, &["a@example.com"], MESSAGE);
    assert!(matches!(garbled, Err(Error::Garbled(_))), "{garbled:?}");
    assert!(told.ends_with("DATA\r\n"), "{told}");
}

/// RFC 5321 §4.5.3.2: five minutes for the envelope, ten for the message.
#[test]
fn each_answer_is_waited_for_as_long_as_a_server_may_take() {
    let patient = client(&[], &format!("{TAKEN}250 OK\r\n"));
    let waits = Arc::clone(&patient.connection().waits);
    assert_eq!(send(patient, &["a@example.com"], MESSAGE).0, Ok(()));
    let waits: Vec<u64> = waits.lock().unwrap().iter().map(|wait| wait.map_or(0, |wait| wait.as_secs())).collect();
    assert_eq!(waits, [300, 600]);
}

#[test]
fn the_answer_to_a_message_that_went_is_read_however_long_the_connection_waits() {
    let mut client = client(&[], &format!("{TAKEN}250 Queued\r\n"));
    client.connection.get_mut().impatient = true;
    assert_eq!(send(client, &["a@example.com"], MESSAGE).0, Ok(()), "never sent a second time");
}

#[test]
fn dots_are_stuffed_and_lines_end_in_crlf() {
    let stuffed = |message: &[u8]| {
        let mut data = Vec::new();
        write_content(message, &mut data).unwrap();
        data
    };
    assert_eq!(stuffed(b".start\r\nmid.dle\r\n..two\r\n"), b"..start\r\nmid.dle\r\n...two\r\n");
    assert_eq!(stuffed(b"bare\nlf\n"), b"bare\r\nlf\r\n");
    assert_eq!(stuffed(b"no end"), b"no end\r\n");
    assert_eq!(stuffed(b"one\r\n.two\nthree\r\n.\n\n.four"), b"one\r\n..two\r\nthree\r\n..\r\n\r\n..four\r\n");
    assert_eq!(stuffed(b"a\rb\r\n"), b"a\rb\r\n", "a lone CR is data");
    assert_eq!(stuffed(b"."), b"..\r\n");
    assert_eq!(stuffed(b""), b"");
    assert_eq!(stuffed(b"\r\n\r\n"), b"\r\n\r\n");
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
