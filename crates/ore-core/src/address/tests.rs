use super::*;

#[test]
fn display_name_falls_back_to_the_address() {
    assert_eq!(Address::new("  Ploy ", "ploy@x.com").display_name(), "Ploy");
    assert_eq!(Address::email("ploy@x.com").display_name(), "ploy@x.com");
    assert!(Address::email("Ploy@X.com").is(" ploy@x.com "));
}

#[test]
fn envelope_paths_that_could_change_a_command_are_refused() {
    assert!(is_envelope_path("a@b.com"));
    assert!(is_envelope_path("ploy@ตัวอย่าง.th"));
    assert!(is_envelope_path("\"odd\"@b.com"));
    for path in
        ["a@b.com\rRCPT TO:<spy@evil.com", "x@y.com> NOTIFY=NEVER", "a@b.com\0", "@b.com", "a@", "a b@c.com", ""]
    {
        assert!(!is_envelope_path(path), "{path:?}");
    }
    assert!(!is_envelope_path(&format!("{}@x.com", "a".repeat(250))));
}
