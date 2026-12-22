use super::*;
use crate::transfer::encode_base64;

/// What a reader decodes a folded value to: the line breaks of the folding go.
fn unfolded(encoded: &str) -> String {
    decode(&encoded.replace("\r\n", "")).into_owned()
}

#[test]
fn decodes_utf8_and_thai_words() {
    assert_eq!(decode(&format!("=?UTF-8?B?{}?=", encode_base64("นัดประชุม".as_bytes()))), "นัดประชุม");
    // "ทดสอบ" in TIS-620.
    assert_eq!(decode("=?TIS-620?Q?=B7=B4=CA=CD=BA?="), "ทดสอบ");
    assert_eq!(decode("=?windows-874?q?=B7=B4=CA=CD=BA?="), "ทดสอบ");
    assert_eq!(decode("=?utf-8*th?b?4LiB?="), "ก");
}

#[test]
fn text_without_words_is_borrowed() {
    assert!(matches!(decode("Plain subject"), Cow::Borrowed("Plain subject")));
}

#[test]
fn joins_adjacent_words_and_drops_whitespace_between() {
    assert_eq!(decode("=?UTF-8?Q?Hello_?= =?UTF-8?Q?World?= !"), "Hello World !");
    assert_eq!(decode("Re: =?UTF-8?Q?a?=\r\n =?UTF-8?Q?b?= end"), "Re: ab end");
    assert_eq!(decode("=?UTF-8?Q?a?= x =?UTF-8?Q?b?="), "a x b");
}

#[test]
fn joins_a_character_split_across_words() {
    let bytes = "ก".as_bytes();
    let first = encode_base64(&bytes[..2]);
    let second = encode_base64(&bytes[2..]);
    assert_eq!(decode(&format!("=?UTF-8?B?{first}?= =?utf-8?B?{second}?=")), "ก");
}

#[test]
fn what_is_not_a_word_stays_as_written() {
    for value in ["=?", "=?UTF-8?X?abc?=", "=?UTF-8?B?abc", "=? UTF-8?B?abc?=", "=?UTF-8?Q?a b?=", "a =?= b"] {
        assert_eq!(decode(value), value);
    }
}

/// A name is one value, held together by its quotes, whatever spaces its sender left in a word.
#[test]
fn a_word_in_a_parameter_may_hold_spaces() {
    assert_eq!(decode_parameter("=?UTF-8?Q?my file.pdf?="), "my file.pdf");
    assert_eq!(decode_parameter("=?UTF-8?B?4Lij4Liy4Lii 4LiH4Liy4LiZ?=.pdf"), "รายงาน.pdf");
    assert_eq!(decode_parameter("=?UTF-8?Q?a?= =?UTF-8?Q?b c?="), "ab c");
    // One never closed ends where the next begins, and base64's padding begins none.
    assert_eq!(decode_parameter("=?UTF-8?Q?a b =?UTF-8?Q?c?="), "=?UTF-8?Q?a b c");
    assert_eq!(decode_parameter("=?UTF-8?B?QQ==?= (1).pdf"), "A (1).pdf");
    let hostile = "=?a?q?x ".repeat(20_000);
    assert_eq!(decode_parameter(&hostile), hostile);
}

#[test]
fn many_unclosed_words_decode_in_one_pass() {
    // Each "=?" used to scan to the end of the value for "?=": quadratic in its length.
    let hostile = "=?a?q?x ".repeat(20_000);
    assert_eq!(decode(&hostile), hostile);
    let unclosed = "=?a?q?x".repeat(20_000);
    assert_eq!(decode(&unclosed), unclosed);
    // A single long word still decodes: there is no length cap.
    let long = "ก".repeat(2_000);
    assert_eq!(decode(&format!("=?UTF-8?B?{}?=", encode_base64(long.as_bytes()))), long);
}

#[test]
fn encodes_long_thai_subjects_in_lines_that_fit() {
    let subject = "ประชุมทีมออกแบบระบบอีเมล ".repeat(4);
    let encoded = encode_if_needed(&subject);
    // With the field name in front of the first line, as it goes out.
    assert!(format!("Subject: {encoded}").split("\r\n").all(|line| line.len() <= 76));
    assert_eq!(unfolded(&encoded), subject);
}

#[test]
fn encodes_only_what_needs_it() {
    assert!(matches!(encode_if_needed("Q&A: is 2+2=4?"), Cow::Borrowed(_)));
    // Text that reads as an encoded-word would be decoded by the recipient.
    let looks_encoded = "Type =?UTF-8?B?4LiB?= to test";
    let encoded = encode_if_needed(looks_encoded);
    assert!(encoded.starts_with("=?UTF-8?B?"));
    assert_eq!(unfolded(&encoded), looks_encoded);
    // Too long for one line.
    let long = "x".repeat(MAX_UNENCODED_LEN + 1);
    assert_eq!(unfolded(&encode_if_needed(&long)), long);
    // A control character is not printable.
    assert!(encode_if_needed("a\tb").starts_with("=?UTF-8?B?"));
}

#[test]
fn a_giant_character_is_split_between_scalars() {
    let giant = format!("a{}", "\u{301}".repeat(100));
    let encoded = encode(&giant);
    assert!(encoded.split("\r\n ").all(|word| word.len() <= 75));
    assert_eq!(unfolded(&encoded.replace("\r\n ", " ")), giant);
}
