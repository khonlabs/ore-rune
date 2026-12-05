use super::*;

#[test]
fn single_line_turns_every_break_into_a_space() {
    assert_eq!(single_line("a\r\nb\0c\u{85}d\u{2028}e\u{2029}f\tg"), "a  b c d e f g");
    assert_eq!(single_line("พลอย ใจดี"), "พลอย ใจดี");
}

#[test]
fn addr_specs_lose_what_ends_a_command() {
    assert_eq!(addr_spec(" a@b.com\r\n"), "a@b.com");
    assert_eq!(addr_spec("x@y.com> NOTIFY=NEVER"), "x@y.com NOTIFY=NEVER");
}

#[test]
fn message_ids_are_visible_ascii() {
    assert_eq!(message_id("<id@x>").as_deref(), Some("id@x"));
    assert_eq!(message_id("id@x\r\nBcc: spy@evil.com").as_deref(), Some("id@xBcc:spy@evil.com"));
    assert_eq!(message_id(" \r\n"), None);
    assert_eq!(message_id(&"i".repeat(251)), None);
}

#[test]
fn mime_types_are_tokens_or_octet_stream() {
    assert_eq!(mime_type(" Application/PDF "), "application/pdf");
    assert_eq!(mime_type("image/svg+xml"), "image/svg+xml");
    for bad in ["text/html\rX: y", "text", "a/b/c", "/pdf", "text/", "text/plain; charset=x", "ไทย/x"] {
        assert_eq!(mime_type(bad), "application/octet-stream", "{bad:?}");
    }
}
