use super::*;

/// The one it answers is found by its id letter for letter.
#[test]
fn a_message_id_goes_as_it_was_written_or_not_at_all() {
    let long = format!("{}@x.com", "i".repeat(970));
    for odd in ["id@x", "no at sign", " 12 34@x ", "\"a b\"@[1.2.3.4]", "a,b;c:d(e)@@x..y", &long] {
        assert_eq!(message_id(odd), Some(odd));
    }
    let too_long = "i".repeat(984);
    for bad in ["id@x\r\nBcc: spy@evil.com", "id@x\0", "id\t@x", "id>@x", "<id@x", "พลอย@x", "", "  ", &too_long]
    {
        assert_eq!(message_id(bad), None, "{bad:?}");
    }
}

#[test]
fn mime_types_are_tokens_or_octet_stream() {
    assert_eq!(mime_type(" Application/PDF "), "application/pdf");
    assert_eq!(mime_type("image/svg+xml"), "image/svg+xml");
    for bad in ["text/html\rX: y", "text", "a/b/c", "/pdf", "text/", "text/plain; charset=x", "ไทย/x"] {
        assert_eq!(mime_type(bad), "application/octet-stream", "{bad:?}");
    }
}
