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

#[test]
fn initials_are_the_first_letters_of_the_first_and_last_names() {
    let named = |name: &str| Address::new(name, "x@y.com").initials();
    assert_eq!(named("Ploy Srisuk"), "PS");
    assert_eq!(named("Mary Jane Watson"), "MW");
    assert_eq!(named("nok chaiyo"), "NC");
    assert_eq!(named("Build Bot"), "BB");
    assert_eq!(named("  \"Anan\" (Work) "), "AW", "past quotes and brackets");
    assert_eq!(named("🦀 Rust Weekly"), "RW", "an emoji is no letter");
    assert_eq!(named("พลอย ศรีสุข"), "พศ");
    assert_eq!(named("เมษา ใจดี"), "มจ", "past the vowels written before their consonant");
    assert_eq!(named("ສົມ ໄຊ"), "ສຊ", "Lao's too");
    assert_eq!(named("山田太郎"), "山");
    assert_eq!(named("straße"), "S");
}

#[test]
fn without_a_name_the_initials_come_from_the_address() {
    let bare = |email: &str| Address::email(email).initials();
    assert_eq!(bare("billing@example.net"), "B");
    assert_eq!(bare("mika.lindqvist@ore.example"), "ML");
    assert_eq!(bare("no_reply@x.com"), "NR");
    assert_eq!(bare("nok+ore@x.com"), "N", "a tag after + is no part of whose it is");
    assert_eq!(bare("\"a@b\"@x.com"), "A", "the domain follows the last @");
    assert_eq!(Address::new(" — ", "ploy@x.com").initials(), "P", "a name with no letters is passed over");
    assert_eq!(Address::default().initials(), "");
}
