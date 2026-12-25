use std::io::{BufReader, Cursor};

use super::{Kind, MAX_LINE, MAX_LINES, Reply, read};
use crate::Error;

fn replies(wire: &str) -> Vec<Result<Reply, Error>> {
    let mut reader = BufReader::new(Cursor::new(wire.as_bytes().to_vec()));
    let mut read_all = Vec::new();
    loop {
        let reply = read(&mut reader);
        let closed = matches!(reply, Err(Error::Closed(_)));
        read_all.push(reply);
        if closed {
            return read_all;
        }
    }
}

fn reply(wire: &str) -> Result<Reply, Error> {
    replies(wire).remove(0)
}

#[test]
fn a_reply_runs_to_its_last_line() {
    let read = replies("250-smtp.example.com\r\n250-SIZE 35882577\r\n250 AUTH PLAIN LOGIN\r\n354 Go ahead\r\n");
    assert_eq!(
        read[0],
        Ok(Reply {
            code: 250,
            lines: vec!["smtp.example.com".into(), "SIZE 35882577".into(), "AUTH PLAIN LOGIN".into()]
        })
    );
    assert_eq!(read[1], Ok(Reply { code: 354, lines: vec!["Go ahead".into()] }));
    assert!(matches!(read[2], Err(Error::Closed(_))));
}

#[test]
fn a_reply_may_be_a_bare_code_and_end_lines_with_lf_alone() {
    assert_eq!(reply("250\n"), Ok(Reply { code: 250, lines: vec![String::new()] }));
}

#[test]
fn a_reply_that_isnt_one_is_garbled() {
    assert!(matches!(reply("hello\r\n"), Err(Error::Garbled(_))));
    assert!(matches!(reply("25\r\n"), Err(Error::Garbled(_))));
    assert!(matches!(reply("650 six hundred\r\n"), Err(Error::Garbled(_))));
    assert!(matches!(reply("250_odd\r\n"), Err(Error::Garbled(_))));
    assert!(matches!(reply("250-first\r\n354 second\r\n"), Err(Error::Garbled(_))), "one code per reply");
}

#[test]
fn a_reply_longer_than_a_server_sends_is_garbled() {
    let long = format!("250 {}\r\n", "x".repeat(MAX_LINE));
    assert!(matches!(reply(&long), Err(Error::Garbled(_))));
    let many = "250-x\r\n".repeat(MAX_LINES + 1);
    assert!(matches!(reply(&many), Err(Error::Garbled(_))));
}

#[test]
fn a_reply_cut_off_is_closed() {
    assert_eq!(reply("250-more to come\r\n"), Err(Error::Closed("The server closed the connection.".into())));
    assert_eq!(reply("250 half"), Err(Error::Closed("The server closed the connection mid-answer.".into())));
}

#[test]
fn a_reply_means_what_its_first_digit_does() {
    let reply = |code| Reply { code, lines: vec![] };
    for (code, kind) in [(200, Kind::Done), (250, Kind::Done), (299, Kind::Done), (334, Kind::GoOn), (354, Kind::GoOn)]
    {
        assert_eq!((reply(code).kind(), reply(code).is_refusal()), (kind, false), "{code}");
    }
    for (code, kind) in [(421, Kind::NotNow), (499, Kind::NotNow), (500, Kind::Never), (599, Kind::Never)] {
        assert_eq!((reply(code).kind(), reply(code).is_refusal()), (kind, true), "{code}");
    }
    assert!(reply(535).refuses_sign_in() && reply(530).refuses_sign_in() && reply(534).refuses_sign_in());
    assert!(!reply(454).refuses_sign_in());
}

#[test]
fn a_reply_reads_as_its_code_and_text() {
    let reply = Reply { code: 451, lines: vec!["4.7.1 Greylisted, ".into(), " try again later".into(), String::new()] };
    assert_eq!(reply.to_string(), "451 4.7.1 Greylisted, try again later");
}
