use super::*;
use crate::headers::Params;

/// The one line a short name's parameters are written on, and what reading them gives back.
fn read(parameter: &str, key: &str) -> String {
    let field = format!("attachment; {}", parameter.replace("\r\n", ""));
    Params::parse(&field).get(key).unwrap_or_default().to_owned()
}

#[test]
fn a_plain_name_goes_whole_between_quotes_however_long() {
    let long = "2026-12-22 Quarterly report for the board of directors, final v3 (signed) & approved.pdf";
    for file in ["a.pdf", "my file; v=2.pdf", "100%.pdf", long] {
        assert_eq!(name(file), format!("name=\"{file}\""));
        assert_eq!(filename(file), format!("filename=\"{file}\""));
    }
}

/// Outlook reads the name in encoded words, or the one in RFC 2231's writing where it isn't cut:
/// both are there, as Thunderbird writes them.
#[test]
fn a_name_beyond_ascii_goes_in_both_writings() {
    let file = "รายงาน.pdf";
    assert_eq!(name(file), "name=\"=?UTF-8?B?4Lij4Liy4Lii4LiH4Liy4LiZLnBkZg==?=\"");
    assert_eq!(filename(file), "filename*=UTF-8''%E0%B8%A3%E0%B8%B2%E0%B8%A2%E0%B8%87%E0%B8%B2%E0%B8%99.pdf");
}

#[test]
fn a_name_that_quotes_would_change_goes_encoded() {
    for file in ["6\" pipe.pdf", "a\\b.pdf", "ends with \\"] {
        assert!(name(file).starts_with("name=\"=?UTF-8?B?"), "{file}");
        assert!(filename(file).starts_with("filename*=UTF-8''"), "{file}");
        assert_eq!(read(&name(file), "name"), file);
        assert_eq!(read(&filename(file), "filename"), file);
    }
    // Between quotes it would be read as “ก.pdf”.
    let file = "=?UTF-8?B?4LiB?=.pdf";
    assert_eq!(filename(file), "filename*=UTF-8''%3D%3FUTF-8%3FB%3F4LiB%3F%3D.pdf");
    assert_eq!(read(&name(file), "name"), file);
}

/// The longest name a disk keeps is 255 letters: in Thai, more than a line may hold.
#[test]
fn only_a_name_longer_than_a_line_goes_in_sections() {
    let whole = format!("{}.pdf", "ร".repeat(99));
    assert_eq!(filename(&whole).matches("filename*").count(), 1);
    assert_eq!(read(&filename(&whole), "filename"), whole);

    let long = format!("{}🙂.pdf", "ร".repeat(250));
    let written = filename(&long);
    let sections: Vec<&str> = written.split(";\r\n ").collect();
    assert_eq!(sections.len(), 3);
    for (index, section) in sections.iter().enumerate() {
        let (key, value) = section.split_once('=').unwrap_or_default();
        assert_eq!(key, format!("filename*{index}*"));
        assert!(section.len() < 998);
        let value = value.trim_start_matches("UTF-8''");
        let letters: Vec<u8> = percent_encoding(value);
        assert!(std::str::from_utf8(&letters).is_ok(), "no letter is cut in two");
    }
    assert_eq!(read(&written, "filename"), long);
    assert_eq!(read(&name(&long), "name"), long);
}

/// The bytes `value` writes as `%XX`.
fn percent_encoding(value: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut rest = value;
    while let Some(first) = rest.chars().next() {
        let (piece, tail) = rest.split_at(if first == '%' { 3 } else { 1 });
        bytes.push(match piece.strip_prefix('%') {
            Some(hex) => u8::from_str_radix(hex, 16).unwrap_or_default(),
            None => piece.as_bytes()[0],
        });
        rest = tail;
    }
    bytes
}

#[test]
fn a_name_is_cleaned_before_it_goes() {
    // macOS hands names over with each syllable and accent taken apart.
    assert_eq!(cleaned("\u{1112}\u{1161}\u{11ab}.pdf"), "한.pdf");
    assert_eq!(cleaned("re\u{301}sume\u{301}.pdf"), "résumé.pdf");
    assert_eq!(cleaned("a\r\nb\tc\u{0}d\u{7f}.pdf"), "a  b c d .pdf");
    assert_eq!(
        cleaned("Q3/Q4\\final 😀.pdf"),
        "Q3-Q4-final 😀.pdf",
        "no folders to one who reads it on another system"
    );
    assert_eq!(cleaned(" \r\n "), "attachment");
    assert_eq!(cleaned(""), "attachment");
}
