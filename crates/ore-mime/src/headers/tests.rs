use super::*;

const THAI_PERCENT: &str = "%E0%B8%9A%E0%B8%B1%E0%B8%99%E0%B8%97%E0%B8%B6%E0%B8%81.txt";

#[test]
fn unfolds_and_finds_fields_without_case() {
    let headers =
        Headers::parse(b"Subject: Hello\r\n world\r\nFrom: a@b.com\r\nX-Empty:\r\n\t\r\nTo:\r\n  b@c.com\r\n");
    assert_eq!(headers.get("subject"), Some("Hello world"));
    assert_eq!(headers.get("FROM"), Some("a@b.com"));
    assert_eq!(headers.get("x-empty"), Some(""));
    assert_eq!(headers.get("to"), Some("b@c.com"));
    assert_eq!(headers.get("cc"), None);
}

#[test]
fn keeps_every_field_in_order() {
    let headers = Headers::parse(b"Received: one\nReceived: two\n: no name\nno colon\n");
    assert_eq!(headers.all("received").collect::<Vec<_>>(), ["one", "two"]);
    assert_eq!(headers.fields().len(), 2);
}

#[test]
fn raw_thai_in_one_field_garbles_no_other() {
    // "ทดสอบ" in TIS-620, then a UTF-8 name in the next field.
    let block =
        [b"Subject: ".as_slice(), &[0xB7, 0xB4, 0xCA, 0xCD, 0xBA], "\r\nFrom: พลอย <ploy@x.com>\r\n".as_bytes()]
            .concat();
    let headers = Headers::parse(&block);
    assert_eq!(headers.get("Subject"), Some("ทดสอบ"));
    assert_eq!(headers.get("From"), Some("พลอย <ploy@x.com>"));
}

#[test]
fn a_bare_carriage_return_becomes_a_space() {
    let headers = Headers::parse(b"Reply-To: a@b.com\rRCPT TO:<spy@evil.com\r\n");
    assert_eq!(headers.get("Reply-To"), Some("a@b.com RCPT TO:<spy@evil.com"));
}

#[test]
fn decodes_encoded_words_on_request() {
    let headers = Headers::parse(b"Subject: =?UTF-8?B?4LiB?= ok\r\n");
    assert_eq!(headers.decoded("subject").as_deref(), Some("ก ok"));
}

#[test]
fn reads_values_with_parameters() {
    let params = Params::parse("Text/HTML; Charset=\"utf-8\"; format=flowed; boundary=\"a;b\"");
    assert_eq!(params.value, "text/html");
    assert_eq!(params.get("charset"), Some("utf-8"));
    assert_eq!(params.get("FORMAT"), Some("flowed"));
    assert_eq!(params.get("boundary"), Some("a;b"));
    assert_eq!(params.get("name"), None);
    assert_eq!(Params::parse("").value, "");
}

#[test]
fn a_content_type_that_names_no_type_is_plain_text() {
    for raw in
        [None, Some(""), Some(";;; what"), Some("text"), Some("text/"), Some("/plain"), Some("plain; charset=utf-8")]
    {
        assert_eq!(Params::content_type(raw).value, "text/plain", "{raw:?}");
    }
    assert_eq!(Params::content_type(Some("Text/HTML")).value, "text/html");
    assert_eq!(Params::content_type(Some("; name=a.pdf")).get("name"), Some("a.pdf"), "what it names is still a file");
}

#[test]
fn reads_rfc2231_values() {
    let extended = Params::parse(&format!("attachment; filename*=UTF-8''{THAI_PERCENT}"));
    assert_eq!(extended.value, "attachment");
    assert_eq!(extended.get("filename"), Some("บันทึก.txt"));
    let continued = Params::parse("attachment; filename*0=\"long-\"; filename*1=\"name.pdf\"");
    assert_eq!(continued.get("filename"), Some("long-name.pdf"));
    let encoded_continued = Params::parse("attachment; filename*1*=%E0%B8%81.txt; filename*0*=UTF-8''%E0%B8%81");
    assert_eq!(encoded_continued.get("filename"), Some("กก.txt"));
}

#[test]
fn the_extended_form_wins_in_either_order() {
    for raw in [
        format!("attachment; filename*=UTF-8''{THAI_PERCENT}; filename=\"note.txt\""),
        format!("attachment; filename=\"note.txt\"; filename*=UTF-8''{THAI_PERCENT}"),
    ] {
        assert_eq!(Params::parse(&raw).get("filename"), Some("บันทึก.txt"));
    }
}

#[test]
fn a_percent_that_escapes_nothing_is_kept() {
    assert_eq!(Params::parse("attachment; filename*=UTF-8''100%_off.pdf").get("filename"), Some("100%_off.pdf"));
    assert_eq!(Params::parse("attachment; filename*=UTF-8''50%25.pdf").get("filename"), Some("50%.pdf"));
    assert_eq!(Params::parse("attachment; filename*=UTF-8''end%4").get("filename"), Some("end%4"));
}

#[test]
fn plain_values_undo_quoting_and_encoded_words() {
    assert_eq!(Params::parse(r#"attachment; filename="a\\b \"c\".txt""#).get("filename"), Some(r#"a\b "c".txt"#));
    assert_eq!(Params::parse("attachment; filename=\"=?UTF-8?B?4LiB?=.pdf\"").get("filename"), Some("ก.pdf"));
}

/// Mailers that split an encoded name at a line's length without RFC 2231's own encoding.
#[test]
fn encoded_words_split_into_continuations_decode() {
    for raw in [
        "attachment; filename*0=\"=?UTF-8?B?4Lij4Liy4Lii4LiH4Liy4LiZ?=\"; filename*1=\".pdf\"",
        "attachment; filename*0=\"=?UTF-8?B?4Lij4Liy4Lii\"; filename*1=\"4LiH4Liy4LiZ?=.pdf\"",
        // Encoded twice, as Mozilla once sent (bugzilla 193439).
        "attachment; filename*=UTF-8''%3D%3FUTF-8%3FB%3F4Lij4Liy4Lii4LiH4Liy4LiZ%3F%3D.pdf",
    ] {
        assert_eq!(Params::parse(raw).get("filename"), Some("รายงาน.pdf"), "{raw}");
    }
}

/// RFC 2045 §5.1: a comment may stand between any two of them (`charset=us-ascii (Plain text)`).
#[test]
fn comments_are_no_part_of_a_value() {
    let params = Params::parse(
        "multipart/mixed(Mail; two=2); (the line; between=) boundary=\"a (b)\" (c;d); charset=us-ascii (Plain text)",
    );
    assert_eq!(params.value, "multipart/mixed");
    assert_eq!((params.get("boundary"), params.get("charset")), (Some("a (b)"), Some("us-ascii")));
    assert_eq!(params.params.len(), 2, "{params:?}");
    // A file is often named so by a sender who forgot the quotes.
    let params = Params::parse("attachment; filename=report (1).pdf; size=3");
    assert_eq!((params.get("filename"), params.get("size")), (Some("report (1).pdf"), Some("3")));
    assert_eq!(Params::parse("attachment; filename*=utf-8''a.pdf (x)").get("filename"), Some("a.pdf"));
    assert_eq!(Params::parse("attachment; filename=report (final)").get("filename"), Some("report (final)"));
}

/// Senders on Windows write a path unescaped, its separators taken for quoting.
#[test]
fn a_windows_path_in_quotes_keeps_its_separators() {
    let written = |raw: &str| Params::parse(raw).get("filename").map(str::to_owned);
    assert_eq!(
        written(r#"attachment; filename="C:\Users\bob\report.pdf""#).as_deref(),
        Some(r"C:\Users\bob\report.pdf")
    );
    // Quoted as it should be, and what quoting is for.
    assert_eq!(
        written(r#"attachment; filename="C:\\Users\\bob\\report.pdf""#).as_deref(),
        Some(r"C:\Users\bob\report.pdf")
    );
    assert_eq!(written(r#"attachment; filename="a \"b\".pdf""#).as_deref(), Some(r#"a "b".pdf"#));
}

/// Quoting left open, or followed by what isn't a parameter, ends the name where the name ends.
#[test]
fn sloppy_quotes_leave_the_name_alone() {
    for raw in [
        "attachment; filename=\"report.pdf",
        "attachment; filename=\"report.pdf; size=12",
        "attachment; filename=\"report.pdf\" size=12",
        "attachment; filename=\"report.pdf\" (scanned)",
        "attachment filename=\"report.pdf\"",
        "attachment;; filename=report.pdf ;",
        "attachment; read-only; filename=report.pdf",
    ] {
        let params = Params::parse(raw);
        assert_eq!((params.value.as_str(), params.get("filename")), ("attachment", Some("report.pdf")), "{raw}");
    }
}

#[test]
fn hostile_parameters_are_read_in_one_pass() {
    for raw in ["; a=\"", "; a=\"\\\"", "=", "; a*1=\"b", "; a=\"=?a?q?", ";(", "(x);", "; a=(", "; a=b (c)"] {
        Params::parse(&format!("attachment{}", raw.repeat(200_000)));
    }
}
