use super::decode;

#[test]
fn printable_ascii_stands_for_itself_and_an_ampersand_is_written_twice_over() {
    assert_eq!(decode(b"INBOX"), "INBOX");
    assert_eq!(decode(b"Projects/Ore"), "Projects/Ore");
    assert_eq!(decode(b"Tom &- Jerry"), "Tom & Jerry");
}

#[test]
fn anything_else_is_utf16_in_a_base64_run() {
    // RFC 3501's own example, and names as servers write them.
    assert_eq!(decode(b"~peter/mail/&U,BTFw-/&ZeVnLIqe-"), "~peter/mail/台北/日本語");
    assert_eq!(decode(b"&BB4EQgQ,BEAEMAQyBDsENQQ9BD0ESwQ1-"), "Отправленные");
    assert_eq!(decode(b"Entw&APw-rfe"), "Entwürfe");
    assert_eq!(decode(b"&2D3eAA-"), "😀", "a surrogate pair");
}

#[test]
fn a_name_that_isnt_modified_utf7_reads_as_written() {
    assert_eq!(decode("Entwürfe".as_bytes()), "Entwürfe", "UTF-8, from a server that took UTF8=ACCEPT");
    assert_eq!(decode(b"Odd &not base64!- run"), "Odd &not base64!- run");
    assert_eq!(decode(b"Unended &AOk"), "Unended &AOk");
    assert_eq!(decode(b"&AOk-&AOk-"), "éé");
}
