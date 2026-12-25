use std::io::{BufReader, Cursor};

use super::{MAX_LINE, Received, announced_literal, read_response};
use crate::Error;

fn responses(wire: &[u8]) -> Vec<Result<Received, Error>> {
    let mut reader = BufReader::new(Cursor::new(wire.to_vec()));
    let mut read = Vec::new();
    loop {
        let response = read_response(&mut reader);
        let closed = matches!(response, Err(Error::Closed(_)));
        read.push(response);
        if closed {
            return read;
        }
    }
}

#[test]
fn each_response_is_read_to_its_line_end() {
    let read = responses(b"* OK ready\r\na1 OK done\r\n");
    assert_eq!(read[0], Ok(Received { line: b"* OK ready\r\n".to_vec(), literals: Vec::new() }));
    assert_eq!(read[1].as_ref().unwrap().line, b"a1 OK done\r\n");
    assert!(matches!(read[2], Err(Error::Closed(_))), "then the connection ends");
}

#[test]
fn a_blank_line_between_responses_is_passed_over() {
    let read = responses(b"\r\n* OK ready\r\n\n\r\na1 OK done\r\n");
    let lines: Vec<&[u8]> = read.iter().flatten().map(|response| &response.line[..]).collect();
    assert_eq!(lines, [&b"* OK ready\r\n"[..], b"a1 OK done\r\n"]);
}

#[test]
fn a_literal_is_read_apart_from_the_line_that_goes_on_after_it() {
    let wire = b"* 1 FETCH (BODY[] {12}\r\nHi\r\nthere!\r\n UID 7)\r\na1 OK\r\n";
    let read = responses(wire);
    let line = b"* 1 FETCH (BODY[] {12}\r\n UID 7)\r\n".to_vec();
    assert_eq!(read[0], Ok(Received { line, literals: vec![(24, b"Hi\r\nthere!\r\n".to_vec())] }));
    assert_eq!(read[1].as_ref().unwrap().line, b"a1 OK\r\n");
}

#[test]
fn literals_follow_one_another() {
    let wire = b"* LIST () \"/\" {3}\r\nabc {2}\r\nde\r\n";
    let line = b"* LIST () \"/\" {3}\r\n {2}\r\n\r\n".to_vec();
    assert_eq!(responses(wire)[0], Ok(Received { line, literals: vec![(19, b"abc".to_vec()), (25, b"de".to_vec())] }));
}

#[test]
fn a_response_cut_short_is_a_closed_connection() {
    assert!(matches!(responses(b"* OK no line end")[0], Err(Error::Closed(_))));
    assert!(matches!(responses(b"* 1 FETCH (BODY[] {10}\r\nshort")[0], Err(Error::Closed(_))));
}

#[test]
fn what_runs_past_the_limits_is_refused() {
    let mut endless = vec![b'x'; MAX_LINE + 10];
    endless.extend_from_slice(b"\r\n");
    assert!(matches!(responses(&endless)[0], Err(Error::TooLarge)));
    assert!(matches!(responses(b"* 1 FETCH (BODY[] {999999999999}\r\n")[0], Err(Error::TooLarge)));
}

#[test]
fn only_a_size_in_braces_at_the_line_end_announces_a_literal() {
    assert_eq!(announced_literal(b"* x {12}\r\n"), Some(12));
    assert_eq!(announced_literal(b"* x {12+}\r\n"), Some(12));
    assert_eq!(announced_literal(b"* x {12}\n"), Some(12));
    assert_eq!(announced_literal(b"* OK {12} said\r\n"), None);
    assert_eq!(announced_literal(b"* OK {}\r\n"), None);
    assert_eq!(announced_literal(b"* OK {1a}\r\n"), None);
}
