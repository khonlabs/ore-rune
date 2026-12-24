use super::*;

#[test]
fn message_ids_are_visible_ascii() {
    assert_eq!(message_id("<id@x>").as_deref(), Some("id@x"));
    assert_eq!(message_id("id@x\r\nBcc: spy@evil.com").as_deref(), Some("id@xBcc:spy@evil.com"));
    assert_eq!(message_id("<long.id\r\n .folded@x>").as_deref(), Some("long.id.folded@x"));
    assert_eq!(message_id(" \r\n"), None);
    assert_eq!(message_id("ก1@x"), None, "what is left of it would be another message's");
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
