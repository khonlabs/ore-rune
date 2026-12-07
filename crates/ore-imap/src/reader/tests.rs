use std::io::{BufReader, Cursor};

use super::{MAX_LINE, announced_literal, read_response};
use crate::Error;

fn responses(wire: &[u8]) -> Vec<Result<Vec<u8>, Error>> {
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
    assert_eq!(read[0].as_deref().unwrap(), b"* OK ready\r\n");
    assert_eq!(read[1].as_deref().unwrap(), b"a1 OK done\r\n");
    assert!(matches!(read[2], Err(Error::Closed(_))), "then the connection ends");
}

#[test]
fn a_literal_and_the_rest_of_its_line_are_part_of_the_response() {
    let wire = b"* 1 FETCH (BODY[] {12}\r\nHi\r\nthere!\r\n UID 7)\r\na1 OK\r\n";
    let read = responses(wire);
    assert_eq!(read[0].as_deref().unwrap(), b"* 1 FETCH (BODY[] {12}\r\nHi\r\nthere!\r\n UID 7)\r\n");
    assert_eq!(read[1].as_deref().unwrap(), b"a1 OK\r\n");
}

#[test]
fn literals_follow_one_another() {
    let wire = b"* LIST () \"/\" {3}\r\nabc {2}\r\nde\r\n";
    assert_eq!(responses(wire)[0].as_deref().unwrap(), &wire[..]);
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
